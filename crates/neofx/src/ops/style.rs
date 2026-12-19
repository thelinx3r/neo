//! Graphic (stylize) kernels.

use super::tone::bayer;
use super::{gen_xy, luma_plane, map, map_xy};
use crate::color::{hsl_to_rgb, hue_color, luma, mix, oklab_to_rgb, rgb_to_oklab, smoothstep};
use crate::image::{Ctx, Image};
use crate::{noise, par};
use neodag::Params;

pub fn invert(img: &Image, p: &Params, _: &Ctx) -> Image {
    match p.text("channel") {
        "luma" => map(img, |c| {
            let mut lab = rgb_to_oklab(c);
            lab[0] = 1.0 - lab[0];
            oklab_to_rgb(lab, c[3])
        }),
        "red" => map(img, |c| [1.0 - c[0], c[1], c[2], c[3]]),
        "green" => map(img, |c| [c[0], 1.0 - c[1], c[2], c[3]]),
        "blue" => map(img, |c| [c[0], c[1], 1.0 - c[2], c[3]]),
        _ => map(img, |c| [1.0 - c[0], 1.0 - c[1], 1.0 - c[2], c[3]]),
    }
}

pub fn solarize(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (t, s) = (p.f("threshold"), p.f("softness").max(1e-3));
    let f = move |x: f32| {
        let w = smoothstep(t - s, t + s, x);
        x + (1.0 - 2.0 * x) * w
    };
    map(img, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]])
}

pub fn threshold(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (t, s) = (p.f("level"), p.f("softness").max(1e-3));
    map(img, |c| {
        let v = smoothstep(t - s, t + s, luma(c));
        [v, v, v, c[3]]
    })
}

pub fn posterize(img: &Image, p: &Params, _: &Ctx) -> Image {
    let n = (p.int("levels").clamp(2, 256) - 1) as f32;
    let q = move |x: f32| (x.clamp(0.0, 1.0) * n).round() / n;
    if p.flag("luma_only") {
        map(img, |c| {
            let mut lab = rgb_to_oklab(c);
            lab[0] = q(lab[0]);
            oklab_to_rgb(lab, c[3])
        })
    } else {
        map(img, |c| [q(c[0]), q(c[1]), q(c[2]), c[3]])
    }
}

pub fn dither(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let n = (p.int("levels").clamp(2, 256) - 1) as f32;
    let spread = p.f("spread");
    let pattern = p.text("pattern").to_owned();
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let t = match pattern.as_str() {
            "bayer2" => bayer(1, ax, ay),
            "bayer8" => bayer(3, ax, ay),
            "noise" => noise::rand(ax, ay, 0x5eed, 3),
            _ => bayer(2, ax, ay),
        };
        let d = (t - 0.5) * spread;
        let q = |v: f32| ((v.clamp(0.0, 1.0) * n + d).round() / n).clamp(0.0, 1.0);
        [q(c[0]), q(c[1]), q(c[2]), c[3]]
    })
}

/// Coverage (0..1) of one screened ink at absolute position `(ax, ay)` for a cell of `s` pixels
/// at `angle` radians, sampling the ink amount from `amount_at(cell centre)`.
fn screen(ax: f32, ay: f32, s: f32, angle: f32, shape: &str, amount_at: &dyn Fn(f32, f32) -> f32) -> f32 {
    let (sn, cs) = angle.sin_cos();
    // Rotate into screen space.
    let u = ax * cs + ay * sn;
    let v = -ax * sn + ay * cs;
    let (cu, cv) = ((u / s).floor() + 0.5, (v / s).floor() + 0.5);
    let (lu, lv) = (u / s - cu, v / s - cv);
    // Cell centre back in image space.
    let (px, py) = (cu * s * cs - cv * s * sn, cu * s * sn + cv * s * cs);
    let ink = amount_at(px, py).clamp(0.0, 1.0);
    let aa = 1.0 / s;
    match shape {
        "line" => {
            let half = ink * 0.5;
            1.0 - smoothstep(half - aa, half + aa, lv.abs())
        }
        "square" => {
            let half = ink.sqrt() * 0.5;
            1.0 - smoothstep(half - aa, half + aa, lu.abs().max(lv.abs()))
        }
        _ => {
            // A dot whose area is the ink fraction (radius grows past the cell for dark tones,
            // where neighbouring dots merge, as on press).
            let r = (ink / std::f32::consts::PI).sqrt();
            1.0 - smoothstep(r - aa, r + aa, (lu * lu + lv * lv).sqrt())
        }
    }
}

pub fn halftone(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let s = ctx.px(p.num("cell")).max(2.0);
    let angle = p.f("angle").to_radians();
    let shape = p.text("shape").to_owned();
    let cmyk = p.text("color") == "cmyk";
    let c2 = *ctx;
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let sample = move |ax: f32, ay: f32| img.sample(ax - ox, ay - oy);
    gen_xy(img, move |x, y| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let a = img.data[y * img.width + x][3];
        if !cmyk {
            let k = screen(ax, ay, s, angle, &shape, &|px, py| 1.0 - luma(sample(px, py)));
            let v = 1.0 - k;
            return [v, v, v, a];
        }
        let inks = |px: f32, py: f32| {
            let c = sample(px, py);
            let k = 1.0 - c[0].max(c[1]).max(c[2]);
            let d = (1.0 - k).max(1e-4);
            [(1.0 - c[0] - k) / d, (1.0 - c[1] - k) / d, (1.0 - c[2] - k) / d, k]
        };
        let deg = |d: f32| angle + d.to_radians();
        let cyan = screen(ax, ay, s, deg(-30.0), &shape, &|px, py| inks(px, py)[0]);
        let magenta = screen(ax, ay, s, deg(30.0), &shape, &|px, py| inks(px, py)[1]);
        let yellow = screen(ax, ay, s, deg(-45.0), &shape, &|px, py| inks(px, py)[2]);
        let black = screen(ax, ay, s, deg(0.0), &shape, &|px, py| inks(px, py)[3] * 0.9);
        // Subtractive inks on white paper.
        let paper = [0.97, 0.96, 0.93];
        let r = paper[0] * (1.0 - 0.92 * cyan) * (1.0 - 0.08 * magenta) * (1.0 - black);
        let g = paper[1] * (1.0 - 0.25 * cyan) * (1.0 - 0.9 * magenta) * (1.0 - 0.06 * yellow) * (1.0 - black);
        let b = paper[2] * (1.0 - 0.05 * cyan) * (1.0 - 0.3 * magenta) * (1.0 - 0.92 * yellow) * (1.0 - black);
        [r, g, b, a]
    })
}

pub fn pixelate(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let s = ctx.px(p.num("cell")).round().max(1.0) as i64;
    if s <= 1 {
        return img.clone();
    }
    let dots = p.text("shape") == "dots";
    let gap = p.f("gap").clamp(0.0, 0.9);
    let (w, h) = (img.width as i64, img.height as i64);
    // Cells sit on an absolute grid; the averages of the cells touching the buffer are computed
    // once.
    let gx0 = ctx.origin[0].div_euclid(s);
    let gy0 = ctx.origin[1].div_euclid(s);
    let gx1 = (ctx.origin[0] + w - 1).div_euclid(s);
    let gy1 = (ctx.origin[1] + h - 1).div_euclid(s);
    let cols = (gx1 - gx0 + 1) as usize;
    let rows = (gy1 - gy0 + 1) as usize;
    let mut means = vec![[0.0f32; 4]; cols * rows];
    par::rows(&mut means, cols, |cy, row| {
        for (cx, m) in row.iter_mut().enumerate() {
            let x0 = ((gx0 + cx as i64) * s - ctx.origin[0]).clamp(0, w);
            let x1 = ((gx0 + cx as i64 + 1) * s - ctx.origin[0]).clamp(0, w);
            let y0 = ((gy0 + cy as i64) * s - ctx.origin[1]).clamp(0, h);
            let y1 = ((gy0 + cy as i64 + 1) * s - ctx.origin[1]).clamp(0, h);
            let mut acc = [0.0f32; 4];
            let mut n = 0.0f32;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let q = img.data[(yy * w + xx) as usize];
                    acc[0] += q[0] * q[3];
                    acc[1] += q[1] * q[3];
                    acc[2] += q[2] * q[3];
                    acc[3] += q[3];
                    n += 1.0;
                }
            }
            *m = if acc[3] > 1e-6 { [acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3], acc[3] / n.max(1.0)] } else { [0.0; 4] };
        }
    });
    let c2 = *ctx;
    let sf = s as f32;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let (cx, cy) = (ax.div_euclid(s) - gx0, ay.div_euclid(s) - gy0);
        let m = means[(cy as usize) * cols + cx as usize];
        if !dots && gap <= 0.0 {
            return m;
        }
        let lx = (ax.rem_euclid(s) as f32 + 0.5) / sf - 0.5;
        let ly = (ay.rem_euclid(s) as f32 + 0.5) / sf - 0.5;
        let aa = 1.0 / sf;
        let inside = if dots {
            let r = (lx * lx + ly * ly).sqrt();
            let edge = 0.46 * (1.0 - gap);
            1.0 - smoothstep(edge - aa, edge + aa, r)
        } else {
            // A square tile with dark grout around it.
            let d = lx.abs().max(ly.abs());
            let edge = 0.5 * (1.0 - gap);
            1.0 - smoothstep(edge - aa, edge + aa, d)
        };
        [m[0] * inside, m[1] * inside, m[2] * inside, c[3]]
    })
}

/// Sobel gradient of the luma plane: `(gx, gy)` at every pixel.
fn sobel(img: &Image) -> Vec<(f32, f32)> {
    sobel_plane(&luma_plane(img), img.width, img.height)
}

/// Sobel gradient of a plane of `w × h` values.
fn sobel_plane(l: &[f32], width: usize, height: usize) -> Vec<(f32, f32)> {
    let (w, h) = (width as isize, height as isize);
    let at = |x: isize, y: isize| l[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    par::build(width, height, (0.0f32, 0.0f32), |y, row| {
        let y = y as isize;
        for (x, o) in row.iter_mut().enumerate() {
            let x = x as isize;
            let gx = -at(x - 1, y - 1) - 2.0 * at(x - 1, y) - at(x - 1, y + 1) + at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1);
            let gy = -at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1) + at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1);
            *o = (gx, gy);
        }
    })
}

pub fn edge_detect(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let w = img.width;
    // Smoothing first keeps only the contours of the given size, the same at any resolution; the
    // gradient of a softened edge is lower, so the strength is scaled back up to match.
    let sigma = ctx.px(p.num("smooth"));
    let (g, gain) = if sigma > 0.3 {
        let mut l = luma_plane(img);
        crate::blur::blur_plane(&mut l, w, img.height, sigma);
        (sobel_plane(&l, w, img.height), (1.25 * sigma).max(1.0))
    } else {
        (sobel(img), 1.0)
    };
    let k = p.f("strength") * gain;
    match p.text("mode") {
        "ink" => map_xy(img, |x, y, c| {
            let (gx, gy) = g[y * w + x];
            let v = 1.0 - ((gx * gx + gy * gy).sqrt() * k).clamp(0.0, 1.0);
            [v, v, v, c[3]]
        }),
        "neon" => map_xy(img, |x, y, c| {
            let (gx, gy) = g[y * w + x];
            let m = ((gx * gx + gy * gy).sqrt() * k).clamp(0.0, 1.0);
            let hue = gy.atan2(gx).to_degrees().rem_euclid(360.0);
            let col = hsl_to_rgb([hue, 1.0, 0.55], c[3]);
            [col[0] * m, col[1] * m, col[2] * m, c[3]]
        }),
        _ => map_xy(img, |x, y, c| {
            let (gx, gy) = g[y * w + x];
            let m = ((gx * gx + gy * gy).sqrt() * k).clamp(0.0, 1.0);
            [c[0] * m * 1.4, c[1] * m * 1.4, c[2] * m * 1.4, c[3]]
        }),
    }
}

pub fn emboss(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (s, c) = p.f("angle").to_radians().sin_cos();
    let k = p.f("strength");
    let g = sobel(img);
    let w = img.width;
    map_xy(img, |x, y, px| {
        let (gx, gy) = g[y * w + x];
        let v = (0.5 + k * 0.5 * (gx * c - gy * s)).clamp(0.0, 1.0);
        [v, v, v, px[3]]
    })
}

pub fn kuwahara(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let r = ctx.px(p.num("radius")).round().max(1.0) as isize;
    let (w, h) = (img.width, img.height);
    // Summed-area tables for colour, luma and luma²: each quadrant's mean and variance in O(1).
    // The sums are exact (fixed point, 2⁻²⁰ steps) so a quadrant's statistics never depend on
    // where the buffer starts: a band picks the same quadrant as the whole picture, even between
    // quadrants that tie.
    const ONE: f64 = (1u64 << 20) as f64;
    let fixed = |v: f32| (f64::from(v.clamp(-64.0, 64.0)) * ONE).round() as i64;
    let stride = w + 1;
    let mut sat = vec![[0i64; 5]; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = [0i64; 5];
        for x in 0..w {
            let q = img.data[y * w + x];
            let l = luma(q).clamp(-64.0, 64.0);
            let cell = [fixed(q[0]), fixed(q[1]), fixed(q[2]), fixed(l), fixed(l * l)];
            let above = sat[y * stride + x + 1];
            for i in 0..5 {
                row[i] += cell[i];
            }
            let out = &mut sat[(y + 1) * stride + x + 1];
            for i in 0..5 {
                out[i] = above[i] + row[i];
            }
        }
    }
    let sum = |x0: isize, y0: isize, x1: isize, y1: isize| {
        // Inclusive-exclusive box, clamped to the buffer.
        let x0 = x0.clamp(0, w as isize) as usize;
        let x1 = x1.clamp(0, w as isize) as usize;
        let y0 = y0.clamp(0, h as isize) as usize;
        let y1 = y1.clamp(0, h as isize) as usize;
        let n = ((x1 - x0) * (y1 - y0)) as f64;
        let mut out = [0.0f64; 5];
        if n == 0.0 {
            return (out, 0.0);
        }
        for i in 0..5 {
            let s = sat[y1 * stride + x1][i] - sat[y0 * stride + x1][i] - sat[y1 * stride + x0][i] + sat[y0 * stride + x0][i];
            out[i] = s as f64 / ONE;
        }
        (out, n)
    };
    map_xy(img, |x, y, c| {
        let (x, y) = (x as isize, y as isize);
        let quads =
            [(x - r, y - r, x + 1, y + 1), (x, y - r, x + r + 1, y + 1), (x - r, y, x + 1, y + r + 1), (x, y, x + r + 1, y + r + 1)];
        let mut best = (f64::MAX, [0.0f32; 3]);
        for (x0, y0, x1, y1) in quads {
            let (s, n) = sum(x0, y0, x1, y1);
            if n == 0.0 {
                continue;
            }
            let ml = s[3] / n;
            let var = s[4] / n - ml * ml;
            if var < best.0 {
                best = (var, [(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32]);
            }
        }
        [best.1[0], best.1[1], best.1[2], c[3]]
    })
}

pub fn crt_mask(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let pitch = ctx.px(p.num("pitch")).max(1.5);
    let strength = p.f("strength");
    let mask = p.text("mask").to_owned();
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        // Where across a triad this pixel lies (0..1), and how much of a dark row gap it covers.
        let (phase, row_off) = match mask.as_str() {
            "slot" => {
                // Triads shifted by half a pitch every other row, with thin dark gaps.
                let row = (ay / pitch).floor() as i64;
                let shift = if row % 2 == 0 { 0.0 } else { pitch * 0.5 };
                let v = (ay / pitch).fract();
                let gap = 1.0 - smoothstep(0.1, 0.22, v.min(1.0 - v + 0.12));
                (((ax + shift) / pitch).fract(), gap)
            }
            "shadow" => {
                let row = (ay / (pitch / 3.0)).floor();
                ((ax / pitch + row / 3.0).fract(), 0.0)
            }
            _ => ((ax / pitch).fract(), 0.0),
        };
        // Each phosphor is a soft stripe a third of the triad wide; the three stripes add up to
        // the same light everywhere, so on average the mask keeps every colour as it was.
        let gain = |i: usize| {
            let d = (phase - i as f32 / 3.0 + 0.5).rem_euclid(1.0) - 0.5;
            1.0 - strength + strength * 3.0 * (1.0 - 3.0 * d.abs()).max(0.0)
        };
        // A bright stripe cannot pass white: bright colours are scaled down as a whole (rather
        // than clipped channel by channel, which would turn their hue) and so glow a little less.
        let top = c[0].max(c[1]).max(c[2]) * (1.0 + 2.0 * strength);
        let fit = if top > 1.0 { top.powf(-0.8) } else { 1.0 };
        let dim = 1.0 - row_off * strength * 0.6;
        let mut o = c;
        for (i, v) in o.iter_mut().take(3).enumerate() {
            *v = (*v * gain(i) * fit * dim).min(1.0);
        }
        o
    })
}

/// A smoothed luma plane and its slope (central differences), for relief lighting.
fn relief_plane(img: &Image, smooth: f32) -> (Vec<f32>, Vec<(f32, f32)>) {
    let (w, h) = (img.width, img.height);
    let mut l = luma_plane(img);
    crate::blur::blur_plane(&mut l, w, h, smooth);
    let at = |x: isize, y: isize| l[(y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize];
    let mut g = Vec::with_capacity(w * h);
    for y in 0..h as isize {
        for x in 0..w as isize {
            g.push(((at(x + 1, y) - at(x - 1, y)) * 0.5, (at(x, y + 1) - at(x, y - 1)) * 0.5));
        }
    }
    (l, g)
}

pub fn chrome(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let bands = p.f("bands");
    let relief = p.f("relief");
    let phase = p.f("phase") / 360.0;
    let tint = p.color("tint");
    let (l, g) = relief_plane(img, ctx.px(p.num("smooth")));
    // Slopes are per buffer pixel: a reduced preview has steeper ones, so scale them back.
    let k = relief * 9.0 * ctx.scale;
    let w = img.width;
    map_xy(img, move |x, y, c| {
        let i = y * w + x;
        let (gx, gy) = g[i];
        // Light from the top left glances off the relief.
        let lit = (-gx - gy) * k * 4.0;
        let t = l[i].clamp(0.0, 1.0) * bands + phase + lit * 0.35;
        let v = 0.5 + 0.5 * crate::fast::cos_turns(t);
        let spec = crate::fast::pow(v, 12.0);
        let base = (v * 0.85 + lit * 0.5).clamp(0.0, 1.0);
        [(base * tint[0] + spec * 0.6).min(1.0), (base * tint[1] + spec * 0.6).min(1.0), (base * tint[2] + spec * 0.6).min(1.0), c[3]]
    })
}

pub fn holo_foil(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let freq = p.f("frequency");
    let shift = p.f("shift") / 360.0;
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let sheen = p.f("sheen");
    let relief = p.f("relief");
    let strength = p.f("strength");
    let (l, g) = relief_plane(img, ctx.px(p.num("smooth")));
    let k = relief * 9.0 * ctx.scale;
    let w = img.width;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let i = y * w + x;
        let (u, v) = c2.uv(x, y);
        let (gx, gy) = g[i];
        // Hue runs with tone, sweeps across the frame, and bends with the relief.
        let sweep = (u as f32 * cs + v as f32 * sn) * sheen;
        let t = l[i] * freq + sweep + (gx * cs + gy * sn) * k * 6.0 + shift;
        let hue = hue_color(t.rem_euclid(1.0) * 360.0);
        let lum = l[i].clamp(0.0, 1.0);
        // A pearly foil: pastel rainbow over the tones, brightest on the highlights.
        let foil = [0, 1, 2].map(|j| (lum * 0.55 + 0.45) * mix(1.0, hue[j], 0.7));
        [mix(c[0], foil[0], strength), mix(c[1], foil[1], strength), mix(c[2], foil[2], strength), c[3]]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::{Value, catalog};

    #[test]
    fn smoothing_keeps_big_contours_and_drops_fine_texture() {
        // A big step from dark to light, under a fine two-pixel checker texture.
        let (w, h) = (64usize, 48usize);
        let data = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let v = if x < w / 2 { 0.25 } else { 0.75 } + if (x / 2 + y / 2) % 2 == 0 { 0.06 } else { -0.06 };
                [v, v, v, 1.0]
            })
            .collect();
        let img = Image::from_pixels(w, h, data);
        let ctx = Ctx::full(&img);
        let mut p = catalog().get("edge_detect").map(|s| Params::defaults(&s.params)).unwrap_or_default();
        p.set("mode", Value::Text("glow".into()));
        p.set("strength", Value::Num(1.0));
        let probe = |p: &Params| {
            let out = edge_detect(&img, p, &ctx);
            let at = |x: usize| luma(out.data[(h / 2) * w + x]) / luma(img.data[(h / 2) * w + x]).max(1e-3);
            (at(w / 4), at(w / 2))
        };
        let (texture_sharp, edge_sharp) = probe(&p);
        p.set("smooth", Value::Num(2.5));
        let (texture_smooth, edge_smooth) = probe(&p);
        assert!(texture_smooth < texture_sharp * 0.5, "the texture still shows: {texture_smooth} vs {texture_sharp}");
        assert!(edge_smooth > texture_smooth * 4.0, "the contour faded into the texture: {edge_smooth} vs {texture_smooth}");
        assert!(edge_sharp > 0.0);
    }
}
