//! Art tools that redraw a photograph in a new medium: op-art line fields, particle dispersion,
//! strokes that flow with the forms, textiles, aged surfaces, rainbow interference, fibre bleed and
//! tracking overlays. Every pattern is laid out in absolute canvas coordinates, so a band of a
//! picture renders exactly as the same part of the whole.

use super::graphic::{plane_at, smooth_luma};
use super::{luma_plane, map_xy};
use crate::blur;
use crate::color::{hue_angle, hue_color, luma, mix, smoothstep};
use crate::fast;
use crate::image::{Ctx, Image};
use crate::noise;
use neodag::Params;

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

fn rgb(c: [f32; 4]) -> [f32; 3] {
    [c[0], c[1], c[2]]
}

fn out(c: [f32; 3], alpha: f32) -> [f32; 4] {
    [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), alpha]
}

/// The picture's colour carried towards full brightness, for lines that glow in its own colours.
fn lit(c: [f32; 3], level: f32) -> [f32; 3] {
    let m = c[0].max(c[1]).max(c[2]).max(0.05);
    let k = (0.35 + 0.65 * level.clamp(0.0, 1.0)) / m;
    [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)]
}

/// Rounds each channel to `levels` steps (0 keeps every colour).
fn quantise(c: [f32; 3], levels: i64) -> [f32; 3] {
    if levels < 2 {
        return c;
    }
    let n = (levels - 1) as f32;
    c.map(|v| (v.clamp(0.0, 1.0) * n).round() / n)
}

/// The average colour of a square of side `size` centred on absolute `(cx, cy)`, from 3×3 samples.
fn area_colour(img: &Image, ctx: &Ctx, cx: f32, cy: f32, size: f32) -> [f32; 3] {
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let mut acc = [0.0f32; 3];
    for j in [-1.0f32, 0.0, 1.0] {
        for i in [-1.0f32, 0.0, 1.0] {
            let q = img.sample(cx + i * size * 0.3 - ox, cy + j * size * 0.3 - oy);
            for k in 0..3 {
                acc[k] += q[k] / 9.0;
            }
        }
    }
    acc
}

/// Op-art line fields: the picture drawn only with lines that rise, bend, swell or ripple with its
/// tones. Ridges stack lines that lift over light areas, each hiding the ones behind it; waves
/// ripple harder where the picture is dark; rings and spirals swell around a centre.
pub fn line_field(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let spacing = ctx.px(p.num("spacing")).max(1.5);
    let weight = p.f("weight").clamp(0.0, 1.0);
    let response = p.f("response").clamp(0.0, 1.0);
    let lift = ctx.px(p.num("lift")).max(0.0);
    let wavelength = ctx.px(p.num("wavelength")).max(2.0);
    let jitter = p.f("noise").clamp(0.0, 1.0);
    let arms = p.int("arms").clamp(1, 24) as f32;
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let (ink, paper) = (p.color("ink"), p.color("paper"));
    let picture_lines = p.text("lines") == "picture";
    let centre = [p.num("center_x") * ctx.canvas[0], p.num("center_y") * ctx.canvas[1]];
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let l = smooth_luma(img, ctx.px(p.num("smooth")));
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let tone = |ax: f32, ay: f32| plane_at(&l, w, h, ax - ox - 0.5, ay - oy - 0.5);
    // The share of each period a line covers: its weight alone, or the picture's darkness (so the
    // lines together carry the tones).
    // Dark lines on a light ground carry the shadows; light (or coloured) lines on a dark ground
    // carry the light, so the picture never reads as its own negative.
    let carry_light = luma([paper[0], paper[1], paper[2], 1.0]) < 0.5;
    let cover_of = move |t: f32| {
        let tone = if carry_light { t } else { 1.0 - t };
        mix(weight, 2.0 * weight * tone, response).clamp(0.0, 0.95)
    };
    let c2 = *ctx;
    let colour_at = move |c: [f32; 4], t: f32| if picture_lines { lit(rgb(c), t) } else { ink };
    match p.text("style") {
        "ridges" => {
            let behind = (lift * (1.0 + jitter) / spacing).ceil() as i64 + 2;
            let rise = move |u: f32, k: i64, base: f32| {
                let (bx, by) = (u * ca - base * sa, u * sa + base * ca);
                let t = tone(bx, by);
                let n = if jitter > 0.0 { noise::value2(f64::from(u / (spacing * 0.8)), k as f64 * 3.17, seed) } else { 0.0 };
                (lift * t * (1.0 + jitter * 1.5 * n)).max(0.0)
            };
            map_xy(img, move |x, y, c| {
                let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
                let (u, v) = (ax * ca + ay * sa, -ax * sa + ay * ca);
                let k0 = (v / spacing).floor() as i64;
                // Nearer lines (further down the stack) hide those behind: walk from the front.
                for k in (k0 - 1..=k0 + behind).rev() {
                    let base = k as f32 * spacing;
                    let r = rise(u, k, base);
                    let yk = base - r;
                    let half =
                        (0.5 * spacing * cover_of(if carry_light { r / lift.max(1e-3) } else { 1.0 - r / lift.max(1e-3) })).max(0.45);
                    if v < yk - half - 1.0 || v > base + half {
                        continue;
                    }
                    let slope = (rise(u + 1.0, k, base) - rise(u - 1.0, k, base)) * 0.5;
                    let d = (v - yk).abs() / (1.0 + slope * slope).sqrt();
                    let cover = 1.0 - smoothstep(half - 0.5, half + 0.5, d);
                    let t = tone(ax, ay);
                    return out(mix3(paper, colour_at(c, t.max(r / lift.max(1e-3))), cover), c[3]);
                }
                out(paper, c[3])
            })
        }
        style => {
            let style = style.to_owned();
            // A phase that counts lines; the lines lie where it is a whole number.
            let phase = move |ax: f32, ay: f32, t: f32| -> f32 {
                match style.as_str() {
                    "waves" => {
                        let (u, v) = (ax * ca + ay * sa, -ax * sa + ay * ca);
                        (v + lift * (1.0 - t) * fast::sin_turns(u / wavelength)) / spacing
                    }
                    // Engraved relief: parallel lines bowed by the picture's light, as if the
                    // surface were raised where it is bright.
                    "relief" => (-ax * sa + ay * ca - lift * t) / spacing,
                    "spiral" => {
                        let (dx, dy) = (ax - centre[0] as f32, ay - centre[1] as f32);
                        let r = (dx * dx + dy * dy).sqrt();
                        (r + lift * t) / spacing + arms * hue_angle(dy, dx) / 360.0
                    }
                    _ => {
                        let (dx, dy) = (ax - centre[0] as f32, ay - centre[1] as f32);
                        ((dx * dx + dy * dy).sqrt() + lift * t) / spacing
                    }
                }
            };
            map_xy(img, move |x, y, c| {
                let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
                let t = tone(ax, ay);
                let f = phase(ax, ay, t);
                // Phase change per pixel (whole turns between neighbours removed, for spirals).
                let wrap = |d: f32| d - d.round();
                let gx = wrap(phase(ax + 1.0, ay, tone(ax + 1.0, ay)) - phase(ax - 1.0, ay, tone(ax - 1.0, ay))) * 0.5;
                let gy = wrap(phase(ax, ay + 1.0, tone(ax, ay + 1.0)) - phase(ax, ay - 1.0, tone(ax, ay - 1.0))) * 0.5;
                let g = (gx * gx + gy * gy).sqrt().max(1e-4);
                let d = (f - f.round()).abs() / g;
                let half = (0.5 * cover_of(t) / g).max(0.45);
                // Lines finer than a pixel fade to their average instead of shimmering.
                let fine = smoothstep(0.35, 0.6, g);
                let cover = mix(1.0 - smoothstep(half - 0.5, half + 0.5, d), cover_of(t), fine);
                out(mix3(paper, colour_at(c, t), cover), c[3])
            })
        }
    }
}

/// The picture breaking into square particles that blow away along a direction: holes where they
/// left, particles shrinking and fading as they fly, and specks of dust along their paths.
pub fn disperse(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let dist = ctx.px(p.num("distance")).max(0.0);
    let size = ctx.px(p.num("particle")).max(1.0);
    let amount = p.f("amount").clamp(0.0, 1.0);
    let start = p.f("start").clamp(0.0, 1.0);
    let scatter = p.f("scatter").clamp(0.0, 1.0);
    let dust = p.f("dust").clamp(0.0, 1.0);
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (cw, ch) = (ctx.canvas[0].max(1.0) as f32, ctx.canvas[1].max(1.0) as f32);
    let (ox, oy) = (ctx.origin[0], ctx.origin[1]);
    // How far along the direction a point lies across the canvas (0 where the frame starts in that
    // direction, 1 where it ends), roughened so the break-up has an organic front.
    let extent = ca.abs() * cw + sa.abs() * ch;
    let chance = move |ax: f32, ay: f32| -> f32 {
        let t = 0.5 + ((ax - 0.5 * cw) * ca + (ay - 0.5 * ch) * sa) / extent.max(1.0);
        let rough = 0.22 * noise::fbm(f64::from(ax / (size * 14.0)), f64::from(ay / (size * 14.0)), 3, seed ^ 0xd15);
        smoothstep(start - 0.05, start + 0.45, t + rough) * (0.25 + 0.95 * amount)
    };
    let broken = move |gx: i64, gy: i64| -> Option<f32> {
        let (ax, ay) = ((gx as f32 + 0.5) * size, (gy as f32 + 0.5) * size);
        let c = chance(ax, ay);
        (noise::rand(gx, gy, seed, 401) < c).then_some(c)
    };
    let backdrop: [f32; 3] = p.color("color");
    let fill = p.text("fill").to_owned();
    let behind = if fill == "blur" { Some(blur::gaussian(img, (size * 4.0).min(40.0 * ctx.scale.max(0.05)))) } else { None };
    // The picture with holes where particles left.
    let mut data: Vec<[f32; 4]> = img.data.clone();
    for (i, px) in data.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let (ax, ay) = ((ox + x as i64) as f32 + 0.5, (oy + y as i64) as f32 + 0.5);
        let (gx, gy) = ((ax / size).floor() as i64, (ay / size).floor() as i64);
        if broken(gx, gy).is_some() {
            let b = match &behind {
                Some(b) => rgb(b.data[i]),
                None if fill == "picture" => rgb(*px),
                None => backdrop,
            };
            *px = [b[0], b[1], b[2], px[3]];
        }
    }
    // Every particle that can land on this buffer, in one fixed order (rows of the absolute grid),
    // painted over what is there.
    let reach = dist * (1.0 + scatter) + size * 2.0;
    let gx0 = ((ox as f32 - reach) / size).floor() as i64;
    let gx1 = (((ox + w as i64) as f32 + reach) / size).ceil() as i64;
    let gy0 = ((oy as f32 - reach) / size).floor() as i64;
    let gy1 = (((oy + h as i64) as f32 + reach) / size).ceil() as i64;
    let mut paint = |cx: f32, cy: f32, side: f32, colour: [f32; 3], alpha: f32| {
        let half = side * 0.5;
        let (x0, x1) = ((cx - half - ox as f32).floor() as i64, (cx + half - ox as f32).ceil() as i64);
        let (y0, y1) = ((cy - half - oy as f32).floor() as i64, (cy + half - oy as f32).ceil() as i64);
        for y in y0.max(0)..y1.min(h as i64) {
            let fy = ((half + 0.5 - ((y + oy) as f32 + 0.5 - cy).abs()).clamp(0.0, 1.0)).min(1.0);
            for x in x0.max(0)..x1.min(w as i64) {
                let fx = (half + 0.5 - ((x + ox) as f32 + 0.5 - cx).abs()).clamp(0.0, 1.0);
                let a = fx * fy * alpha;
                if a > 0.0 {
                    let o = &mut data[y as usize * w + x as usize];
                    for k in 0..3 {
                        o[k] = mix(o[k], colour[k], a);
                    }
                }
            }
        }
    };
    for gy in gy0..=gy1 {
        for gx in gx0..=gx1 {
            let Some(c) = broken(gx, gy) else { continue };
            let (cx, cy) = ((gx as f32 + 0.5) * size, (gy as f32 + 0.5) * size);
            let (bx, by) = (cx - ox as f32, cy - oy as f32);
            let src = img.sample(bx, by);
            let r = noise::rand(gx, gy, seed, 402);
            let flight = dist * (0.06 + 0.94 * r * r) * (0.35 + 0.65 * c.min(1.0));
            let side_k = (noise::rand(gx, gy, seed, 403) - 0.5) * 2.0 * scatter;
            let (dx, dy) = (ca - sa * side_k, sa + ca * side_k);
            let k = flight / dist.max(1e-3);
            let side = size * (1.0 - 0.55 * k) * (0.7 + 0.45 * noise::rand(gx, gy, seed, 404));
            let alpha = (1.0 - 0.8 * k * k).clamp(0.0, 1.0);
            if dust > 0.0 {
                for s in 0..3u64 {
                    if noise::rand(gx, gy, seed, 410 + s) > dust {
                        continue;
                    }
                    let f = 0.15 + 0.7 * noise::rand(gx, gy, seed, 420 + s);
                    let wob = (noise::rand(gx, gy, seed, 430 + s) - 0.5) * size * 2.0;
                    paint(cx + dx * flight * f - sa * wob, cy + dy * flight * f + ca * wob, (size * 0.3).max(0.9), rgb(src), alpha * 0.75);
                }
            }
            paint(cx + dx * flight, cy + dy * flight, side, rgb(src), alpha);
        }
    }
    img.with_data(data)
}

/// Strokes that follow the forms of the picture (line-integral convolution along its edges):
/// engraved lines, woodcut gouges, or swirling paint.
pub fn flow(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w < 3 || h < 3 {
        return img.clone();
    }
    let style = match p.text("style") {
        "woodcut" => 1,
        "paint" => 2,
        _ => 0,
    };
    let length = ctx.px(p.num("length")).max(1.0);
    let spacing = ctx.px(p.num("spacing")).max(0.7);
    let smooth = ctx.px(p.num("smooth")).max(0.8);
    let contrast = p.f("contrast").clamp(0.0, 1.0);
    let relief = p.f("relief").clamp(0.0, 1.0);
    let (ink, paper) = (p.color("ink"), p.color("paper"));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (sa, ca) = (2.0 * p.f("angle").to_radians()).sin_cos();
    // The structure tensor, smoothed: its weaker direction runs along edges and forms.
    let l = smooth_luma(img, (spacing * 0.35).max(0.6));
    let (mut xx, mut xy, mut yy) = (vec![0.0f32; w * h], vec![0.0f32; w * h], vec![0.0f32; w * h]);
    for y in 0..h {
        for x in 0..w {
            let at = |x: usize, y: usize| l[y * w + x];
            let (xl, xr, yu, yd) = (x.saturating_sub(1), (x + 1).min(w - 1), y.saturating_sub(1), (y + 1).min(h - 1));
            let gx = at(xr, y) - at(xl, y);
            let gy = at(x, yd) - at(x, yu);
            let i = y * w + x;
            xx[i] = gx * gx;
            xy[i] = gx * gy;
            yy[i] = gy * gy;
        }
    }
    for plane in [&mut xx, &mut xy, &mut yy] {
        blur::blur_plane(plane, w, h, smooth);
    }
    // Stroke direction per pixel: along the form where there is one, else the default angle.
    let dirs: Vec<[f32; 2]> = (0..w * h)
        .map(|i| {
            let (a, b, d) = (xx[i], xy[i], yy[i]);
            let (vx, vy) = (a - d, 2.0 * b);
            let strength = (vx * vx + vy * vy).sqrt();
            let calm = 2e-4;
            let (vx, vy) = (vx + ca * calm, vy + sa * calm);
            let _ = strength;
            let ang = hue_angle(vy, vx).to_radians() * 0.5 + std::f32::consts::FRAC_PI_2;
            let (s, c) = ang.sin_cos();
            [c, s]
        })
        .collect();
    let steps = ((length / 1.0).ceil() as usize).clamp(2, 40);
    let step = length / steps as f32;
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let texture_noise = noise::ValueNoise::new(seed);
    let texture = move |ax: f32, ay: f32| texture_noise.value2(f64::from(ax / spacing), f64::from(ay / spacing));
    let weights: Vec<f32> = (0..steps).map(|i| 0.5 + 0.5 * fast::cos_turns(0.5 * i as f32 / steps as f32)).collect();
    // Woodcut tones fall into a few cut levels; engraving keeps them continuous.
    let gain = 1.4 + 0.35 * (length / spacing).sqrt();
    map_xy(img, move |x, y, c| {
        let dir_at = |px: f32, py: f32| {
            let (ix, iy) = ((px.round() as i64).clamp(0, w as i64 - 1) as usize, (py.round() as i64).clamp(0, h as i64 - 1) as usize);
            dirs[iy * w + ix]
        };
        let (mut acc, mut wsum) = (0.0f32, 0.0f32);
        let mut col = [0.0f32; 3];
        for sign in [1.0f32, -1.0] {
            let (mut px, mut py) = (x as f32, y as f32);
            let mut prev = dir_at(px, py);
            prev = [prev[0] * sign, prev[1] * sign];
            for (i, &wgt) in weights.iter().enumerate() {
                if !(sign < 0.0 && i == 0) {
                    let (ax, ay) = (px + ox + 0.5, py + oy + 0.5);
                    acc += texture(ax, ay) * wgt;
                    wsum += wgt;
                    if style == 2 {
                        let q = img.sample(px, py);
                        for k in 0..3 {
                            col[k] += q[k] * wgt;
                        }
                    }
                }
                let mut d = dir_at(px, py);
                if d[0] * prev[0] + d[1] * prev[1] < 0.0 {
                    d = [-d[0], -d[1]];
                }
                prev = d;
                px += d[0] * step;
                py += d[1] * step;
            }
        }
        let n = (0.5 + 0.5 * gain * acc / wsum.max(1e-6)).clamp(0.0, 1.0);
        let t = l[y * w + x];
        match style {
            2 => {
                let k = 1.0 / wsum.max(1e-6);
                let base = [col[0] * k, col[1] * k, col[2] * k];
                // Bristle ridges catch the light.
                let shade = 1.0 + relief * 0.55 * (n - 0.5);
                let l0 = luma([base[0], base[1], base[2], 1.0]);
                let vivid = 1.0 + contrast * 0.5;
                out(base.map(|v| (l0 + (v - l0) * vivid) * shade), c[3])
            }
            _ => {
                let mut dark = 1.0 - t;
                dark = ((dark - 0.5) * (1.0 + 2.5 * contrast) + 0.5).clamp(0.0, 1.0);
                if style == 1 {
                    // Cut levels: paper, two hatched greys, solid ink.
                    let q = (dark * 3.0).floor() / 3.0;
                    dark = mix(q, dark, 0.25).clamp(0.0, 1.0);
                }
                let soft = if style == 1 { 0.03 } else { 0.08 };
                let cover = smoothstep(n - soft, n + soft, dark);
                // A hint of relief: ink sits slightly raised.
                let shade = 1.0 - relief * 0.15 * cover;
                out(mix3(paper, ink.map(|v| v * shade), cover), c[3])
            }
        }
    })
}

/// Turns the picture into fabric: cross-stitch on even-weave cloth, a woven tapestry, a knit, or
/// a fine canvas weave pressed into the picture.
pub fn textile(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let size = ctx.px(p.num("stitch")).max(2.0);
    let levels = p.int("levels");
    let relief = p.f("relief").clamp(0.0, 1.0);
    let blank = p.f("blank").clamp(0.0, 1.0);
    let fabric = p.color("fabric");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    let style = p.text("style").to_owned();
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        match style.as_str() {
            "tapestry" => {
                // Rows of weft threads passing over warps; each pass is one coloured bump, offset
                // by half a bump on alternate rows.
                let rh = size * 0.5;
                let row = (ay / rh).floor();
                let shift = if (row as i64).rem_euclid(2) == 1 { 0.5 } else { 0.0 };
                let bx = ((ax / size) + shift).floor();
                let (lx, ly) = ((ax / size) + shift - bx, ay / rh - row);
                let cx = (bx - shift + 0.5) * size;
                let cy = (row + 0.5) * rh;
                let thread = quantise(area_colour(img, &c2, cx, cy, size), levels);
                // Each bump is round across and tapers at its ends.
                let across = (1.0 - (2.0 * ly - 1.0).powi(2)).max(0.0).sqrt();
                let along = (1.0 - (2.0 * lx - 1.0).powi(4)).max(0.0);
                let fibre = 0.92 + 0.08 * noise::value2(f64::from(ax / (size * 0.12)), f64::from(ay / (size * 0.9)), seed);
                let shade = mix(1.0, (0.45 + 0.65 * across) * (0.7 + 0.3 * along) * fibre, relief);
                out(thread.map(|v| v * shade), c[3])
            }
            "knit" => {
                let rh = size * 0.78;
                let (row, col) = ((ay / rh).floor(), (ax / size).floor());
                let (lx, ly) = (ax / size - col, ay / rh - row);
                let yarn = quantise(area_colour(img, &c2, (col + 0.5) * size, (row + 0.5) * rh, size), levels);
                // Two legs of a V, each a tilted oval; the legs of the row below show between them.
                let leg = |cx: f32, tilt: f32, ly: f32| -> f32 {
                    let (dx, dy) = (lx - cx - tilt * (ly - 0.5), ly - 0.5);
                    let r = (dx / 0.24).powi(2) + (dy / 0.62).powi(2);
                    (1.0 - r).max(0.0)
                };
                let a = leg(0.27, -0.42, ly).max(leg(0.73, 0.42, ly));
                let below = leg(0.27, -0.42, ly + 1.0).max(leg(0.73, 0.42, ly + 1.0)) * 0.8;
                let v = a.max(below);
                let fuzz = 0.94 + 0.06 * noise::value2(f64::from(ax / (size * 0.08)), f64::from(ay / (size * 0.08)), seed);
                let shade = mix(1.0, (0.35 + 0.75 * v.sqrt()) * fuzz, relief);
                out(yarn.map(|v| v * shade), c[3])
            }
            "canvas" => {
                // A plain weave: alternate cells carry the warp or the weft on top.
                let (i, j) = ((ax / size).floor() as i64, (ay / size).floor() as i64);
                let (lx, ly) = (ax / size - i as f32, ay / size - j as f32);
                let over = (i + j).rem_euclid(2) == 0;
                let t = if over { ly } else { lx };
                let round = (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
                let slub = 0.96 + 0.08 * noise::value2(f64::from(ax / (size * 3.0)), f64::from(ay / (size * 0.7)), seed);
                let shade = 1.0 + relief * 0.45 * (round * slub - 0.75);
                out(rgb(c).map(|v| v * shade), c[3])
            }
            _ => {
                // Cross-stitch: two diagonal strands per square of even-weave cloth.
                let (i, j) = ((ax / size).floor(), (ay / size).floor());
                let (lx, ly) = (ax / size - i, ay / size - j);
                let thread = quantise(area_colour(img, &c2, (i + 0.5) * size, (j + 0.5) * size, size), levels);
                let weave = {
                    let (u, v) = ((ax / (size * 0.25)).fract(), (ay / (size * 0.25)).fract());
                    0.93 + 0.07 * ((u - 0.5).abs() + (v - 0.5).abs())
                };
                let hole = {
                    let (u, v) = (lx.min(1.0 - lx), ly.min(1.0 - ly));
                    smoothstep(0.03, 0.11, (u * u + v * v).sqrt())
                };
                let mut cloth = fabric.map(|v| v * weave * mix(1.0, 0.55 + 0.45 * hole, relief));
                let stitched = luma([thread[0], thread[1], thread[2], 1.0]) < 1.0 - blank;
                if !stitched {
                    return out(cloth, c[3]);
                }
                let hw = 0.27;
                let strand = |d: f32, along: f32| -> Option<f32> {
                    if d > hw {
                        return None;
                    }
                    let round = (1.0 - (d / hw).powi(2)).max(0.0).sqrt();
                    // Plied fibres twist across the strand.
                    let twist = 0.82 + 0.18 * fast::sin_turns(along * 7.0 + d * 9.0);
                    let ends = smoothstep(0.0, 0.1, along.min(1.0 - along));
                    Some((0.5 + 0.6 * round) * twist * mix(0.8, 1.0, ends))
                };
                let s2 = std::f32::consts::FRAC_1_SQRT_2;
                let (d1, a1) = ((lx - ly).abs() * s2, (lx + ly) * 0.5);
                let (d2, a2) = ((lx + ly - 1.0).abs() * s2, (lx - ly + 1.0) * 0.5);
                let near = d1.min(d2);
                let shadow = 1.0 - relief * 0.35 * (1.0 - smoothstep(hw, hw * 1.7, near));
                cloth = cloth.map(|v| v * shadow);
                let o = if let Some(s) = strand(d2, a2) {
                    thread.map(|v| v * mix(1.0, s, relief))
                } else if let Some(s) = strand(d1, a1) {
                    thread.map(|v| v * mix(1.0, s * 0.88, relief))
                } else {
                    cloth
                };
                out(o, c[3])
            }
        }
    })
}

/// The nearest site of a jittered grid of `size` around absolute `(x, y)`: the distance to its
/// cell's border, the cell's id, and the distance to the nearest border shared with a cell that
/// `marked` picks (`f32::MAX` when no neighbour is marked).
fn voronoi(x: f32, y: f32, size: f32, seed: u64, marked: impl Fn((i64, i64)) -> bool) -> (f32, (i64, i64), f32) {
    let (gx, gy) = ((x / size).floor() as i64, (y / size).floor() as i64);
    let site = |i: i64, j: i64| {
        let jx = noise::rand(i, j, seed, 501) * 0.9 + 0.05;
        let jy = noise::rand(i, j, seed, 502) * 0.9 + 0.05;
        [(i as f32 + jx) * size, (j as f32 + jy) * size]
    };
    let mut best = (f32::MAX, (gx, gy), [0.0f32; 2]);
    for j in -1..=1 {
        for i in -1..=1 {
            let s = site(gx + i, gy + j);
            let d = (s[0] - x).powi(2) + (s[1] - y).powi(2);
            if d < best.0 {
                best = (d, (gx + i, gy + j), s);
            }
        }
    }
    let a = best.2;
    let (mut edge, mut to_marked) = (f32::MAX, f32::MAX);
    for j in -2..=2 {
        for i in -2..=2 {
            let id = (best.1.0 + i, best.1.1 + j);
            if id == best.1 {
                continue;
            }
            let b = site(id.0, id.1);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = (dx * dx + dy * dy).sqrt().max(1e-6);
            let (mx, my) = ((a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5);
            let d = -((x - mx) * dx + (y - my) * dy) / len;
            edge = edge.min(d);
            if d < to_marked && marked(id) {
                to_marked = d;
            }
        }
    }
    (edge, best.1, to_marked)
}

/// Aged surfaces: the fine craquelure of old varnish, a poster peeling off a wall in flakes, or
/// dry earth split into plates.
pub fn cracks(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let size = ctx.px(p.num("cell")).max(3.0);
    let width = ctx.px(p.num("width")).max(0.0);
    let depth = p.f("depth").clamp(0.0, 1.0);
    let peel = p.f("peel").clamp(0.0, 1.0);
    let rough = p.f("roughness").clamp(0.0, 1.0);
    let under = p.color("under");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let style = match p.text("style") {
        "peeling" => 1,
        "dry_earth" => 2,
        _ => 0,
    };
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        // Cracks wander: the plane is warped before the cells are found.
        let warp = |s: f32, k: u64| {
            let f = f64::from(1.0 / (s * 0.6));
            let wx = noise::fbm(f64::from(ax) * f, f64::from(ay) * f, 3, seed ^ k);
            let wy = noise::fbm(f64::from(ax) * f + 31.7, f64::from(ay) * f - 12.4, 3, seed ^ k);
            (ax + wx * s * 0.35 * rough, ay + wy * s * 0.35 * rough)
        };
        let (wx, wy) = warp(size, 0x11);
        let (edge, id, _) = voronoi(wx, wy, size, seed, |_| false);
        let base = rgb(c);
        match style {
            1 => {
                // Flakes of the poster are gone in clusters; their torn rims show the paper's white
                // core, and the wall beneath is shaded by the lifted edge.
                let fine = size * 0.4;
                let (fx, fy) = warp(fine, 0x22);
                // Whole patches come away: a flake is gone where a slow field, sampled at the flake,
                // is past a threshold set by the peel amount, with a little chance at the margin.
                let field = |id: (i64, i64), s: f32| {
                    let (cx, cy) = ((id.0 as f32 + 0.5) * s, (id.1 as f32 + 0.5) * s);
                    0.5 + 0.5 * noise::fbm(f64::from(cx / (size * 3.0)), f64::from(cy / (size * 3.0)), 3, seed ^ 0x99)
                        + 0.12 * (noise::rand(id.0, id.1, seed, 513) - 0.5)
                };
                let cut = 1.0 - peel * 0.75;
                let cluster = field(id, size);
                let fine_gone = |id: (i64, i64)| field(id, fine) > cut;
                let (fe, fid, to_hole) = voronoi(fx, fy, fine, seed ^ 0x77, fine_gone);
                let rim = width.max(1.0) * (1.2 + 1.6 * noise::value2(f64::from(ax / 7.0), f64::from(ay / 7.0), seed ^ 0x3).abs());
                if fine_gone(fid) {
                    // The wall is shaded only near the paper that still hangs on.
                    let (_, _, to_paper) = voronoi(fx, fy, fine, seed ^ 0x77, |id| !fine_gone(id));
                    let wall_tex = 0.88 + 0.12 * noise::fbm(f64::from(ax / 5.0), f64::from(ay / 5.0), 2, seed ^ 0x5);
                    let shade = 1.0 - depth * 0.5 * (1.0 - smoothstep(0.0, rim * 4.0, to_paper));
                    return out(under.map(|v| v * wall_tex * shade), c[3]);
                }
                if to_hole < rim {
                    // Torn paper: its white core, a little shaded towards the tear.
                    let core = [0.96, 0.95, 0.92].map(|v: f32| v * (0.9 + 0.1 * (to_hole / rim)));
                    return out(core, c[3]);
                }
                let crack = 1.0 - smoothstep(width * 0.35 - 0.5, width * 0.35 + 0.5, fe);
                let lifted = 1.0 - depth * 0.15 * (1.0 - smoothstep(rim, rim * 5.0, to_hole));
                let o = mix3(base.map(|v| v * lifted), base.map(|v| v * (1.0 - depth * 0.7)), crack * 0.5 * cluster);
                out(o, c[3])
            }
            2 => {
                let gap = width.max(1.0) * 2.5;
                let inner = smoothstep(0.0, gap, edge);
                if inner <= 0.0 {
                    return out(base.map(|v| v * (1.0 - depth) * 0.35), c[3]);
                }
                // Plates curl up at their edges and catch the light from the upper left.
                let lift = 1.0 - smoothstep(gap, gap + size * 0.25, edge);
                let light = 0.5 + 0.5 * noise::rand(id.0, id.1, seed, 521);
                let shade = mix(1.0 - depth * 0.6, 1.0 + 0.25 * depth * (light - 0.5) + 0.2 * depth * lift, inner);
                out(base.map(|v| v * shade), c[3])
            }
            _ => {
                // Craquelure: a network of fine cracks in two sizes, each little plate cupped.
                let small = size * 0.38;
                let (sx, sy) = warp(small, 0x33);
                let (se, sid, _) = voronoi(sx, sy, small, seed ^ 0x55, |_| false);
                let partial = noise::rand(sid.0, sid.1, seed, 531) < 0.55;
                let main = 1.0 - smoothstep(width * 0.5 - 0.5, width * 0.5 + 0.5, edge);
                let minor = if partial { 1.0 - smoothstep(width * 0.3 - 0.5, width * 0.3 + 0.5, se) } else { 0.0 };
                let crack = main.max(minor * 0.8);
                let cup = 1.0 - depth * 0.18 * (1.0 - smoothstep(0.0, size * 0.22, edge.min(if partial { se } else { f32::MAX })));
                let dark = base.map(|v| v * (1.0 - depth * 0.85));
                out(mix3(base.map(|v| v * cup), dark, crack), c[3])
            }
        }
    })
}

/// Rainbow interference: tones turned into bands of spectral colour, with a carrier ripple and a
/// grain of signal noise in the fringes.
pub fn interference(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let bands = p.f("bands").max(0.1);
    let wavelength = ctx.px(p.num("wavelength"));
    let ripple = p.f("ripple").clamp(0.0, 2.0);
    let grain = p.f("noise").clamp(0.0, 1.0);
    let strength = p.f("strength").clamp(0.0, 1.0);
    let keep = p.f("keep").clamp(0.0, 1.0);
    let shift = p.f("shift") / 360.0;
    let (sa, ca) = p.f("angle").to_radians().sin_cos();
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let l = smooth_luma(img, ctx.px(p.num("smooth")));
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let t = l[y * w + x];
        let carrier = if wavelength > 0.5 { ripple * 0.25 * fast::sin_turns((ax * ca + ay * sa) / wavelength) } else { 0.0 };
        let n = (noise::rand(c2.ax(x), c2.ay(y), seed, 601) - 0.5) * grain * 0.6;
        let phase = t * bands + carrier + n + shift;
        let hue = phase.rem_euclid(1.0) * 360.0;
        let spec = hue_color(hue);
        let body = mix(1.0, 0.2 + 1.05 * t, keep);
        let o = mix3(rgb(c), spec.map(|v| v * body), strength);
        out(o, c[3])
    })
}

/// Dark (or light) areas grow hair-fine fibres that creep along a flowing field into the rest of
/// the picture, like ink soaking into felt or mould spreading towards the light.
pub fn bleed(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let length = ctx.px(p.num("length")).max(1.0);
    let fibre = ctx.px(p.num("fibre")).max(0.5);
    let density = p.f("density").clamp(0.0, 1.0);
    let curl = ctx.px(p.num("curl")).max(1.0);
    let from_light = p.text("source") == "light";
    let colour_mode = p.text("colour").to_owned();
    let ink = p.color("ink");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let l = luma_plane(img);
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let steps = ((length / 1.5).ceil() as usize).clamp(2, 32);
    let step = length / steps as f32;
    let tinted = colour_mode == "picture";
    // Each step's fall-off, worked out once.
    let falls: Vec<f32> = (1..=steps).map(|i| (1.0 - i as f32 / (steps + 1) as f32).powf(1.2)).collect();
    let flow_noise = noise::FbmNoise::new(2, seed ^ 0xf1b);
    let strands_noise = noise::ValueNoise::new(seed);
    map_xy(img, move |x, y, c| {
        let field = |ax: f32, ay: f32| {
            let a = flow_noise.at(f64::from(ax / curl), f64::from(ay / curl)) * 2.2;
            (fast::cos_turns(a), fast::sin_turns(a))
        };
        let source = |px: f32, py: f32| {
            let v = plane_at(&l, w, h, px, py);
            if from_light { v } else { 1.0 - v }
        };
        let (mut grow, mut strand, mut wsum) = (source(x as f32, y as f32), 0.0f32, 0.0f32);
        let mut tint = rgb(c);
        let mut best = grow;
        for sign in [1.0f32, -1.0] {
            let (mut px, mut py) = (x as f32, y as f32);
            for &fall in &falls {
                let (dx, dy) = field(px + ox, py + oy);
                px += dx * step * sign;
                py += dy * step * sign;
                let s = source(px, py) * fall;
                if s > grow {
                    grow = s;
                }
                if s > best && tinted {
                    best = s;
                    tint = rgb(img.sample(px, py));
                }
                let n = strands_noise.value2(f64::from((px + ox) / fibre), f64::from((py + oy) / fibre));
                strand += n;
                wsum += 1.0;
            }
        }
        let strands = (0.5 + 0.5 * 2.2 * strand / wsum.max(1.0)).clamp(0.0, 1.0);
        let own = source(x as f32, y as f32);
        // Fibres only where the growth reaches beyond the pixel's own tone, thinned by the strand
        // pattern; the source itself stays solid.
        let reach = (grow - own).max(0.0);
        let hair = smoothstep(1.0 - density, 1.0 - density * 0.6, strands) * smoothstep(0.0, 0.2, reach);
        let target = if colour_mode == "ink" { ink } else { tint };
        let amount = (hair * (0.35 + 0.65 * grow) * 1.25).clamp(0.0, 1.0);
        out(mix3(rgb(c), target, amount), c[3])
    })
}

/// 3×5 glyphs drawn for NeoSet's overlays (bit 2 is the left column).
fn glyph(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b011, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'C' => [0b111, 0b100, 0b100, 0b100, 0b111],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        'O' => [0b111, 0b101, 0b101, 0b101, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        ':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        _ => [0; 5],
    }
}

/// Coverage of text drawn from `(x0, y0)` (top-left) with glyph pixels of `unit`, at `(x, y)`.
fn text_cover(text: &[char], x0: f32, y0: f32, unit: f32, x: f32, y: f32) -> bool {
    let (cx, cy) = ((x - x0) / unit, (y - y0) / unit);
    if cx < 0.0 || cy < 0.0 || cy >= 5.0 {
        return false;
    }
    let (col, row) = (cx as usize, cy as usize);
    let (i, c) = (col / 4, col % 4);
    if c == 3 || i >= text.len() {
        return false;
    }
    (glyph(text[i])[row] >> (2 - c)) & 1 == 1
}

struct Mark {
    x: f32,
    y: f32,
    half: [f32; 2],
    label: Vec<char>,
}

/// A tracking overlay: boxes locked onto the busiest parts of the picture, each with corner
/// brackets, a crosshair and a coordinate label, chained by dashed links, or a survey of grids,
/// ticks and readouts. Needs the whole frame (it chooses where to look).
pub fn tracker(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w < 4 || h < 4 {
        return img.clone();
    }
    let count = p.int("boxes").clamp(1, 80) as usize;
    let scale = ctx.px(p.num("size")).max(6.0);
    let line = ctx.px(p.num("line")).max(0.5);
    let colour = p.color("color");
    let labels = p.flag("labels");
    let links = p.flag("links");
    let tint = p.f("tint").clamp(0.0, 1.0);
    let survey = p.text("style") == "survey";
    let seed = p.int("seed") as u64 ^ ctx.seed;
    // Where to look: local detail on a reduced copy, picked greedily with spacing.
    let k = ((scale / 8.0).floor() as usize).clamp(1, 64);
    let (rw, rh) = (w.div_ceil(k), h.div_ceil(k));
    let l = luma_plane(img);
    let mut small = vec![0.0f32; rw * rh];
    let mut count_px = vec![0.0f32; rw * rh];
    for y in 0..h {
        for x in 0..w {
            let i = (y / k) * rw + x / k;
            small[i] += l[y * w + x];
            count_px[i] += 1.0;
        }
    }
    for (s, n) in small.iter_mut().zip(&count_px) {
        *s /= n.max(1.0);
    }
    let mut detail = vec![0.0f32; rw * rh];
    for y in 1..rh.saturating_sub(1) {
        for x in 1..rw.saturating_sub(1) {
            let at = |x: usize, y: usize| small[y * rw + x];
            let gx = at(x + 1, y) - at(x - 1, y);
            let gy = at(x, y + 1) - at(x, y - 1);
            detail[y * rw + x] = (gx * gx + gy * gy).sqrt();
        }
    }
    blur::blur_plane(&mut detail, rw, rh, 1.5);
    let mut order: Vec<usize> = (0..rw * rh).collect();
    let score = |i: usize| detail[i] * (0.6 + 0.8 * noise::rand((i % rw) as i64, (i / rw) as i64, seed, 701));
    order.sort_by(|a, b| score(*b).total_cmp(&score(*a)));
    let mut marks: Vec<Mark> = Vec::new();
    let min_gap = scale * 0.55;
    for i in order {
        if marks.len() >= count {
            break;
        }
        let (x, y) = (((i % rw) as f32 + 0.5) * k as f32, ((i / rw) as f32 + 0.5) * k as f32);
        if marks.iter().any(|m| (m.x - x).abs() < min_gap && (m.y - y).abs() < min_gap) {
            continue;
        }
        let r1 = noise::rand(i as i64, 3, seed, 702);
        let r2 = noise::rand(i as i64, 5, seed, 703);
        let s = scale * (0.35 + 0.9 * r1);
        let half = [s * (0.8 + 0.4 * r2) * 0.5, s * (1.2 - 0.4 * r2) * 0.5];
        let (nx, ny) = ((x / w as f32 * 999.0) as u32, (y / h as f32 * 999.0) as u32);
        let label: Vec<char> = format!("X{nx:03}Y{ny:03}").chars().collect();
        marks.push(Mark { x, y, half, label });
    }
    let unit = (scale * 0.035).max(1.0).round();
    let dash = unit * 4.0;
    let stamp: Vec<char> = format!("REC T+00:{:02}:{:02}", (seed % 60) as u32, ((seed / 60) % 60) as u32).chars().collect();
    map_xy(img, move |x, y, c| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut o = rgb(c);
        let mut ink = 0.0f32;
        let mut plate = 0.0f32;
        let mut inside = 0.0f32;
        let stroke = |d: f32, wdt: f32| 1.0 - smoothstep(wdt * 0.5 - 0.5, wdt * 0.5 + 0.5, d);
        if survey {
            // A fine measuring grid and ticks along the frame.
            let g = scale;
            let (gx, gy) = ((fx / g).fract(), (fy / g).fract());
            let dg = (gx.min(1.0 - gx) * g).min(gy.min(1.0 - gy) * g);
            ink = ink.max(0.35 * stroke(dg, line * 0.6));
            let edge = fx.min(fy).min(w as f32 - fx).min(h as f32 - fy);
            let tick = (fx / (g * 0.25)).fract().min((fy / (g * 0.25)).fract());
            if edge < unit * 3.0 && tick < 0.08 {
                ink = 1.0;
            }
        }
        for (n, m) in marks.iter().enumerate() {
            let (dx, dy) = ((fx - m.x).abs(), (fy - m.y).abs());
            // Box outline, with heavier corner brackets.
            let on_x = (dx - m.half[0]).abs();
            let on_y = (dy - m.half[1]).abs();
            let d_edge = if dx <= m.half[0] + line && dy <= m.half[1] + line { on_x.min(on_y) } else { f32::MAX };
            let corner = dx > m.half[0] * 0.7 && dy > m.half[1] * 0.7;
            if !survey {
                ink = ink.max(stroke(d_edge, if corner { line * 2.2 } else { line }) * if corner { 1.0 } else { 0.8 });
                if dx < m.half[0] && dy < m.half[1] {
                    inside = 1.0;
                }
            }
            // Crosshair.
            let arm = m.half[0].min(m.half[1]) * 0.18;
            if (dx < arm && dy < line * 0.5 + 0.5) || (dy < arm && dx < line * 0.5 + 0.5) {
                ink = 1.0;
            }
            if labels {
                let (lx, ly) = (m.x - m.half[0], m.y - m.half[1] - unit * 7.0);
                let lw = m.label.len() as f32 * unit * 4.0 + unit;
                if fx >= lx && fx < lx + lw && fy >= ly && fy < ly + unit * 7.0 {
                    plate = 1.0;
                    if text_cover(&m.label, lx + unit, ly + unit, unit, fx, fy) {
                        plate = 2.0;
                    }
                }
            }
            if links && n + 1 < marks.len() {
                let b = &marks[n + 1];
                let (vx, vy) = (b.x - m.x, b.y - m.y);
                let len2 = (vx * vx + vy * vy).max(1e-6);
                let t = (((fx - m.x) * vx + (fy - m.y) * vy) / len2).clamp(0.0, 1.0);
                let (px, py) = (m.x + vx * t, m.y + vy * t);
                let d = ((fx - px).powi(2) + (fy - py).powi(2)).sqrt();
                if (t * len2.sqrt() / dash).fract() < 0.55 {
                    ink = ink.max(0.85 * stroke(d, line * 0.7));
                }
            }
        }
        if survey && text_cover(&stamp, unit * 4.0, h as f32 - unit * 9.0, unit, fx, fy) {
            ink = 1.0;
        }
        if inside > 0.0 && tint > 0.0 {
            // Locked regions read a little brighter, washed with the overlay colour.
            o = o.map(|v| (v * (1.0 + 0.25 * tint)).min(1.0));
            o = mix3(
                o,
                [
                    1.0 - (1.0 - o[0]) * (1.0 - colour[0] * 0.5),
                    1.0 - (1.0 - o[1]) * (1.0 - colour[1] * 0.5),
                    1.0 - (1.0 - o[2]) * (1.0 - colour[2] * 0.5),
                ],
                tint,
            );
        }
        if plate >= 2.0 {
            o = [0.02, 0.03, 0.02];
        } else if plate >= 1.0 {
            o = colour;
        }
        out(mix3(o, colour, ink), c[3])
    })
}
