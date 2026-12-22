//! Light, weather and paper around a picture: exposure that balances itself, colour that grows dense
//! like film, shafts of light, rain and petals, night skies, drifting colour, wet ground, prisms of
//! light, walls of instant prints, torn paper and camera stamps.

use super::{gen_xy, map, map_xy, shoulder};
use crate::color::{hue_color, luma, mix, smoothstep, to_linear, to_srgb};
use crate::fast;
use crate::image::{Ctx, Image};
use crate::noise;
use crate::{blur, par};
use neodag::Params;

fn rgb(c: [f32; 4]) -> [f32; 3] {
    [c[0], c[1], c[2]]
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

fn out(c: [f32; 3], alpha: f32) -> [f32; 4] {
    [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), alpha]
}

/// Adds light (linear, any strength) to a colour, rolling off instead of clipping.
fn add_light(c: [f32; 4], light: [f32; 3]) -> [f32; 4] {
    let mut o = c;
    for k in 0..3 {
        if light[k] > 0.0 {
            let base = to_linear(c[k].clamp(0.0, 1.0));
            let l = light[k];
            o[k] = to_srgb(base + (1.0 - base) * (1.0 - fast::exp(-l))).clamp(0.0, 1.0);
        }
    }
    o
}

// ---------------------------------------------------------------- Tone

/// Finds the picture's own darkest, lightest and middle tones and sets them where they belong, so
/// what follows works the same on a dim interior and a bright beach.
pub fn auto_tone(img: &Image, p: &Params, _: &Ctx) -> Image {
    let strength = p.f("strength").clamp(0.0, 1.0);
    let middle = p.f("middle").clamp(0.1, 0.9);
    let cast = p.f("cast").clamp(0.0, 1.0);
    let local = p.f("local").clamp(0.0, 1.0);
    let mut hist = [0u32; 512];
    let mut sum = [0.0f64; 3];
    let mut n = 0u32;
    let stride = (img.data.len() / 400_000).max(1);
    for c in img.data.iter().step_by(stride).filter(|c| c[3] > 0.02) {
        hist[(luma(*c).clamp(0.0, 1.0) * 511.0) as usize] += 1;
        for k in 0..3 {
            sum[k] += f64::from(c[k]);
        }
        n += 1;
    }
    if n == 0 {
        return img.clone();
    }
    let at = |share: f64| {
        let goal = (f64::from(n) * share) as u32;
        let mut seen = 0u32;
        for (i, k) in hist.iter().enumerate() {
            seen += k;
            if seen > goal {
                return i as f32 / 511.0;
            }
        }
        1.0
    };
    let (lo, mid, hi) = (at(0.006), at(0.5), at(0.994));
    // Never stretch noise into a picture: a nearly flat frame keeps some of its softness.
    let span = (hi - lo).max(0.25);
    let lo = lo.min(1.0 - span);
    let m = ((mid - lo) / span).clamp(0.06, 0.94);
    let gamma = (middle.ln() / m.ln()).clamp(0.45, 1.9);
    let mean = sum.map(|v| (v / f64::from(n)) as f32);
    let grey = (mean[0] + mean[1] + mean[2]) / 3.0;
    let gain = mean.map(|v| mix(1.0, (grey / v.max(0.02)).clamp(0.6, 1.6), cast));
    let balanced = map(img, |c| {
        let mut o = c;
        let l = luma(c).max(1e-4);
        let t = ((l - lo) / span).clamp(0.0, 1.0);
        let want = fast::pow(t.max(1e-5), gamma);
        let k = want / l;
        for i in 0..3 {
            // Half by ratio (keeps colour), half per channel (keeps contrast).
            let by_ratio = c[i] * k;
            let by_level = fast::pow(((c[i] - lo) / span).clamp(1e-5, 1.0), gamma);
            let v = (0.5 * by_ratio + 0.5 * by_level) * gain[i];
            o[i] = mix(c[i], shoulder(v.max(0.0)), strength);
        }
        o
    });
    if local <= 0.0 {
        return balanced;
    }
    // Opens dark areas and holds bright ones by comparing each area with the middle tone.
    let side = img.width.min(img.height) as f32;
    let mut broad: Vec<f32> = balanced.data.iter().map(|c| luma(*c)).collect();
    blur::blur_plane(&mut broad, img.width, img.height, (side * 0.06).max(1.0));
    map_xy(&balanced, |x, y, c| {
        let b = broad[y * img.width + x].clamp(0.03, 0.97);
        let g = (0.5f32.ln() / b.ln()).clamp(0.4, 2.2);
        let mut o = c;
        for v in o.iter_mut().take(3) {
            *v = mix(*v, fast::pow(v.max(1e-5), g), local * 0.75);
        }
        o
    })
}

/// Where the middle tone of an ordinary, evenly lit photo is.
const ORDINARY_MIDDLE: f32 = 0.44;

/// [`auto_tone`] without the measuring: the picture is taken as evenly lit already, and its middle
/// tone moves to where it should be. Looks at one pixel at a time, so it also runs where only a
/// part of the picture is at hand.
pub fn middle_tone(img: &Image, p: &Params, _: &Ctx) -> Image {
    let strength = p.f("strength").clamp(0.0, 1.0);
    let middle = p.f("middle").clamp(0.1, 0.9);
    let gamma = (middle.ln() / ORDINARY_MIDDLE.ln()).clamp(0.45, 1.9);
    map(img, |c| {
        let mut o = c;
        let l = luma(c).clamp(1e-4, 1.0);
        let k = fast::pow(l, gamma) / l;
        for i in 0..3 {
            let by_level = fast::pow(c[i].clamp(1e-5, 1.0), gamma);
            let v = 0.5 * c[i] * k + 0.5 * by_level;
            o[i] = mix(c[i], shoulder(v.max(0.0)), strength);
        }
        o
    })
}

/// How film answers light: a soft toe and shoulder, and colour made of dye, so richer colours turn
/// deeper instead of brighter.
pub fn film_response(img: &Image, p: &Params, _: &Ctx) -> Image {
    let contrast = p.f("contrast").clamp(0.0, 1.0);
    let toe = p.f("toe").clamp(0.0, 0.4);
    let roll = p.f("shoulder").clamp(0.0, 1.0);
    let density = p.f("density").clamp(-1.0, 1.0);
    let cross = p.f("crosstalk").clamp(0.0, 1.0);
    map(img, |c| {
        let v = [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)];
        // Dye density per layer, spread away from grey (richer) or towards it (thinner).
        let d = v.map(|x| -fast::ln(x.max(0.003)));
        let m = d[0].min(d[1]).min(d[2]);
        let avg = (d[0] + d[1] + d[2]) / 3.0;
        let mut e = d.map(|x| (x + (x - mix(avg, m, 0.6)) * density * 0.85).max(0.0));
        let leak = cross * 0.22;
        let s = (e[0] + e[1] + e[2]) / 3.0;
        for x in &mut e {
            *x = mix(*x, s, leak);
        }
        let mut o = e.map(|x| fast::exp(-x));
        for x in &mut o {
            // A filmic S around the middle.
            let t = *x;
            let s = t * t * (3.0 - 2.0 * t);
            let mut y = mix(t, mix(s, s * s * (3.0 - 2.0 * s), 0.35), contrast);
            y = y / (1.0 + roll * 0.16 * y * y);
            *x = toe * (1.0 - y).powi(2) + y;
        }
        out(o, c[3])
    })
}

// ---------------------------------------------------------------- Light

/// Shafts of light streaming from a point: from the picture's own bright areas, and from haze in
/// the air between.
pub fn light_rays(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w < 4 || h < 4 {
        return img.clone();
    }
    let centre = [p.f("center_x"), p.f("center_y")];
    let length = p.f("length").clamp(0.0, 1.0);
    let threshold = p.f("threshold").clamp(0.0, 1.0);
    let intensity = p.f("intensity").max(0.0);
    let haze = p.f("haze").max(0.0);
    let streaks = p.f("streaks").clamp(0.0, 1.0);
    let tint = p.color("tint").map(to_linear);
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let lum = luma([tint[0], tint[1], tint[2], 1.0]).max(0.05);
    let tint = tint.map(|v| v / lum);
    // The bright parts, on a reduced copy: shafts are broad and soft.
    let small = img.downscale(420);
    let (sw, sh) = (small.width, small.height);
    let hot = map(&small, |c| {
        let k = smoothstep(threshold, (threshold + 0.35).min(1.2), luma(c));
        [to_linear(c[0]) * k, to_linear(c[1]) * k, to_linear(c[2]) * k, 1.0]
    });
    let (cx, cy) = (centre[0] * sw as f32, centre[1] * sh as f32);
    const TAPS: usize = 72;
    let rays = par::build(sw, sh, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (dx, dy) = (cx - x as f32 - 0.5, cy - y as f32 - 0.5);
            let mut acc = [0.0f32; 3];
            let mut sum = 0.0f32;
            let shake = noise::rand(x as i64, y as i64, 7, 3);
            for i in 0..TAPS {
                let t = (i as f32 + shake) / TAPS as f32;
                let q = hot.sample(x as f32 + 0.5 + dx * t * length, y as f32 + 0.5 + dy * t * length);
                let k = (1.0 - t).powf(0.8);
                for j in 0..3 {
                    acc[j] += q[j] * k;
                }
                sum += k;
            }
            *o = [acc[0] / sum, acc[1] / sum, acc[2] / sum, 1.0];
        }
    });
    let rays = blur::gaussian(&small.with_data(rays), 1.6);
    let (kx, ky) = (sw as f32 / w as f32, sh as f32 / h as f32);
    let (cxf, cyf) = (centre[0] * w as f32, centre[1] * h as f32);
    let diag = ((w * w + h * h) as f32).sqrt();
    map_xy(img, move |x, y, c| {
        let r = rays.sample((x as f32 + 0.5) * kx, (y as f32 + 0.5) * ky);
        let (dx, dy) = (x as f32 + 0.5 - cxf, y as f32 + 0.5 - cyf);
        let d = (dx * dx + dy * dy).sqrt() / diag;
        // Uneven air: broad and fine beams side by side around the point.
        let a = f64::from(dy.atan2(dx));
        let beam = 0.5 + 0.55 * noise::value2(a * 7.0, 3.0, seed) + 0.35 * noise::value2(a * 19.0, 11.0, seed ^ 5);
        let beam = mix(1.0, beam.clamp(0.0, 1.0).powf(1.4) * 1.7, streaks);
        let air = haze * beam * fast::exp(-d * 2.4) * 0.55;
        let mut l = [0.0f32; 3];
        for k in 0..3 {
            l[k] = (r[k] * intensity * 1.7 * mix(1.0, beam, 0.6) + air) * tint[k];
        }
        add_light(c, l)
    })
}

/// A band of split white light crossing the picture, as a prism or a glass of water throws it.
pub fn prism_light(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let position = p.f("position");
    let width = p.f("width").max(0.01);
    let intensity = p.f("intensity").max(0.0);
    let bend = p.f("bend").clamp(0.0, 1.0);
    let bands = p.int("bands").clamp(1, 6);
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (cw, ch) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let short = cw.min(ch).max(1.0);
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = ((c2.ax(x) as f32 + 0.5 - cw * 0.5) / short, (c2.ay(y) as f32 + 0.5 - ch * 0.5) / short);
        let (u, v) = (ax * ca + ay * sa, -ax * sa + ay * ca);
        let mut l = [0.0f32; 3];
        let mut o = c;
        for i in 0..bands {
            let r = |s: u64| noise::rand(i, 17, seed, s) - 0.5;
            let spread = if i == 0 { 0.0 } else { 1.0 };
            let at = position + spread * r(1) * 1.1;
            let wide = width * if i == 0 { 1.0 } else { 0.3 + 0.7 * (r(2) + 0.5) };
            let tilt = spread * r(3) * 0.35;
            let wave = bend * 0.10 * noise::value2(f64::from(u * 2.2) + i as f64 * 13.0, 1.0, seed);
            let t = (v - at + wave + u * tilt) / wide;
            // Red bends least and violet most: hue runs across the band.
            if t.abs() < 1.0 {
                let body = 1.0 - smoothstep(0.55, 1.0, t.abs());
                let hue = 285.0 * smoothstep(-0.95, 0.95, t);
                let col = hue_color(hue).map(to_linear);
                // Greens look far brighter than blues and reds: even them out.
                let even = 0.34 / (0.12 + luma([col[0], col[1], col[2], 1.0]));
                let col = col.map(|v| v * even.min(1.6));
                let along = 0.55 + 0.45 * noise::value2(f64::from(u * 1.7) + i as f64 * 7.0, 5.0, seed ^ 9);
                let k = body * along * intensity * if i == 0 { 1.0 } else { 0.55 };
                for j in 0..3 {
                    l[j] += (col[j] * 0.95 + 0.06) * k;
                    // On a pale wall the band shows as colour rather than as extra light.
                    o[j] *= 1.0 - 0.55 * k.min(1.0) * (1.0 - col[j].min(1.0));
                }
            }
        }
        add_light(o, l)
    })
}

/// Light that something between the sun and the scene has shaped: window panes, blinds, palm fronds,
/// leaves, or moving water.
pub fn cast_light(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let kind = p.text("kind").to_owned();
    let size = ctx.px(p.num("size")).max(4.0);
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let slant = p.f("slant");
    let soft = (ctx.px(p.num("softness")) / size).max(0.002);
    let darkness = p.f("darkness").clamp(0.0, 1.0);
    let light = p.f("light").clamp(0.0, 1.0);
    let tint = p.color("tint");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (cx, cy) = (p.f("center_x") * ctx.canvas[0] as f32, p.f("center_y") * ctx.canvas[1] as f32);
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (dx, dy) = ((c2.ax(x) as f32 + 0.5 - cx) / size, (c2.ay(y) as f32 + 0.5 - cy) / size);
        let (u, v) = (dx * ca + dy * sa, -dx * sa + dy * ca);
        let lit = match kind.as_str() {
            "blinds" => blinds(u + slant * v, v, soft),
            "palm" => 1.0 - fronds(u + slant * v, v, soft, seed),
            "leaves" => 1.0 - foliage(u + slant * v, v, soft, seed),
            "water" => ripples(u + slant * v, v, soft, seed),
            _ => panes(u + slant * v, v, soft),
        };
        // Shade falls a little cool, light arrives in the colour of its source.
        let shade = [1.0 - darkness, 1.0 - darkness * 0.97, 1.0 - darkness * 0.88];
        let mut o = [0.0f32; 3];
        for k in 0..3 {
            let base = c[k].clamp(0.0, 1.0);
            let glow = base + light * (base * (1.0 - base) * 2.2 + 0.10 * (1.0 - base)) * tint[k];
            let warm = glow * mix(1.0, 0.55 + 0.45 * tint[k], light);
            o[k] = mix(base * shade[k], warm, lit);
        }
        out(o, c[3])
    })
}

/// How far inside a bar of half-width `half` a point at `d` lies, with a penumbra `soft` wide.
fn bar(d: f32, half: f32, soft: f32) -> f32 {
    1.0 - smoothstep(half - soft, half + soft, d.abs())
}

/// Two by three panes of a tall window.
fn panes(u: f32, v: f32, soft: f32) -> f32 {
    let (w, h, bar_w) = (0.66f32, 0.62f32, 0.075f32);
    let col = (u / w).floor().clamp(-1.0, 0.0);
    let row = (v / h + 0.5).floor().clamp(-1.0, 1.0);
    let across = bar(u - (col + 0.5) * w, (w - bar_w) * 0.5, soft);
    across * bar(v - row * h, (h - bar_w) * 0.5, soft)
}

/// The slits between the slats of a blind, wide enough to cross the picture.
fn blinds(u: f32, v: f32, soft: f32) -> f32 {
    let step = 0.17f32;
    let near = v - (v / step).round() * step;
    // Two cords hold the slats.
    let cords = bar(u - 0.55, 0.012, soft).max(bar(u + 0.55, 0.012, soft));
    bar(near, step * 0.29, soft.min(step * 0.24)) * bar(v, 1.25, 0.05) * bar(u, 1.05, 0.05) * (1.0 - 0.6 * cords)
}

/// Palm fronds reaching in from the edges: a curved stem with leaflets combed to both sides.
fn fronds(u: f32, v: f32, soft: f32, seed: u64) -> f32 {
    let mut shade = 0.0f32;
    for i in 0..4i64 {
        let r = |s: u64| noise::rand(i, 3, seed, s);
        // Fronds start on a ring around the middle and point roughly across it.
        let around = (i as f32 + 0.8 * r(1)) / 4.0 * std::f32::consts::TAU;
        let (oy, ox) = around.sin_cos();
        let aim = around + std::f32::consts::PI + (r(2) - 0.5) * 1.3;
        let (sn, cs) = aim.sin_cos();
        let (px, py) = (u - ox * 1.25, v - oy * 1.05);
        let (a, b) = (px * cs + py * sn, -px * sn + py * cs);
        let len = 1.25 + 0.5 * r(3);
        let t = a / len;
        if !(-0.1..1.0).contains(&t) {
            continue;
        }
        let bow = if r(4) < 0.5 { -0.42 } else { 0.42 };
        let b = b - bow * a * a / len;
        let reach = 0.50 * (1.0 - t).max(0.0).powf(0.75) * smoothstep(-0.05, 0.35, t);
        let side = if b < 0.0 { 1.0 } else { 0.0 };
        // Leaflets sweep towards the tip and droop a little at their ends.
        let comb = (a - b.abs() * (1.25 + 0.5 * b.abs())) / 0.105 + side * 0.5;
        let leaflet = comb.round();
        let near = (comb - leaflet) * 0.105;
        let own = 0.78 + 0.3 * noise::rand(leaflet as i64, i * 2 + side as i64, seed, 21);
        let along = (b.abs() / (reach * own).max(1e-3)).min(1.0);
        let thin = 0.026 * (4.0 * along.max(0.08) * (1.0 - along)).max(0.0).powf(0.6);
        let leaf = if along < 1.0 { bar(near * 0.6, thin, soft.min(0.03)) * (thin / 0.012).min(1.0) } else { 0.0 };
        let stem = bar(b, 0.010 * (1.2 - t).max(0.0), soft) * bar(t - 0.5, 0.5, 0.03);
        shade = shade.max(leaf).max(stem);
    }
    shade
}

/// Leaves on twigs, scattered in two depths: the nearer ones darker and crisper.
fn foliage(u: f32, v: f32, soft: f32, seed: u64) -> f32 {
    let mut open = 1.0f32;
    for (depth, scale) in [0.24f32, 0.36].into_iter().enumerate() {
        let salt = seed ^ (depth as u64 + 1).wrapping_mul(0x51_7c);
        let blur = soft * (1.0 + depth as f32);
        // Branches: leaves gather where a slow noise is high.
        let (gx, gy) = ((u / scale).floor() as i64, (v / scale).floor() as i64);
        for j in -1..=1 {
            for i in -1..=1 {
                let (qx, qy) = (gx + i, gy + j);
                let r = |s: u64| noise::rand(qx, qy, salt, s);
                if noise::value2(qx as f64 * 0.33, qy as f64 * 0.33, salt) * 0.5 + 0.5 < 0.28 + 0.4 * r(1) {
                    continue;
                }
                let (lx, ly) = ((qx as f32 + r(2)) * scale, (qy as f32 + r(3)) * scale);
                let (sn, cs) = (0.6 + (r(4) - 0.5) * 2.4).sin_cos();
                let (a, b) = ((u - lx) * cs + (v - ly) * sn, -(u - lx) * sn + (v - ly) * cs);
                let half = scale * (0.42 + 0.25 * r(5));
                let t = (a / half).clamp(-1.0, 1.0);
                // A pointed oval, fuller towards its stem.
                let wide = half * 0.42 * (1.0 - t * t) * (1.0 - 0.25 * t);
                let d = wide - b.abs() - (a.abs() - half).max(0.0);
                open *= 1.0 - smoothstep(-blur, blur, d) * if depth == 0 { 0.95 } else { 0.6 };
            }
        }
    }
    1.0 - open
}

/// The net of bright lines sunlight draws under moving water.
fn ripples(u: f32, v: f32, soft: f32, seed: u64) -> f32 {
    let (x, y) = (f64::from(u) * 4.2, f64::from(v) * 4.2);
    let (wx, wy) = (f64::from(noise::value2(x * 0.7, y * 0.7, seed ^ 5)), f64::from(noise::value2(x * 0.7, y * 0.7, seed ^ 6)));
    let line = |k: f64, s: u64| {
        let n = noise::value2(x * k + wx * 0.9, y * k + wy * 0.9, seed ^ s)
            + 0.35 * noise::value2(x * k * 2.1 + wy, y * k * 2.1 + wx, seed ^ s ^ 3);
        let sharp = 0.05 + soft * 1.5;
        sharp / (sharp + n.abs())
    };
    let l = line(1.0, 11) + 0.75 * line(1.45, 12);
    (l * 0.95 - 0.28).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------- Air

/// What a fleck in the air is.
#[derive(Clone, Copy, PartialEq)]
enum Drift {
    Snow,
    Dust,
    Rain,
    Petals,
    Sparkles,
    Bokeh,
    Embers,
}

/// One thing in the air: where it is along the fall and across it, and all that does not change from
/// one of its pixels to the next.
struct Fleck {
    u: f32,
    v: f32,
    /// How far it reaches along the fall and across it.
    reach: [f32; 2],
    radius: f32,
    /// Sine and cosine of a petal's turn; a sparkle's tilt; how long an ember or a raindrop is.
    turn: [f32; 2],
    /// How narrow a petal is; how wide a raindrop is.
    narrow: f32,
    /// How soft its edge is.
    edge: f32,
    blurry: f32,
    level: f32,
    color: [f32; 3],
    /// The colour as light.
    light: [f32; 3],
}

/// Things falling or floating between the camera and the scene, in three depths: near ones large and
/// out of focus, far ones small and sharp.
///
/// Every fleck belongs to a cell of a grid that is fixed to the picture, so any part of it finds the
/// same ones; each is then drawn on the pixels it reaches and nowhere else.
pub fn particles(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let kind = match p.text("kind") {
        "dust" => Drift::Dust,
        "rain" => Drift::Rain,
        "petals" => Drift::Petals,
        "sparkles" => Drift::Sparkles,
        "bokeh" => Drift::Bokeh,
        "embers" => Drift::Embers,
        _ => Drift::Snow,
    };
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let bright = p.f("brightness").clamp(0.0, 2.0);
    let flecks = flecks(img, p, ctx, kind, [sa, ca]);
    // The flecks on each row, far to near.
    let (w, h) = (img.width, img.height);
    let (left, top) = (ctx.ax(0) as f32 + 0.5, ctx.ay(0) as f32 + 0.5);
    let mut on_row: Vec<Vec<u32>> = vec![Vec::new(); h];
    for (i, f) in flecks.iter().enumerate() {
        let (middle, tall) = (f.u * sa + f.v * ca - top, f.reach[0] * sa.abs() + f.reach[1] * ca.abs());
        let first = (middle - tall).ceil().max(0.0) as usize;
        let end = ((middle + tall).floor() + 1.0).clamp(0.0, h as f32) as usize;
        for row in on_row.iter_mut().take(end).skip(first) {
            row.push(i as u32);
        }
    }
    let mut data = img.data.clone();
    par::rows(&mut data, w, |y, row| {
        let ay = top + y as f32;
        for f in on_row[y].iter().map(|i| &flecks[*i as usize]) {
            // Along the row both distances change evenly: where are both within reach?
            let (du, dv) = (left * ca + ay * sa - f.u, -left * sa + ay * ca - f.v);
            let (a, b) = (within(du, ca, f.reach[0]), within(dv, -sa, f.reach[1]));
            let first = a.0.max(b.0).ceil().max(0.0) as usize;
            let end = (a.1.min(b.1).floor() + 1.0).clamp(0.0, w as f32) as usize;
            for (x, o) in row.iter_mut().enumerate().take(end).skip(first) {
                let x = x as f32;
                *o = f.over(*o, kind, du + x * ca, dv - x * sa, [sa, ca], bright);
            }
        }
    });
    img.with_data(data)
}

/// The steps `x` for which `|start + x * step| <= reach`.
fn within(start: f32, step: f32, reach: f32) -> (f32, f32) {
    if step.abs() < 1e-6 {
        return if start.abs() <= reach { (f32::MIN, f32::MAX) } else { (1.0, 0.0) };
    }
    let (a, b) = ((-reach - start) / step, (reach - start) / step);
    (a.min(b), a.max(b))
}

/// Every fleck that reaches the picture, far to near.
fn flecks(img: &Image, p: &Params, ctx: &Ctx, kind: Drift, [sa, ca]: [f32; 2]) -> Vec<Fleck> {
    let amount = p.f("amount").clamp(0.0, 1.0);
    let size = ctx.px(p.num("size")).max(0.6);
    let grow = p.f("grow").clamp(0.3, 4.0);
    let depth = p.f("depth").clamp(0.0, 1.0);
    let bright = p.f("brightness").clamp(0.0, 2.0);
    let (first, second) = (p.color("color"), p.color("color_2"));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    // Rain falls in long cells, everything else in square ones.
    let long = if kind == Drift::Rain { 16.0f32 } else { 1.0 };
    let gap = match kind {
        Drift::Rain => 2.6,
        Drift::Bokeh => 2.1,
        Drift::Petals => 3.4,
        Drift::Sparkles => 5.5,
        Drift::Embers => 5.0,
        Drift::Snow | Drift::Dust => 4.2,
    };
    // The picture's corners, along the fall and across it.
    let (x0, y0) = (ctx.ax(0) as f32, ctx.ay(0) as f32);
    let (x1, y1) = (x0 + img.width as f32, y0 + img.height as f32);
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]];
    let span = |f: &dyn Fn([f32; 2]) -> f32| {
        corners.iter().fold((f32::MAX, f32::MIN), |(lo, hi), c| {
            let v = f(*c);
            (lo.min(v), hi.max(v))
        })
    };
    let (u0, u1) = span(&|[x, y]| x * ca + y * sa);
    let (v0, v1) = span(&|[x, y]| -x * sa + y * ca);
    let mut all = Vec::new();
    for layer in 0..3u64 {
        // Far to near.
        let near = layer as f32 * 0.5;
        let s = size * mix(0.45, 1.0 + 1.6 * depth, near * near + near * 0.25);
        let cell = s * gap * mix(1.0, 1.75, near);
        let blurry = depth * (near - 0.2).max(0.0) * 0.9;
        // No fleck reaches further than this from its cell.
        let far = match kind {
            Drift::Rain => [s * long, s],
            Drift::Embers => [s * 5.0, s * 2.0],
            _ => [s * 3.9 + 1.5; 2],
        }
        .map(|v| v * grow.max(1.0));
        let cells = |lo: f32, hi: f32, far: f32, cell: f32| ((lo - far) / cell).floor() as i64..=((hi + far) / cell).floor() as i64;
        for cv in cells(v0, v1, far[1], cell) {
            // Each lane of rain starts somewhere else.
            let shift = if long > 1.0 { noise::rand(cv, layer as i64, seed, 77) } else { 0.0 };
            for cu in cells(u0 - shift * cell * long, u1, far[0], cell * long) {
                let r = |k: u64| noise::rand(cu, cv, seed ^ (layer + 1).wrapping_mul(0x6d2b), k);
                if r(1) > amount * mix(1.0, 0.55, near) {
                    continue;
                }
                let radius = s * (0.35 + 0.65 * r(4)) * grow;
                let color = mix3(first, second, r(5));
                let mut f = Fleck {
                    u: (cu as f32 + r(2) + shift) * cell * long,
                    v: (cv as f32 + 0.1 + 0.8 * r(3)) * cell,
                    reach: [radius; 2],
                    radius,
                    turn: [0.0, 1.0],
                    narrow: 1.0,
                    edge: 0.0,
                    blurry,
                    level: bright * (0.45 + 0.55 * r(6)) * mix(1.0, 0.55, blurry),
                    color,
                    light: color.map(to_linear),
                };
                match kind {
                    Drift::Rain => {
                        f.turn[0] = s * long * (0.35 + 0.5 * r(7));
                        f.narrow = s * (0.10 + 0.22 * near) * grow;
                        f.reach = [f.turn[0], f.narrow];
                    }
                    Drift::Petals => {
                        f.turn = (r(8) * std::f32::consts::TAU).sin_cos().into();
                        f.narrow = 0.38 + 0.5 * r(9);
                        f.edge = (0.8 / radius).max(0.02 + 0.55 * blurry);
                        f.reach = [radius * (1.0 + f.edge * 0.4); 2];
                    }
                    Drift::Sparkles => {
                        f.turn[0] = 0.12 * (r(8) - 0.5);
                        // Upright, whichever way it drifts.
                        let wide = 2.4 * radius * (sa.abs() + ca.abs()) * 1.12;
                        f.reach = [wide; 2];
                    }
                    Drift::Bokeh => {
                        f.edge = (1.0 / radius).max(0.05);
                        f.reach = [radius * (1.0 + f.edge); 2];
                    }
                    Drift::Embers => {
                        // Past this the glow is too faint to see.
                        f.turn[0] = 1.0 + 1.6 * r(7);
                        f.reach = [5.85 * 0.32 * radius * f.turn[0], 5.85 * 0.32 * radius];
                    }
                    Drift::Snow | Drift::Dust => {
                        f.radius = radius * 0.6;
                        f.edge = mix(0.75, 0.05, blurry.clamp(0.25, 1.0));
                        f.reach = [f.radius; 2];
                    }
                }
                all.push(f);
            }
        }
    }
    all
}

impl Fleck {
    /// The colour `o` with this in front of it, `du` along the fall and `dv` across it from its middle.
    #[inline]
    fn over(&self, o: [f32; 4], kind: Drift, du: f32, dv: f32, [sa, ca]: [f32; 2], bright: f32) -> [f32; 4] {
        let glow = |k: f32| add_light(o, self.light.map(|v| v * k));
        match kind {
            Drift::Rain => {
                let across = 1.0 - smoothstep(0.0, self.narrow, dv.abs());
                let along = (1.0 - (du / self.turn[0]).powi(2)).max(0.0);
                glow(across * along * self.level * 0.55)
            }
            Drift::Petals => {
                let [st, ct] = self.turn;
                let (px, py) = ((du * ct + dv * st) / self.radius, (-du * st + dv * ct) / (self.radius * self.narrow));
                // A petal: round at one end, notched at the other.
                let wide = 0.62 + 0.38 * smoothstep(-1.0, 0.45, px);
                let notch = 0.24 * smoothstep(0.45, 1.0, px) * (1.0 - smoothstep(0.0, 0.32, py.abs()));
                let d = ((px + notch).powi(2) + (py / wide).powi(2)).sqrt();
                let a = 1.0 - smoothstep(1.0 - self.edge, 1.0 + self.edge * 0.4, d);
                if a <= 0.0 {
                    return o;
                }
                let shade = 0.84 + 0.2 * (px * 0.5 + 0.5) - 0.12 * smoothstep(0.0, 0.12, 0.12 - py.abs());
                let q = mix3(rgb(o), self.color.map(|v| v * shade), a * mix(0.95, 0.7, self.blurry) * bright.min(1.0));
                [q[0], q[1], q[2], o[3]]
            }
            Drift::Sparkles => {
                let q = 1.0 / self.radius;
                let (x, y) = (du * ca - dv * sa, du * sa + dv * ca);
                let (mx, my) = (((x + self.turn[0] * dv) * q).abs(), (y * q).abs());
                if mx >= 2.4 || my >= 2.4 {
                    return o;
                }
                let ray = |along: f32, across: f32| {
                    let taper = (1.0 - along / 2.4).max(0.0);
                    taper * taper * fast::exp(-across * 26.0 / (0.25 + taper))
                };
                let far = mx * mx + my * my;
                let k = (ray(mx, my) + ray(my, mx)) * 1.5 + fast::exp(-far * 14.0) * 2.4 + fast::exp(-far * 2.2) * 0.10;
                glow(k * self.level * 1.6)
            }
            Drift::Bokeh => {
                let d = (du * du + dv * dv).sqrt() / self.radius;
                if d >= 1.0 + self.edge {
                    return o;
                }
                let disc = 1.0 - smoothstep(1.0 - self.edge, 1.0 + self.edge, d);
                glow(disc * (0.42 + smoothstep(0.72, 0.97, d) * 0.55) * self.level * 0.62)
            }
            Drift::Embers => {
                let d = ((du / self.turn[0]).powi(2) + dv * dv).sqrt() / (self.radius * 0.32);
                let k = fast::exp(-d * d) * 3.2 + fast::exp(-d * 0.75) * 0.32;
                if k > 0.004 { glow(k * self.level) } else { o }
            }
            // Soft round flecks.
            Drift::Snow | Drift::Dust => {
                let a = (1.0 - smoothstep(self.edge, 1.0, (du * du + dv * dv).sqrt() / self.radius)) * self.level;
                if a <= 0.0 {
                    o
                } else if kind == Drift::Dust {
                    glow(a * 0.8)
                } else {
                    let q = mix3(rgb(o), self.color, (a * 0.9).min(1.0));
                    [q[0], q[1], q[2], o[3]]
                }
            }
        }
    }
}

/// A night sky: stars of every brightness, thicker along a glowing band, over drifting clouds of
/// colour.
pub fn night_sky(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let stars = p.f("stars").clamp(0.0, 2.0);
    let size = ctx.px(p.num("size")).max(0.4);
    let shine = p.f("shine").clamp(0.3, 4.0);
    let glow = p.f("nebula").clamp(0.0, 3.0);
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let (deep, a, b) = (p.color("sky"), p.color("cloud_1").map(to_linear), p.color("cloud_2").map(to_linear));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (cw, ch) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let short = cw.min(ch).max(1.0);
    let c2 = *ctx;
    let folds = noise::FbmNoise::new(6, seed);
    let warp = noise::FbmNoise::new(3, seed ^ 0x33);
    let dust = noise::FbmNoise::new(5, seed ^ 0x77);
    gen_xy(img, move |x, y| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let (nx, ny) = (f64::from((ax - cw * 0.5) / short), f64::from((ay - ch * 0.5) / short));
        let (qx, qy) = (nx + 0.35 * f64::from(warp.at(nx * 1.6, ny * 1.6)), ny + 0.35 * f64::from(warp.at(nx * 1.6 + 9.0, ny * 1.6)));
        let v = (-qx as f32) * sa + (qy as f32) * ca;
        let band = fast::exp(-(v * 2.6).powi(2));
        let f = (0.5 + 0.75 * folds.at(qx * 2.4, qy * 2.4)).clamp(0.0, 1.0);
        let lanes = smoothstep(0.05, 0.5, 0.5 * dust.at(qx * 4.0 + 5.0, qy * 4.0) + 0.42);
        let cloud = f * f * (0.25 + 1.1 * band) * lanes * glow;
        let which = smoothstep(-0.25, 0.3, warp.at(nx * 2.1 + 40.0, ny * 2.1));
        let mut l = [0.0f32; 3];
        for k in 0..3 {
            l[k] = mix(a[k], b[k], which) * cloud * 1.15 + 0.35 * cloud * cloud * band;
        }
        // Stars: many faint, few bright.
        for layer in 0..3u64 {
            let cell = size * [7.0f32, 16.0, 58.0][layer as usize];
            let (gx, gy) = ((ax / cell).floor() as i64, (ay / cell).floor() as i64);
            for j in -1..=1 {
                for i in -1..=1 {
                    let r = |s: u64| noise::rand(gx + i, gy + j, seed ^ (layer + 5).wrapping_mul(0x1f35), s);
                    if r(1) > stars * (0.35 + 0.65 * band) {
                        continue;
                    }
                    let (sx, sy) = (((gx + i) as f32 + r(2)) * cell, ((gy + j) as f32 + r(3)) * cell);
                    let d2 = (ax - sx).powi(2) + (ay - sy).powi(2);
                    let rad = size * [0.42f32, 0.7, 1.15][layer as usize] * (0.6 + 0.6 * r(4)) * shine;
                    let k = fast::exp(-d2 / (rad * rad)) * [0.5f32, 1.2, 3.5][layer as usize] * (0.3 + 0.9 * r(5));
                    let halo = if layer == 2 { fast::exp(-d2.sqrt() / (rad * 1.9)) * 0.22 } else { 0.0 };
                    if k + halo > 0.002 {
                        let warm = r(6);
                        let col = [mix(0.70, 1.0, warm), 0.88, mix(1.0, 0.82, warm)];
                        for q in 0..3 {
                            l[q] += col[q] * (k + halo);
                        }
                    }
                }
            }
        }
        add_light([deep[0], deep[1], deep[2], 1.0], l)
    })
}

/// A picture of something that changes only slowly from place to place: `f(x, y)` (canvas pixels)
/// is worked out every `step` pixels, on a lattice fixed to the canvas so every band of a picture
/// finds the same points, and drawn evenly between them.
fn slow_field(img: &Image, ctx: &Ctx, step: i64, f: impl Fn(f64, f64) -> [f32; 3] + Sync + Send) -> Image {
    let step = step.max(1);
    let (w, h) = (img.width, img.height);
    let (x0, y0) = (ctx.ax(0), ctx.ay(0));
    let (gx, gy) = (x0.div_euclid(step), y0.div_euclid(step));
    let gw = ((x0 + w as i64).div_euclid(step) - gx + 2) as usize;
    let gh = ((y0 + h as i64).div_euclid(step) - gy + 2) as usize;
    let points = par::build(gw, gh, [0.0f32; 3], |j, row| {
        for (i, o) in row.iter_mut().enumerate() {
            *o = f(((gx + i as i64) * step) as f64 + 0.5, ((gy + j as i64) * step) as f64 + 0.5);
        }
    });
    let data = par::build(w, h, [0.0f32, 0.0, 0.0, 1.0], |y, row| {
        let ay = y0 + y as i64;
        let j = (ay.div_euclid(step) - gy) as usize;
        let ty = ay.rem_euclid(step) as f32 / step as f32;
        let (top, bottom) = (&points[j * gw..(j + 1) * gw], &points[(j + 1) * gw..(j + 2) * gw]);
        for (x, o) in row.iter_mut().enumerate() {
            let ax = x0 + x as i64;
            let i = (ax.div_euclid(step) - gx) as usize;
            let tx = ax.rem_euclid(step) as f32 / step as f32;
            for k in 0..3 {
                o[k] = mix(mix(top[i][k], top[i + 1][k], tx), mix(bottom[i][k], bottom[i + 1][k], tx), ty);
            }
        }
    });
    img.with_data(data)
}

/// Soft pools of four colours melting into each other, for washes of coloured light.
pub fn aura(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let cols = [p.color("c1"), p.color("c2"), p.color("c3"), p.color("c4")].map(|c| c.map(to_linear));
    let scale = p.num("scale").max(0.05);
    let swirl = p.num("swirl").clamp(0.0, 1.0);
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (cw, ch) = (ctx.canvas[0], ctx.canvas[1]);
    let short = cw.min(ch).max(1.0);
    let warp = noise::FbmNoise::new(2, seed ^ 0x51);
    let spots: Vec<[f64; 2]> = (0..8)
        .map(|i| {
            let r = |s: u64| f64::from(noise::rand(i, 3, seed, s));
            [(r(1) - 0.5) * 1.5 * cw / short, (r(2) - 0.5) * 1.5 * ch / short]
        })
        .collect();
    // The pools are a good part of the picture wide: a point every hundredth of that will do.
    let step = (short * scale.min(1.0) * 0.01) as i64;
    slow_field(img, ctx, step, move |ax, ay| {
        let (nx, ny) = ((ax - cw * 0.5) / short, (ay - ch * 0.5) / short);
        let wx = nx + swirl * 0.8 * f64::from(warp.at(nx * 1.1, ny * 1.1));
        let wy = ny + swirl * 0.8 * f64::from(warp.at(nx * 1.1 + 21.0, ny * 1.1 - 7.0));
        let mut acc = [0.0f32; 3];
        let mut sum = 0.0f32;
        for (i, s) in spots.iter().enumerate() {
            let d2 = ((wx - s[0]).powi(2) + (wy - s[1]).powi(2)) / (scale * scale * 0.16);
            let k = fast::exp(-d2 as f32) + 1e-5;
            for q in 0..3 {
                acc[q] += cols[i % 4][q] * k;
            }
            sum += k;
        }
        [to_srgb(acc[0] / sum), to_srgb(acc[1] / sum), to_srgb(acc[2] / sum)]
    })
}

/// Still water or a wet street: below a line, the scene lies mirrored, broken by ripples and fading
/// with distance.
pub fn wet_ground(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w < 4 || h < 8 {
        return img.clone();
    }
    let line = p.f("line").clamp(0.2, 0.98);
    let ripple = p.f("ripple").clamp(0.0, 1.0);
    let strength = p.f("strength").clamp(0.0, 1.0);
    let smear = p.f("smear").clamp(0.0, 1.0);
    let tint = p.color("tint");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let short = w.min(h) as f32;
    let y0 = line * h as f32;
    let below = (h as f32 - y0).max(1.0);
    // Reflections smear downwards on a wet surface.
    let long = {
        let mut buf = img.data.clone();
        blur::blur_rgba(&mut buf, w, h, short * 0.0015, short * (0.002 + 0.03 * smear));
        img.with_data(buf)
    };
    let waves = noise::FbmNoise::new(3, seed);
    map_xy(img, move |x, y, c| {
        let yy = y as f32 + 0.5 - y0;
        if yy <= 0.0 {
            return c;
        }
        let t = yy / below;
        let near = 0.25 + 0.75 * t;
        let (fx, fy) = (f64::from(x as f32 / short), f64::from(yy / short));
        let n = waves.at(fx * 9.0 / f64::from(near), fy * 95.0 / f64::from(near));
        let n2 = waves.at(fx * 3.0 + 50.0, fy * 26.0);
        let push = ripple * short * 0.035 * near * (0.65 * n + 0.45 * n2);
        // Taller scenes than the strip of ground below them are squeezed to fit.
        let squeeze = (y0 / below).clamp(1.0, 1.9);
        let sy = y0 - yy * squeeze + push * 1.4;
        let q = long.sample(x as f32 + 0.5 + push, sy.max(0.5));
        let glance = strength * mix(0.92, 0.62, t);
        let mut o = c;
        for k in 0..3 {
            let mirrored = q[k] * mix(1.0, tint[k], 0.55) * mix(0.96, 0.72, t);
            o[k] = mix(c[k], mirrored, glance * smoothstep(0.0, 0.02, t));
        }
        o
    })
}

// ---------------------------------------------------------------- Paper

/// The picture pinned up as a wall of overlapping instant prints, each showing its own part, a
/// little turned and each developed a little differently.
pub fn print_wall(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let size = ctx.px(p.num("size")).max(8.0);
    let turn = p.f("turn").clamp(0.0, 1.0);
    let frame = p.f("frame").clamp(0.0, 0.3);
    let vary = p.f("variation").clamp(0.0, 1.0);
    let shadow = p.f("shadow").clamp(0.0, 1.0);
    let (card, wall) = (p.color("card"), p.color("wall"));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    let (pw, ph) = (size, size * 1.16);
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let (gx, gy) = ((ax / pw).floor() as i64, (ay / ph).floor() as i64);
        let grain = 1.0 + 0.05 * noise::fbm(f64::from(ax / (size * 0.03)), f64::from(ay / (size * 0.3)), 3, seed ^ 0xa1);
        let mut o = wall.map(|v| v * grain);
        // Prints lie over each other in an order of their own; later ones cover earlier ones.
        let mut stack: [(u64, i64, i64); 25] = [(0, 0, 0); 25];
        let mut n = 0usize;
        for j in -2..=2 {
            for i in -2..=2 {
                stack[n] = (noise::hash3(gx + i, gy + j, seed, 1), gx + i, gy + j);
                n += 1;
            }
        }
        stack.sort_unstable();
        for (_, i, j) in stack {
            let r = |s: u64| noise::rand(i, j, seed, s) - 0.5;
            let (cx, cy) = ((i as f32 + 0.5 + r(2) * 0.16 * turn) * pw, (j as f32 + 0.5 + r(3) * 0.16 * turn) * ph);
            let (s, cc) = (r(4) * 0.42 * turn).sin_cos();
            let (dx, dy) = (ax - cx, ay - cy);
            let (u, v) = (dx * cc + dy * s, -dx * s + dy * cc);
            let (hw, hh) = (pw * 0.545, ph * 0.545);
            let d = (u.abs() - hw).max(v.abs() - hh);
            if d > 0.0 {
                let (su, sv) = (u - size * 0.012, v - size * 0.022);
                let ds = (su.abs() - hw).max(0.0).hypot((sv.abs() - hh).max(0.0));
                let k = 1.0 - shadow * 0.55 * fast::exp(-ds / (size * 0.035)) * (1.0 - smoothstep(0.0, size * 0.2, ds));
                o = o.map(|v| v * k);
                continue;
            }
            let edge = 1.0 - smoothstep(-1.0, 0.0, d);
            let m = frame * size;
            // The picture window: wide foot, narrow sides.
            let inside = (hw - m - u.abs()).min(v + hh - m).min(hh - m * 2.7 - v);
            let mut q = card.map(|v| v * (0.985 + 0.02 * noise::value2(f64::from(ax) / 2.0, f64::from(ay) / 2.0, seed)));
            if inside > -1.0 {
                let mut f = rgb(c);
                let (warm, lift, dull) = (r(5) * vary, r(6) * vary, (r(7) + 0.5) * vary);
                let l = luma(c);
                for v in &mut f {
                    *v = mix(*v, l, dull * 0.35) * (1.0 + lift * 0.45) + 0.05 * dull;
                }
                f[0] *= 1.0 + warm * 0.30;
                f[2] *= 1.0 - warm * 0.34;
                let shade = 1.0 - 0.20 * fast::exp(-inside.max(0.0) / (size * 0.02));
                let k = smoothstep(-0.7, 0.7, inside);
                q = mix3(q, f.map(|v| v * shade), k);
            }
            o = mix3(o, q, edge);
        }
        out(o, c[3])
    })
}

/// The picture torn into strips and laid back a little out of place, with white torn edges and
/// shadows; every other strip can be printed another way.
pub fn torn_strips(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let size = ctx.px(p.num("size")).max(6.0);
    let shift = ctx.px(p.num("shift")).max(0.0);
    let tear = ctx.px(p.num("tear")).max(0.5);
    let shadow = p.f("shadow").clamp(0.0, 1.0);
    let other = p.text("other").to_owned();
    let (dark, light) = (p.color("dark"), p.color("light"));
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    // The torn line between strips k-1 and k.
    let line = move |k: i64, u: f32| -> f32 {
        let a = f64::from(u);
        let slow = noise::value2(a / f64::from(size * 1.3), k as f64 * 7.1, seed);
        let mid = noise::fbm(a / f64::from(tear * 5.0), k as f64 * 3.3 + 50.0, 3, seed);
        (k as f32 + 0.22 * (noise::rand(k, 5, seed, 1) - 0.5)) * size + slow * size * 0.16 + mid * tear * 1.5
    };
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let (u, v) = (ax * ca + ay * sa, -ax * sa + ay * ca);
        let mut k = (v / size).floor() as i64;
        // The strip this point belongs to: each lies over the one before it.
        if v < line(k, u) {
            k -= 1;
        } else if v >= line(k + 1, u) {
            k += 1;
        }
        let top = v - line(k, u);
        let foot = line(k + 1, u) - v;
        let slide = (noise::rand(k, 9, seed, 2) - 0.5) * 2.0 * shift;
        let q = img.sample(x as f32 + 0.5 - ca * slide, y as f32 + 0.5 - sa * slide);
        let mut o = rgb(q);
        if k.rem_euclid(2) == 1 {
            let l = luma(q);
            match other.as_str() {
                "mono" => o = [l; 3],
                "duotone" => o = mix3(dark, light, smoothstep(0.02, 0.98, l)),
                "negative" => o = o.map(|v| 1.0 - v),
                _ => {}
            }
        }
        // The white core of the paper shows along the torn edge, uneven in width.
        let ragged = tear * (0.65 + 0.8 * noise::fbm(f64::from(u / (tear * 1.7)), k as f64 * 5.7, 3, seed ^ 0x6e)).max(0.12);
        let fibre = 0.93 + 0.07 * noise::value2(f64::from(ax) / 1.6, f64::from(ay) / 1.6, seed ^ 0x4c);
        let rim = 1.0 - smoothstep(ragged - 0.8, ragged + 0.8, top);
        o = mix3(o, [0.97 * fibre, 0.96 * fibre, 0.93 * fibre], rim);
        // And the next strip shades this one.
        let shade = shadow * 0.6 * fast::exp(-foot.max(0.0) / (tear * 1.3));
        out(o.map(|v| v * (1.0 - shade)), c[3])
    })
}

// ---------------------------------------------------------------- Camera stamps

/// Which of the seven bars of a digit are lit: top, upper right, lower right, bottom, lower left,
/// upper left, middle.
fn bars(ch: char) -> u8 {
    match ch {
        '0' => 0b011_1111,
        '1' => 0b000_0110,
        '2' => 0b101_1011,
        '3' => 0b100_1111,
        '4' => 0b110_0110,
        '5' => 0b110_1101,
        '6' => 0b111_1101,
        '7' => 0b000_0111,
        '8' => 0b111_1111,
        '9' => 0b110_1111,
        _ => 0,
    }
}

/// Coverage of a seven-bar digit in a box 1 wide and 2 tall, at `(x, y)`; `soft` is a pixel's size.
fn digit(ch: char, x: f32, y: f32, soft: f32) -> f32 {
    if ch == '\'' {
        let d = ((x - 0.72).abs() - 0.10).max((y - 0.28).abs() - 0.26);
        return 1.0 - smoothstep(-soft, soft, d);
    }
    let lit = bars(ch);
    let t = 0.135f32;
    // Bars as (centre x, centre y, half length, upright).
    let all = [
        (0.5, t, 0.33, false),
        (1.0 - t, 0.53, 0.36, true),
        (1.0 - t, 1.47, 0.36, true),
        (0.5, 2.0 - t, 0.33, false),
        (t, 1.47, 0.36, true),
        (t, 0.53, 0.36, true),
        (0.5, 1.0, 0.33, false),
    ];
    let mut a = 0.0f32;
    for (i, (cx, cy, half, upright)) in all.into_iter().enumerate() {
        if lit >> i & 1 == 0 {
            continue;
        }
        let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
        let (along, across) = if upright { (dy, dx) } else { (dx, dy) };
        // Bars taper to points where they meet.
        let d = (across - t).max(along - half).max((along + across - half - t * 0.45) * 0.707);
        a = a.max(1.0 - smoothstep(-soft, soft, d));
    }
    a
}

/// The glowing date a compact camera burnt into the corner of a print.
pub fn date_stamp(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let size = (ctx.px(p.num("size")) * 0.5).max(1.5);
    let colour = p.color("color").map(to_linear);
    let glow = p.f("glow").clamp(0.0, 1.0);
    let inset = ctx.px(p.num("inset"));
    let text: Vec<char> =
        format!("'{:02} {:>2} {:>2}", p.int("year").rem_euclid(100), p.int("month").clamp(1, 12), p.int("day").clamp(1, 31))
            .chars()
            .collect();
    let (cw, ch) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let pitch = size * 1.42;
    let wide = pitch * text.len() as f32;
    let left = match p.text("corner") {
        "bottom_left" => inset,
        _ => cw - inset - wide,
    };
    let top = ch - inset - size * 2.0;
    let c2 = *ctx;
    let cover = move |ax: f32, ay: f32, soft: f32| -> f32 {
        let (x, y) = ((ax - left) / pitch, (ay - top) / size);
        if !(-0.5..2.5).contains(&y) || x < 0.0 || x >= text.len() as f32 {
            return 0.0;
        }
        let i = x.floor() as usize;
        // A slight slant, like the camera's display.
        let lx = (x - i as f32) * pitch / size - 0.12 + (y - 1.0) * 0.07;
        text.get(i).map_or(0.0, |ch| digit(*ch, lx, y, soft))
    };
    let soft = (0.6 / size).min(0.3);
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        if ax < left - size * 2.0 || ax > left + wide + size * 2.0 || ay < top - size * 2.0 || ay > top + size * 4.0 {
            return c;
        }
        let a = cover(ax, ay, soft);
        let mut halo = 0.0f32;
        if glow > 0.0 {
            for i in 0..12 {
                let (s, k) = (i as f32 * std::f32::consts::FRAC_PI_6).sin_cos();
                halo += cover(ax + k * size * 0.22, ay + s * size * 0.22, soft + 0.12)
                    + 0.6 * cover(ax + k * size * 0.5, ay + s * size * 0.5, soft + 0.2);
            }
            halo *= glow / 19.0;
        }
        let k = a * 4.5 + halo * 1.5;
        if k <= 0.0 { c } else { add_light(c, colour.map(|v| v * k)) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::{Value, catalog};

    fn with(op: &str, set: &[(&str, Value)]) -> Params {
        let mut p = catalog().get(op).map(|s| Params::defaults(&s.params)).unwrap_or_default();
        for (k, v) in set {
            p.set(k, v.clone());
        }
        p
    }

    fn mean(img: &Image) -> f32 {
        img.data.iter().map(|c| luma(*c)).sum::<f32>() / img.data.len() as f32
    }

    fn diff(a: &Image, b: &Image) -> f32 {
        a.data.iter().zip(&b.data).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>()).sum::<f32>() / a.data.len() as f32
    }

    fn options(op: &str, key: &str) -> Vec<String> {
        let spec = catalog().get(op).and_then(|s| s.params.iter().find(|p| p.key == key)).expect("setting");
        match &spec.kind {
            neodag::ParamKind::Choice { options, .. } => options.clone(),
            _ => panic!("{op}.{key} is not a choice"),
        }
    }

    #[test]
    fn auto_balance_brings_dim_and_bright_photos_together() {
        let img = crate::sample::scene(120, 80);
        let shade = |k: f32| img.with_data(img.data.iter().map(|c| [c[0] * k, c[1] * k, c[2] * k, c[3]]).collect());
        let (dim, bright) = (shade(0.35), shade(1.0));
        let p = with("auto_tone", &[]);
        let level = |i: &Image| mean(&auto_tone(i, &p, &Ctx::full(i)));
        let (before, after) = ((mean(&dim) - mean(&bright)).abs(), (level(&dim) - level(&bright)).abs());
        assert!(after < 0.2 * before, "{before} apart before, {after} after");
    }

    #[test]
    fn middle_tone_moves_the_middle_and_keeps_the_ends() {
        let img = Image::from_pixels(3, 1, vec![[0.0, 0.0, 0.0, 1.0], [0.4, 0.4, 0.4, 1.0], [1.0, 1.0, 1.0, 1.0]]);
        let at = |m: f64| middle_tone(&img, &with("middle_tone", &[("middle", Value::Num(m))]), &Ctx::full(&img)).data;
        let (low, high) = (at(0.3), at(0.6));
        assert!(low[1][0] < 0.4 && high[1][0] > 0.4, "{} {}", low[1][0], high[1][0]);
        for o in [&low, &high] {
            assert!(o[0][0] < 0.02 && o[2][0] > 0.95, "{o:?}");
        }
    }

    #[test]
    fn rays_only_add_light() {
        let img = crate::sample::scene(120, 80);
        let ctx = Ctx::full(&img);
        let off = light_rays(&img, &with("light_rays", &[("intensity", Value::Num(0.0)), ("haze", Value::Num(0.0))]), &ctx);
        assert!(diff(&img, &off) < 1e-3);
        let on = light_rays(&img, &with("light_rays", &[]), &ctx);
        assert!(on.data.iter().zip(&img.data).all(|(o, i)| luma(*o) >= luma(*i) - 0.01));
        assert!(mean(&on) > mean(&img));
    }

    #[test]
    fn every_cast_light_lights_some_of_the_picture_and_shades_the_rest() {
        let img = Image::from_pixels(240, 160, vec![[0.5, 0.5, 0.5, 1.0]; 240 * 160]);
        let ctx = Ctx::look(&img);
        let mut seen: Vec<Image> = Vec::new();
        for kind in options("cast_light", "kind") {
            let out = cast_light(&img, &with("cast_light", &[("kind", Value::Text(kind.clone()))]), &ctx);
            let l: Vec<f32> = out.data.iter().map(|c| luma(*c)).collect();
            let share = |f: &dyn Fn(&f32) -> bool| l.iter().filter(|v| f(v)).count() as f32 / l.len() as f32;
            assert!(share(&|v| *v > 0.51) > 0.03 && share(&|v| *v < 0.45) > 0.1, "{kind}: no light, or no shade");
            assert!(seen.iter().all(|s| diff(s, &out) > 0.01), "{kind} is like another kind");
            seen.push(out);
        }
    }

    #[test]
    fn more_particles_change_more_and_none_change_nothing() {
        let img = crate::sample::scene(200, 140);
        let ctx = Ctx::full(&img);
        for kind in options("particles", "kind") {
            let at = |n: f64| particles(&img, &with("particles", &[("kind", Value::Text(kind.clone())), ("amount", Value::Num(n))]), &ctx);
            assert!(diff(&img, &at(0.0)) < 1e-4, "{kind}");
            assert!(diff(&img, &at(0.8)) > diff(&img, &at(0.2)), "{kind}");
        }
    }

    #[test]
    fn a_slow_field_looks_the_same_on_a_coarse_lattice_and_in_a_corner_of_the_canvas() {
        let img = crate::sample::scene(300, 200);
        let ctx = Ctx::full(&img);
        let wave = |x: f64, y: f64| {
            let v = |k: f64| (0.5 + 0.4 * ((x + k * y) / 90.0).sin()) as f32;
            [v(0.3), v(0.7), v(-0.5)]
        };
        let (exact, coarse) = (slow_field(&img, &ctx, 1, wave), slow_field(&img, &ctx, 5, wave));
        assert!(exact.data.iter().zip(&coarse.data).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.004)));
        let part = Image::from_pixels(50, 40, vec![[0.0; 4]; 2000]);
        let there = slow_field(&part, &Ctx { origin: [123, 77], ..ctx }, 5, wave);
        assert!((0..2000).all(|i| (0..3).all(|k| (there.data[i][k] - coarse.data[(77 + i / 50) * 300 + 123 + i % 50][k]).abs() < 1e-6)));
    }

    #[test]
    fn a_wet_street_leaves_the_scene_above_it_dry() {
        let img = crate::sample::scene(120, 100);
        let out = wet_ground(&img, &with("wet_ground", &[("line", Value::Num(0.6))]), &Ctx::full(&img));
        assert!(out.data[..120 * 58] == img.data[..120 * 58]);
        assert!(out.data[120 * 70..] != img.data[120 * 70..]);
    }

    #[test]
    fn a_date_stamp_is_small_and_in_its_corner() {
        let img = Image::from_pixels(300, 200, vec![[0.3, 0.3, 0.3, 1.0]; 300 * 200]);
        let out = date_stamp(&img, &with("date_stamp", &[]), &Ctx::look(&img));
        let touched: Vec<usize> = (0..img.data.len()).filter(|i| diff_at(&img, &out, *i) > 0.1).collect();
        assert!(!touched.is_empty() && touched.len() < img.data.len() / 10, "{} pixels", touched.len());
        assert!(touched.iter().all(|i| i / 300 > 100), "the date sits at the bottom");
    }

    fn diff_at(a: &Image, b: &Image, i: usize) -> f32 {
        (0..3).map(|k| (a.data[i][k] - b.data[i][k]).abs()).sum()
    }

    #[test]
    fn collages_are_torn_anew_with_another_seed() {
        let img = crate::sample::scene(160, 120);
        let ctx = Ctx::full(&img);
        for (op, f) in [("torn_strips", torn_strips as super::super::Kernel), ("print_wall", print_wall)] {
            let at = |seed: f64| f(&img, &with(op, &[("seed", Value::Num(seed))]), &ctx);
            assert!(at(1.0).data == at(1.0).data, "{op}");
            assert!(diff(&at(1.0), &at(2.0)) > 0.005, "{op}");
        }
    }
}
