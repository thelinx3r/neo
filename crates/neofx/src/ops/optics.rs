//! Optics, film and generator kernels.

use super::{gen_xy, map, map_xy, shoulder};
use crate::blur;
use crate::color::{hue_color, luma, mix, oklab_to_rgb, rgb_to_oklab, smoothstep, to_linear, to_srgb};
use crate::image::{Ctx, Image};
use crate::noise;
use neodag::Params;

pub fn blur(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    blur::gaussian(img, ctx.px(p.num("radius")))
}

pub fn sharpen(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = p.f("amount");
    let thr = p.f("threshold");
    let soft = blur::gaussian(img, ctx.px(p.num("radius")).max(0.3));
    let w = img.width;
    map_xy(img, |x, y, c| {
        let b = soft.data[y * w + x];
        let d = [c[0] - b[0], c[1] - b[1], c[2] - b[2]];
        let ld = (0.2126 * d[0] + 0.7152 * d[1] + 0.0722 * d[2]).abs();
        let gate = if thr > 0.0 { smoothstep(thr * 0.5, thr, ld) } else { 1.0 };
        let k = amount * gate;
        [(c[0] + d[0] * k).max(0.0), (c[1] + d[1] * k).max(0.0), (c[2] + d[2] * k).max(0.0), c[3]]
    })
}

/// Normalised distance from the frame's centre (0 centre, about 1 at the corners), with
/// `roundness` 1 = a true circle, 0 = an ellipse fitting the frame, -1 = a rounded rectangle.
fn frame_distance(ctx: &Ctx, x: usize, y: usize, roundness: f32) -> f32 {
    let (u, v) = ctx.uv(x, y);
    let (mut dx, mut dy) = (((u - 0.5) * 2.0) as f32, ((v - 0.5) * 2.0) as f32);
    let (w, h) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let long = w.max(h).max(1.0);
    if roundness > 0.0 {
        dx *= mix(1.0, w / long, roundness);
        dy *= mix(1.0, h / long, roundness);
    }
    if roundness >= 0.0 {
        // The common, elliptical case: a plain distance.
        return (dx * dx + dy * dy).sqrt() * std::f32::consts::FRAC_1_SQRT_2;
    }
    let e = 2.0 + (-roundness) * 4.0;
    let d = (dx.abs().powf(e) + dy.abs().powf(e)).powf(1.0 / e);
    d / 2f32.powf(1.0 / e)
}

pub fn vignette(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = p.f("amount");
    let mid = p.f("midpoint");
    let feather = p.f("feather").max(0.02);
    let round = p.f("roundness");
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let d = frame_distance(&c2, x, y, round);
        let w = smoothstep(mid * 0.9, mid * 0.9 + feather * 0.9 + 0.05, d);
        if amount < 0.0 {
            let g = (1.0 + amount * w).max(0.0);
            [to_srgb(to_linear(c[0]) * g), to_srgb(to_linear(c[1]) * g), to_srgb(to_linear(c[2]) * g), c[3]]
        } else {
            let t = amount * w;
            [c[0] + (1.0 - c[0]) * t, c[1] + (1.0 - c[1]) * t, c[2] + (1.0 - c[2]) * t, c[3]]
        }
    })
}

pub fn chromatic_aberration(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = ctx.px(p.num("amount"));
    let fall = p.f("falloff");
    let (cx, cy) = (ctx.canvas[0] as f32 * 0.5, ctx.canvas[1] as f32 * 0.5);
    let rmax = (cx * cx + cy * cy).sqrt().max(1.0);
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (ox + x as f32 + 0.5, oy + y as f32 + 0.5);
        let (dx, dy) = (ax - cx, ay - cy);
        let r = (dx * dx + dy * dy).sqrt();
        if r < 1e-3 {
            return c;
        }
        let s = amount * crate::fast::pow(r / rmax, fall);
        let (ux, uy) = (dx / r * s, dy / r * s);
        let red = img.sample(x as f32 + 0.5 - ux, y as f32 + 0.5 - uy);
        let blue = img.sample(x as f32 + 0.5 + ux, y as f32 + 0.5 + uy);
        [red[0], c[1], blue[2], c[3]]
    })
}

pub fn lens_distortion(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let k = p.f("amount") * 0.5;
    let zoom = p.f("zoom").max(0.05);
    let (cx, cy) = (ctx.canvas[0] as f32 * 0.5, ctx.canvas[1] as f32 * 0.5);
    let norm = (cx * cx + cy * cy).sqrt().max(1.0);
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    gen_xy(img, move |x, y| {
        let (ax, ay) = (ox + x as f32 + 0.5, oy + y as f32 + 0.5);
        let (nx, ny) = ((ax - cx) / norm, (ay - cy) / norm);
        let r2 = nx * nx + ny * ny;
        let f = (1.0 + k * r2) / zoom;
        img.sample(cx + nx * f * norm - ox, cy + ny * f * norm - oy)
    })
}

/// Adds a blurred, thresholded copy of the highlights back in linear light.
fn glow(img: &Image, ctx: &Ctx, threshold: f32, radius: f64, tint: [f32; 3], intensity: f32, keep_core: f32) -> Image {
    let bright = map(img, |c| {
        let w = smoothstep(threshold, (threshold + 0.25).min(1.2), luma(c));
        [to_linear(c[0]) * w, to_linear(c[1]) * w, to_linear(c[2]) * w, c[3]]
    });
    let spread = blur::gaussian(&bright, ctx.px(radius).max(0.5));
    let core = &bright;
    let w = img.width;
    map_xy(img, |x, y, c| {
        let g = spread.data[y * w + x];
        let k = core.data[y * w + x];
        let mut o = c;
        for i in 0..3 {
            let add = (g[i] - k[i] * keep_core).max(0.0) * tint[i] * intensity;
            o[i] = shoulder(to_srgb(to_linear(c[i]) + add)).max(0.0);
        }
        o
    })
}

pub fn bloom(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let warm = p.f("warmth");
    let tint = [1.0 + 0.25 * warm, 1.0, 1.0 - 0.25 * warm];
    glow(img, ctx, p.f("threshold"), p.num("radius"), tint, p.f("intensity"), 0.0)
}

pub fn halation(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let h = hue_color(p.f("hue"));
    let tint = [h[0] * 1.2, h[1] * 0.9, h[2] * 0.6];
    glow(img, ctx, p.f("threshold"), p.num("radius"), tint, p.f("intensity"), 0.7)
}

pub fn diffusion(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = p.f("amount");
    let bias = p.f("highlights");
    let soft = blur::gaussian(img, ctx.px(p.num("radius")));
    let w = img.width;
    map_xy(img, |x, y, c| {
        let b = soft.data[y * w + x];
        let hw = mix(1.0, smoothstep(0.25, 0.95, luma(b)), bias);
        let mut o = c;
        for i in 0..3 {
            // Lighten where the mist is brighter, and soften everything a little.
            let lift = (b[i] - c[i]).max(0.0) * hw * 0.85;
            o[i] = c[i] + amount * (lift + 0.2 * (b[i] - c[i]));
        }
        o
    })
}

pub fn tilt_shift(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let r = ctx.px(p.num("radius"));
    if r < 0.3 {
        return img.clone();
    }
    // Four pre-blurred levels, blended per pixel by distance from the focus band.
    let levels = [img.clone(), blur::gaussian(img, r * 0.25), blur::gaussian(img, r * 0.55), blur::gaussian(img, r)];
    let (center, half, fall) = (p.f("center") as f64, p.f("width") as f64 * 0.5, p.f("falloff").max(0.01) as f64);
    let (s, c) = (p.f("angle") as f64).to_radians().sin_cos();
    let aspect = ctx.canvas[0] / ctx.canvas[1].max(1.0);
    let c2 = *ctx;
    let w = img.width;
    map_xy(img, move |x, y, px| {
        let (u, v) = c2.uv(x, y);
        let d = ((v - center) * c - (u - 0.5) * aspect * s).abs();
        let t = (smoothstep(half as f32, (half + fall) as f32, d as f32) * 3.0).clamp(0.0, 3.0);
        let i = (t.floor() as usize).min(2);
        let f = t - i as f32;
        let a = levels[i].data[y * w + x];
        let b = levels[i + 1].data[y * w + x];
        [mix(a[0], b[0], f), mix(a[1], b[1], f), mix(a[2], b[2], f), px[3]]
    })
}

pub fn motion_blur(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (s, c) = p.f("angle").to_radians().sin_cos();
    blur::line(img, c, s, ctx.px(p.num("distance")))
}

pub fn radial_blur(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = p.f("amount");
    if amount <= 0.0 {
        return img.clone();
    }
    let spin = p.text("mode") == "spin";
    let (cx, cy) = (p.f("center_x") * ctx.canvas[0] as f32, p.f("center_y") * ctx.canvas[1] as f32);
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let taps = 40;
    gen_xy(img, move |x, y| {
        let (ax, ay) = (ox + x as f32 + 0.5, oy + y as f32 + 0.5);
        let (dx, dy) = (ax - cx, ay - cy);
        let mut acc = [0.0f32; 4];
        for t in 0..taps {
            let f = t as f32 / (taps - 1) as f32 - 0.5;
            let (sx, sy) = if spin {
                let a = f * amount * 0.6;
                let (s, c) = a.sin_cos();
                (cx + dx * c - dy * s, cy + dx * s + dy * c)
            } else {
                let k = 1.0 + f * amount * 0.5;
                (cx + dx * k, cy + dy * k)
            };
            let q = img.sample(sx - ox, sy - oy);
            for i in 0..4 {
                acc[i] += q[i];
            }
        }
        acc.map(|v| v / taps as f32)
    })
}

pub fn light_leak(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let hue = p.f("hue");
    let (lx, ly) = (p.num("x"), p.num("y"));
    let size = p.num("size").max(0.02);
    let k = p.f("intensity");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let warm = hue_color(hue);
    let hot = hue_color(hue + 28.0);
    let aspect = ctx.canvas[0] / ctx.canvas[1].max(1.0);
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (u, v) = c2.uv(x, y);
        let (dx, dy) = ((u - lx) * aspect, v - ly);
        let d = (dx * dx + dy * dy).sqrt() / size;
        let wobble = noise::fbm(u * 3.0 * aspect, v * 3.0, 3, seed) as f64;
        let s = (f64::from(crate::fast::exp((-(d * d) * 2.2) as f32)) * (0.75 + 0.35 * wobble)).max(0.0) as f32 * k;
        let core = (s * 1.6 - 0.6).clamp(0.0, 1.0);
        let mut o = c;
        for i in 0..3 {
            let leak = (warm[i] * (1.0 - core) + hot[i].max(0.9) * core) * s;
            // Screen in linear light: light adds, never darkens.
            let base = to_linear(c[i]);
            o[i] = shoulder(to_srgb(base + leak * (1.0 - base.min(1.0)) * 1.2));
        }
        o
    })
}

pub fn star_glints(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let threshold = p.f("threshold");
    let length = ctx.px(p.num("length")).max(1.0);
    let points = p.int("points").clamp(2, 8) as usize;
    let a0 = p.f("angle").to_radians();
    let intensity = p.f("intensity");
    let tint = p.color("tint");
    // The light that throws rays: highlights above the threshold, in linear light, keeping small
    // points of light over broad bright areas (a lamp throws a star; a white wall does not).
    let bright = map(img, |c| {
        let w = smoothstep(threshold, (threshold + 0.2).min(1.2), luma(c));
        [to_linear(c[0]) * w, to_linear(c[1]) * w, to_linear(c[2]) * w, 1.0]
    });
    let broad = blur::gaussian(&bright, ctx.px(6.0));
    let hot = map_xy(&bright, |x, y, c| {
        let b = broad.data[y * bright.width + x];
        let point = (1.0 - luma(b).clamp(0.0, 1.0)).powi(2);
        [c[0] * point, c[1] * point, c[2] * point, 1.0]
    });
    let dirs: Vec<(f32, f32)> =
        (0..points).map(|k| (a0 + k as f32 * std::f32::consts::TAU / points as f32).sin_cos()).map(|(s, c)| (c, s)).collect();
    let taps = (length.ceil() as usize).clamp(4, 32);
    let step = length / taps as f32;
    // A ray's brightness follows the size of the light behind it, measured in document pixels, so
    // a reduced preview glints like the full render.
    let gain = intensity * step / ctx.px(4.0).max(1e-3);
    map_xy(img, move |x, y, c| {
        let mut acc = [0.0f32; 3];
        for (dx, dy) in &dirs {
            for i in 1..=taps {
                let t = i as f32 * step;
                let fall = 1.0 - t / length;
                let q = hot.sample(x as f32 + 0.5 - dx * t, y as f32 + 0.5 - dy * t);
                let w = fall * fall;
                acc[0] += q[0] * w;
                acc[1] += q[1] * w;
                acc[2] += q[2] * w;
            }
        }
        let mut o = c;
        for i in 0..3 {
            // Rays saturate softly instead of piling up into a flat glare.
            let ray = acc[i] * gain;
            o[i] = shoulder(to_srgb(to_linear(c[i]) + ray / (1.0 + ray * 0.5) * tint[i])).max(0.0);
        }
        o
    })
}

// ---------------------------------------------------------------- Film

pub fn grain(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = p.f("amount");
    let size = ctx.px(p.num("size")).max(0.35);
    let rough = p.f("roughness");
    let chroma = p.f("chroma");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let (fx, fy) = (ax as f64 / size as f64, ay as f64 / size as f64);
        let sample = |stream: u64| {
            let smooth = noise::value2(fx, fy, seed ^ stream.wrapping_mul(0x51)) * 1.4;
            let fine = noise::gauss(ax, ay, seed, stream) * 0.55;
            mix(smooth, fine, rough * (1.0 / size).min(1.0) * 0.6 + rough * 0.4)
        };
        let mono = sample(1);
        let l = luma(c).clamp(0.0, 1.0);
        // Strongest in the midtones, quieter in deep shadow and bright highlight.
        let response = 0.25 + 0.75 * crate::fast::pow(4.0 * l * (1.0 - l), 0.6);
        let k = amount * 0.22 * response;
        let mut o = c;
        for (i, v) in o.iter_mut().take(3).enumerate() {
            let n = if chroma > 0.0 { mix(mono, sample(10 + i as u64), chroma) } else { mono };
            *v = (*v + n * k).max(0.0);
        }
        o
    })
}

pub fn noise(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = p.f("amount");
    let mono = p.flag("mono");
    let kind = p.text("kind").to_owned();
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        if kind == "salt_pepper" {
            let r = noise::rand(ax, ay, seed, 1);
            if r < amount * 0.12 {
                let v = if noise::rand(ax, ay, seed, 2) < 0.5 { 0.0 } else { 1.0 };
                return [v, v, v, c[3]];
            }
            return c;
        }
        let draw = |s: u64| match kind.as_str() {
            "uniform" => (noise::rand(ax, ay, seed, s) - 0.5) * 2.0 * 0.5,
            _ => noise::gauss(ax, ay, seed, s) * 0.25,
        };
        let m = draw(1);
        let mut o = c;
        for (i, v) in o.iter_mut().take(3).enumerate() {
            let n = if mono { m } else { draw(5 + i as u64) };
            *v = (*v + n * amount).max(0.0);
        }
        o
    })
}

pub fn dust(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let density = p.f("density");
    let scratches = p.f("scratches");
    let size = ctx.px(p.num("size")).max(0.4);
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let cell = (size * 16.0).max(6.0);
    let lane = (size * 4.0).max(2.0);
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let (gx, gy) = ((ax / cell).floor() as i64, (ay / cell).floor() as i64);
        let mut white = 0.0f32;
        let mut dark = 0.0f32;
        for oy in -1..=1 {
            for ox in -1..=1 {
                let (cx, cy) = (gx + ox, gy + oy);
                if noise::rand(cx, cy, seed, 21) > density * 0.7 {
                    continue;
                }
                let px = (cx as f32 + noise::rand(cx, cy, seed, 22)) * cell;
                let py = (cy as f32 + noise::rand(cx, cy, seed, 23)) * cell;
                let r = size * (0.6 + 1.6 * noise::rand(cx, cy, seed, 24));
                // Slightly elongated, irregular specks.
                let ang = noise::rand(cx, cy, seed, 25) * std::f32::consts::TAU;
                let (s, co) = ang.sin_cos();
                let (dx, dy) = (ax - px, ay - py);
                let (u, v) = (dx * co + dy * s, (-dx * s + dy * co) * 1.8);
                let d = (u * u + v * v).sqrt();
                let a = 1.0 - smoothstep(r * 0.6, r, d);
                if noise::rand(cx, cy, seed, 26) < 0.72 {
                    white = white.max(a);
                } else {
                    dark = dark.max(a);
                }
            }
        }
        // Vertical scratches: lanes on an absolute grid, each with a wavering line.
        let li = (ax / lane).floor() as i64;
        let mut scratch = 0.0f32;
        if noise::rand(li, 0, seed, 31) < scratches * 0.1 {
            let base = (li as f32 + noise::rand(li, 0, seed, 32)) * lane;
            let wave = (ay * 0.013 + noise::rand(li, 0, seed, 33) * 6.0).sin() * size * 0.8;
            let d = (ax - base - wave).abs();
            let broken = noise::value2((ay / (cell * 3.0)) as f64, li as f64 * 7.0, seed).max(0.0);
            scratch = (1.0 - smoothstep(size * 0.25, size * 0.6 + 0.4, d)) * (0.35 + broken);
        }
        let lift = white.max(scratch * 0.8);
        let mut o = c;
        for v in o.iter_mut().take(3) {
            *v = (*v + (1.0 - *v) * lift * 0.85) * (1.0 - dark * 0.8);
        }
        o
    })
}

// ---------------------------------------------------------------- Generate

pub fn color_fill(img: &Image, p: &Params, _: &Ctx) -> Image {
    let col = p.color("color");
    map(img, |c| [col[0], col[1], col[2], c[3]])
}

pub fn gradient_fill(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let a = rgb_to_oklab({
        let c = p.color("start");
        [c[0], c[1], c[2], 1.0]
    });
    let b = rgb_to_oklab({
        let c = p.color("end");
        [c[0], c[1], c[2], 1.0]
    });
    let (s, c) = (p.num("angle")).to_radians().sin_cos();
    // Projection of the frame's corners gives the gradient's extent, so it always spans the frame.
    let ext = 0.5 * (c.abs() + s.abs());
    let c2 = *ctx;
    map_xy(img, move |x, y, px| {
        let (u, v) = c2.uv(x, y);
        let t = (((u - 0.5) * c + (v - 0.5) * s) / (2.0 * ext.max(1e-6)) + 0.5).clamp(0.0, 1.0) as f32;
        oklab_to_rgb([mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)], px[3])
    })
}

pub fn clouds(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let scale = ctx.px(p.num("scale")).max(1.0) as f64;
    let oct = p.int("octaves").clamp(1, 8) as u32;
    let k = p.f("contrast");
    let (d, l) = (p.color("dark"), p.color("light"));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let n = noise::fbm(c2.ax(x) as f64 / scale, c2.ay(y) as f64 / scale, oct, seed);
        let t = (0.5 + n * 0.5 * (k * 1.6)).clamp(0.0, 1.0);
        [mix(d[0], l[0], t), mix(d[1], l[1], t), mix(d[2], l[2], t), c[3]]
    })
}

pub fn stripes(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let period = ctx.px(p.num("period")).max(1.0);
    let (s, c) = p.f("angle").to_radians().sin_cos();
    let duty = p.f("duty");
    let soft = p.f("softness").max(1.0 / period);
    let col = p.color("color");
    let c2 = *ctx;
    map_xy(img, move |x, y, px| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let t = ((ax * -s + ay * c) / period).rem_euclid(1.0);
        let d = (t - 0.5).abs() * 2.0;
        let w = 1.0 - smoothstep(duty - soft * 0.5, duty + soft * 0.5, d);
        [mix(px[0], col[0], w), mix(px[1], col[1], w), mix(px[2], col[2], w), px[3]]
    })
}
