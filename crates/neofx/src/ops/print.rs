//! Print kernels: spot inks, ink spreading into paper, paper stock and print borders.
//!
//! Inks are modelled as filters in linear light: an ink's *density* in each channel is
//! `-ln(transmission)`, densities of overlapping inks add, and paper is white. Paper and borders are
//! functions of absolute canvas position, so they are band-safe and scale with the document.

use super::map_xy;
use crate::blur;
use crate::color::{luma, mix, smoothstep, to_linear, to_srgb};
use crate::image::{Ctx, Image};
use crate::noise;
use neodag::Params;

/// Per-channel density of a colour seen as an ink on white paper.
fn density(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| -crate::fast::ln(to_linear(v.clamp(0.0, 1.0)).max(0.004)))
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn spot_inks(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let da = density(p.color("ink_a"));
    let db = density(p.color("ink_b"));
    let gain = p.f("density");
    let off = ctx.px(p.num("offset"));
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let grain = p.f("grain");
    let gsize = ctx.px(p.num("grain_size")).max(0.35) as f64;
    let seed = p.int("seed") as u64 ^ ctx.seed;
    // Least-squares separation: the two coverages whose inks, stacked, best rebuild each pixel's
    // density. The 2×2 normal equations are the same for every pixel.
    let (aa, bb, ab) = (dot(da, da), dot(db, db), dot(da, db));
    let det = aa * bb - ab * ab;
    let both = [da[0] + db[0], da[1] + db[1], da[2] + db[2]];
    let separate = move |c: [f32; 4]| -> (f32, f32) {
        let d = density([c[0], c[1], c[2]]);
        if det.abs() < 1e-4 * (aa * bb).max(1e-6) {
            // The two inks are (nearly) the same colour: share the work.
            let k = (dot(both, d) / dot(both, both).max(1e-6)).clamp(0.0, 1.0);
            return (k, k);
        }
        let (pa, pb) = (dot(da, d), dot(db, d));
        (((bb * pa - ab * pb) / det).clamp(0.0, 1.0), ((aa * pb - ab * pa) / det).clamp(0.0, 1.0))
    };
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let (ca, _) = separate(c);
        // The second drum prints slightly out of register.
        let shifted = img.sample(x as f32 + 0.5 - cs * off, y as f32 + 0.5 - sn * off);
        let (_, cb) = separate(shifted);
        // Duplicator ink lands as a grainy stochastic screen rather than a smooth film.
        let screen = |cov: f32, stream: u64| {
            let t = 0.5
                + 0.35 * noise::value2(ax as f64 / gsize, ay as f64 / gsize, seed ^ stream)
                + 0.08 * (noise::rand(ax, ay, seed, stream) - 0.5);
            let hard = smoothstep(t - 0.06, t + 0.06, cov);
            mix(cov, hard, grain) * gain
        };
        let (ka, kb) = (screen(ca, 111), screen(cb, 112));
        let mut o = c;
        for i in 0..3 {
            o[i] = to_srgb(crate::fast::exp(-(ka * da[i] + kb * db[i])));
        }
        o
    })
}

pub fn ink_spread(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let spread = ctx.px(p.num("spread"));
    let rough = p.f("roughness");
    let pooling = p.f("pooling");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let fibre = f64::from((spread * 1.3).max(1.0));
    let ink = super::map(img, |c| [1.0 - c[0], 1.0 - c[1], 1.0 - c[2], c[3]]);
    let soaked = blur::gaussian(&ink, spread);
    let c2 = *ctx;
    let w = img.width;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f64, c2.ay(y) as f64);
        // Paper fibres carry the ink further in some places than in others.
        let f = 0.5 + 0.5 * noise::fbm(ax / fibre, ay / fibre, 3, seed);
        let carry = mix(1.0, 0.2 + 1.6 * f, rough);
        let (i0, s) = (ink.data[y * w + x], soaked.data[y * w + x]);
        let mut o = c;
        for ch in 0..3 {
            // Ink only travels outwards, into paper that holds less of it, and unevenly.
            let reach = (s[ch] - i0[ch]).max(0.0) * carry * 1.4;
            // It pools along the inside edge of a stroke as it dries.
            let rim = (i0[ch] - s[ch]).max(0.0) * pooling * 0.8;
            o[ch] = 1.0 - (i0[ch] + reach + rim).min(1.0);
        }
        o
    })
}

/// How a paper stock is built: tooth (bumps), fibres and specks.
struct Stock {
    tooth: f32,
    tooth_scale: f64,
    fibre: f32,
    fibre_length: f64,
    specks: f32,
}

fn stock(name: &str) -> Stock {
    match name {
        "smooth" => Stock { tooth: 0.35, tooth_scale: 2.0, fibre: 0.5, fibre_length: 26.0, specks: 0.05 },
        "newsprint" => Stock { tooth: 0.5, tooth_scale: 1.5, fibre: 1.0, fibre_length: 12.0, specks: 0.6 },
        "kraft" => Stock { tooth: 0.7, tooth_scale: 2.5, fibre: 1.5, fibre_length: 30.0, specks: 0.8 },
        "rough" => Stock { tooth: 1.6, tooth_scale: 6.0, fibre: 0.6, fibre_length: 22.0, specks: 0.15 },
        _ => Stock { tooth: 1.0, tooth_scale: 3.0, fibre: 0.8, fibre_length: 20.0, specks: 0.2 },
    }
}

pub fn paper(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let st = stock(p.text("stock"));
    let tone = p.color("tone");
    let texture = p.f("texture");
    let fibres = p.f("fibres") * st.fibre;
    let creases = p.f("creases");
    let s = f64::from(ctx.px(p.num("scale")).max(0.3));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    // Fibres run in a few directions; fixed per seed.
    let dirs: [(f64, f64); 3] = std::array::from_fn(|k| {
        let a = f64::from(noise::rand(k as i64, 0, seed, 121)) * std::f64::consts::PI;
        (a.cos(), a.sin())
    });
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f64 + 0.5, c2.ay(y) as f64 + 0.5);
        // Tooth: small bumps lit from the top left (a diagonal slope of the height field).
        let ts = s * st.tooth_scale;
        let h = |dx: f64, dy: f64| noise::fbm((ax + dx) / ts, (ay + dy) / ts, 2, seed);
        let slope = h(-s, -s) - h(s, s);
        let mut shade = texture * st.tooth * 0.16 * slope;
        // Fibres: long thin strands, some lighter and some darker than the sheet.
        if fibres > 0.0 {
            for (k, (dc, ds)) in dirs.iter().enumerate() {
                let along = (ax * dc + ay * ds) / (s * st.fibre_length);
                let across = (-ax * ds + ay * dc) / (s * 1.1);
                let v = noise::value2(along, across, seed.wrapping_add(k as u64 * 7919));
                let strand = smoothstep(0.93, 1.0, 1.0 - v.abs());
                shade += if k == 1 { -0.05 } else { 0.035 } * strand * fibres;
            }
        }
        // Specks of bark and dirt pressed into the sheet.
        let cell = s * 9.0;
        let (gx, gy) = ((ax / cell).floor() as i64, (ay / cell).floor() as i64);
        let mut speck = 0.0f32;
        if st.specks > 0.0 && noise::rand(gx, gy, seed, 122) < st.specks * 0.08 * (0.5 + texture) {
            let px = (gx as f64 + f64::from(noise::rand(gx, gy, seed, 123))) * cell;
            let py = (gy as f64 + f64::from(noise::rand(gx, gy, seed, 124))) * cell;
            let d = ((ax - px).hypot(ay - py) / s) as f32;
            speck = 1.0 - smoothstep(0.4, 1.0, d * (0.8 + noise::rand(gx, gy, seed, 125)));
        }
        // Creases: ridges of a large folded field, lit from one side.
        let mut fold = 0.0f32;
        if creases > 0.0 {
            let fs = s * 160.0;
            let f = |dx: f64, dy: f64| noise::fbm((ax + dx) / fs, (ay + dy) / fs, 4, seed ^ 0xc4ea5e);
            let (f0, fx, fy) = (f(0.0, 0.0), f(s * 2.0, 0.0), f(0.0, s * 2.0));
            let facet = ((f0 - fx) + (f0 - fy)) * 60.0 / (s as f32 * 2.0).max(1.0) * (s as f32);
            let ridge = 1.0 - smoothstep(0.0, 0.035, f0.abs());
            fold = creases * (0.22 * facet.clamp(-1.0, 1.0) - 0.18 * ridge);
        }
        // Ink covers the sheet: its texture shows most in the light parts of the picture.
        let show = 0.35 + 0.65 * luma(c).clamp(0.0, 1.0);
        let m = (1.0 + shade * show) * (1.0 + fold) * (1.0 - speck * 0.55);
        [c[0] * tone[0] * m, c[1] * tone[1] * m, c[2] * tone[2] * m, c[3]]
    })
}

pub fn border(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let style = p.text("style").to_owned();
    let (cw, ch) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let m = p.f("size") * cw.min(ch);
    let col = p.color("color");
    let rough = p.f("roughness");
    let shadow = p.f("shadow");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    let unit = m.max(1.0);
    // Insets of the picture area (left, top, right, bottom).
    let (l, t, r, b) = match style.as_str() {
        "instant" => (m, m, m, m * 3.2),
        "film_strip" => (m * 0.3, m * 1.7, m * 0.3, m * 1.7),
        "letterbox" => (-1.0e6, m, -1.0e6, m),
        _ => (m, m, m, m),
    };
    // How far each side strays from its straight line; the same all along a row or a column.
    let edge_noise = |along: f32, side: u64| -> f32 {
        let (a, k) = (f64::from(along), seed ^ side.wrapping_mul(0x9e37));
        match style.as_str() {
            "torn" => {
                unit * rough
                    * (0.45 * noise::fbm(a / f64::from(unit * 0.9), 0.0, 3, k) + 0.2 * noise::value2(a / f64::from(unit * 0.12), 5.0, k))
            }
            "deckle" => unit * rough * 0.35 * noise::fbm(a / f64::from(unit * 0.35), 9.0, 2, k),
            // Emulsion brushed onto the sheet by hand, stroke beside stroke: along the sides each
            // stroke stops where the brush was lifted, above and below its edge only wanders.
            "emulsion" => {
                let fine = noise::value2(a / f64::from(unit * 0.045), 11.0, k);
                let slow = noise::value2(a / f64::from(unit * 1.6), 3.0, k);
                if side <= 2 {
                    let q = a / f64::from(unit * 0.62);
                    let q = q + 0.22 * f64::from(noise::value2(q * 1.7, 5.0, k));
                    let (stroke, t) = (q.floor(), (q - q.floor()) as f32);
                    let stop = |i: f64| noise::rand(i as i64, 0, k, 3) * 2.0 - 1.0;
                    let next = smoothstep(0.86, 1.0, t);
                    // The end of a stroke is a little round, and its bristles trail off.
                    let round = 0.20 * (2.0 * t - 1.0).powi(2);
                    unit * rough * (0.62 * mix(stop(stroke), stop(stroke + 1.0), next) + round + 0.25 * slow + 0.24 * fine.max(0.0))
                } else {
                    let mid = noise::value2(a / f64::from(unit * 0.5), 7.0, k);
                    unit * rough * (0.40 * slow + 0.12 * mid + 0.05 * fine)
                }
            }
            _ => 0.0,
        }
    };
    let sides: Vec<[f32; 2]> = (0..img.height).map(|y| c2.ay(y) as f32 + 0.5).map(|ay| [edge_noise(ay, 1), edge_noise(ay, 2)]).collect();
    let ends: Vec<[f32; 2]> = (0..img.width).map(|x| c2.ax(x) as f32 + 0.5).map(|ax| [edge_noise(ax, 3), edge_noise(ax, 4)]).collect();
    let frayed = matches!(style.as_str(), "torn" | "deckle" | "emulsion");
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        // Signed distance into the picture area (positive inside).
        let d = if style == "rounded" {
            let rad = (m * 1.2).max(cw.min(ch) * 0.04);
            let (hx, hy) = ((cw - l - r) * 0.5, (ch - t - b) * 0.5);
            let (qx, qy) = ((ax - (l + hx)).abs() - (hx - rad), (ay - (t + hy)).abs() - (hy - rad));
            let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0);
            rad - outside
        } else if style == "arch" {
            // A window with a round top as wide as the picture area.
            let hx = (cw - l - r) * 0.5;
            let dx = ax - (l + hx);
            let spring = t + hx.min((ch - t - b) * 0.62);
            let side = hx - dx.abs();
            if ay < spring {
                // An ellipse on short pictures, a half circle on tall ones.
                let rise = spring - t;
                let q = (dx / hx).hypot((ay - spring) / rise);
                (1.0 - q) * hx.min(rise)
            } else {
                side.min(ch - b - ay)
            }
        } else if style == "hoop" {
            // An oval touching the margins, measured about evenly all the way round.
            let (hx, hy) = ((cw * 0.5 - m).max(1.0), (ch * 0.5 - m).max(1.0));
            let (dx, dy) = (ax - cw * 0.5, ay - ch * 0.5);
            let q = (dx / hx).hypot(dy / hy);
            let slope = (dx / (hx * hx)).hypot(dy / (hy * hy)).max(1.0e-6);
            // Dividing by the slope turns the oval's own scale into pixels.
            if q < 1.0e-4 { hx.min(hy) } else { ((1.0 - q) * q / slope).min(hx.min(hy)) }
        } else if style == "stamp" {
            // Perforations: a row of round bites along each edge, evenly spaced to meet the corners.
            let bite = m * 0.42;
            let inner = (ax - m * 0.5).min(cw - m * 0.5 - ax).min(ay - m * 0.5).min(ch - m * 0.5 - ay);
            let holes = |along: f32, total: f32, across: f32| -> f32 {
                let span = (total - m).max(1.0);
                let n = (span / (bite * 2.9)).round().max(1.0);
                let step = span / n;
                let q = (along - m * 0.5) / step;
                let near = (q - q.round()) * step;
                near.hypot(across) - bite
            };
            let cut = holes(ax, cw, ay - m * 0.5).min(holes(ax, cw, ch - m * 0.5 - ay)).min(holes(ay, ch, ax - m * 0.5)).min(holes(
                ay,
                ch,
                cw - m * 0.5 - ax,
            ));
            let sheet = smoothstep(-0.75, 0.75, inner.min(cut));
            // Outside the stamp: the album page, a little darker than the stamp's own margin.
            let w = m * 1.75;
            let window = (ax - w).min(cw - w - ax).min(ay - w).min(ch - w - ay);
            let page = [0.20f32, 0.18, 0.17];
            let tooth = 1.0 + 0.03 * noise::value2(f64::from(ax) / 2.5, f64::from(ay) / 2.5, seed ^ 0xb0);
            let drop = shadow * 0.6 * crate::fast::exp((inner.min(cut) / (m * 0.22)).min(0.0));
            let k = smoothstep(-0.75, 0.75, window);
            let mut o = c;
            for i in 0..3 {
                let margin = mix(page[i] * (1.0 - drop), col[i] * tooth, sheet);
                o[i] = mix(margin, c[i], k);
            }
            o[3] = mix(1.0, c[3], k);
            return o;
        } else {
            let ([left, right], [top, bottom]) = (sides[y], ends[x]);
            (ax - l - left).min(cw - r - ax - right).min(ay - t - top).min(ch - b - ay - bottom)
        };
        let feather = match style.as_str() {
            "deckle" => 1.0 + unit * 0.06 * rough,
            "emulsion" => 1.0 + unit * 0.05 * rough,
            _ => 0.75,
        };
        let inside = smoothstep(-feather, feather, d);
        // A mount casts a little shade onto the picture's edge.
        let inner = if frayed { 0.0 } else { shadow * 0.3 * crate::fast::exp(-d.max(0.0) / (unit * 0.12 + 0.5)) };
        if inside >= 1.0 {
            return [c[0] * (1.0 - inner), c[1] * (1.0 - inner), c[2] * (1.0 - inner), c[3]];
        }
        // The mount or backdrop, with a faint paper tooth.
        let tooth = 1.0 + 0.025 * noise::value2(f64::from(ax) / 2.5, f64::from(ay) / 2.5, seed ^ 0xb0);
        let mut bg = [col[0] * tooth, col[1] * tooth, col[2] * tooth];
        if style == "film_strip" {
            // Sprocket holes along the top and bottom bands.
            let pitch = (m * 1.45).max(2.0);
            let (hw, hh) = (m * 0.36, m * 0.42);
            let band_y = if ay < ch * 0.5 { m * 0.85 } else { ch - m * 0.85 };
            let rr = (m * 0.12).max(0.5);
            // Rounded-rectangle distance to the nearest hole.
            let qx = (ax.rem_euclid(pitch) - pitch * 0.5).abs() - (hw - rr);
            let qy = (ay - band_y).abs() - (hh - rr);
            let sd = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rr;
            let hole = 1.0 - smoothstep(-0.75, 0.75, sd);
            for v in &mut bg {
                *v = mix(*v, 0.9, hole);
            }
        }
        if style == "keyline" {
            // A fine line runs round the margin, in a dark shade of the paper.
            let line = (m * 0.045).max(0.6);
            let k = 1.0 - smoothstep(line * 0.5, line * 0.5 + 0.8, (d + m * 0.36).abs());
            for v in &mut bg {
                *v = mix(*v, *v * 0.22, k * 0.9);
            }
        }
        if style == "hoop" {
            // Plain-woven cloth outside, and the wooden ring that stretches it, lit from the top left.
            let thread = (m * 0.075).max(1.2);
            let (u, v) = (ax / thread, ay / thread);
            let over = if ((u.floor() + v.floor()) as i64).rem_euclid(2) == 0 { u } else { v };
            let bump = 1.0 - (2.0 * (over - over.floor()) - 1.0).powi(2);
            let ring = (m * 0.62).max(2.0);
            let across = (-d / ring).clamp(0.0, 1.0);
            let (dx, dy) = (ax - cw * 0.5, ay - ch * 0.5);
            let facing = -(dx + dy) / dx.hypot(dy).max(1.0) * std::f32::consts::FRAC_1_SQRT_2;
            let wood = [0.72f32, 0.50, 0.30];
            let around = f64::from(dy.atan2(dx)) * 40.0;
            let grain = 0.90 + 0.12 * noise::fbm(around * 0.4, f64::from(across) * 9.0, 3, seed ^ 0x33);
            // The ring is round in section: it faces the light on one flank and turns away on the other.
            let tilt = (across * 2.0 - 1.0) * facing;
            let shade = (0.80 + 0.42 * tilt) * (1.0 - 0.35 * (across * 2.0 - 1.0).abs().powi(4)) * grain;
            let on_ring = 1.0 - smoothstep(ring - 0.75, ring + 0.75, -d);
            let drop = shadow * 0.7 * crate::fast::exp(-((-d - ring).max(0.0)) / (m * 0.22)) * (0.65 - 0.35 * facing);
            for (v, w) in bg.iter_mut().zip(wood) {
                let cloth = *v * (0.86 + 0.14 * bump) * (1.0 - drop);
                *v = mix(cloth, w * shade, on_ring);
            }
        }
        if style == "torn" {
            // Torn paper shows its white core along the tear, then a soft drop shadow.
            let rim = smoothstep(-unit * 0.28 * (0.4 + rough), -0.5, d) * (1.0 - inside);
            let fib = 0.92 + 0.08 * noise::value2(f64::from(ax) / 1.5, f64::from(ay) / 1.5, seed ^ 0x7e);
            let drop = shadow * 0.55 * crate::fast::exp((d / (unit * 0.35)).min(0.0)) * (1.0 - rim);
            for v in &mut bg {
                *v = mix(*v * (1.0 - drop), 0.97 * fib, rim);
            }
        }
        let mut o = c;
        for i in 0..3 {
            o[i] = mix(bg[i], c[i] * (1.0 - inner), inside);
        }
        o[3] = mix(1.0, c[3], inside);
        o
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::{Value, catalog};

    fn defaults(op: &str) -> Params {
        catalog().get(op).map(|s| Params::defaults(&s.params)).unwrap_or_default()
    }

    #[test]
    fn a_border_frames_the_picture_and_leaves_its_middle_alone() {
        let img = crate::sample::scene(120, 80);
        let ctx = Ctx::full(&img);
        for style in
            ["instant", "margin", "rounded", "film_strip", "torn", "deckle", "emulsion", "arch", "stamp", "keyline", "letterbox", "hoop"]
        {
            let mut p = defaults("border");
            p.set("style", Value::Text(style.into()));
            let out = border(&img, &p, &ctx);
            let mid = 40 * 120 + 60;
            assert_eq!(out.data[mid], img.data[mid], "{style} changed the middle of the picture");
            assert_ne!(out.data[0], img.data[0], "{style} left the corner untouched");
        }
    }

    #[test]
    fn spot_inks_leave_white_paper_white() {
        let white = Image::from_pixels(32, 24, vec![[1.0, 1.0, 1.0, 1.0]; 32 * 24]);
        let mut p = defaults("spot_inks");
        p.set("grain", Value::Num(0.0));
        let out = spot_inks(&white, &p, &Ctx::full(&white));
        assert!(out.data.iter().all(|c| c[0] > 0.95 && c[1] > 0.95 && c[2] > 0.95), "ink landed on blank paper");
    }
}
