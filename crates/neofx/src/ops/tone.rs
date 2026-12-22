//! Light and colour kernels.

use super::{luma_plane, map, map_xy, shoulder};
use crate::blur;
use crate::color::{
    hsl_to_rgb, hue_color, hue_delta, lch_to_oklab, luma, mix, oklab_to_lch, oklab_to_rgb, rgb_to_oklab, smoothstep, to_linear, to_srgb,
};
use crate::fast::{exp2, pow};
use crate::image::{Ctx, Image};
use neodag::Params;

// ---------------------------------------------------------------- Light

pub fn exposure(img: &Image, p: &Params, _: &Ctx) -> Image {
    let g = 2f32.powf(p.f("ev"));
    map(img, |c| {
        [
            shoulder(to_srgb(to_linear(c[0]) * g)).max(0.0),
            shoulder(to_srgb(to_linear(c[1]) * g)).max(0.0),
            shoulder(to_srgb(to_linear(c[2]) * g)).max(0.0),
            c[3],
        ]
    })
}

/// A clip-free contrast curve through `(0,0)`, `(pivot,pivot)` and `(1,1)`: power curves on each
/// side of the pivot, steeper (S-shaped) for positive amounts.
#[inline]
fn contrast_curve(x: f32, pivot: f32, g: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < pivot { pivot * pow(x / pivot, g) } else { 1.0 - (1.0 - pivot) * pow((1.0 - x) / (1.0 - pivot), g) }
}

pub fn contrast(img: &Image, p: &Params, _: &Ctx) -> Image {
    let g = (p.f("amount") * 1.3).exp();
    let pivot = p.f("pivot").clamp(0.05, 0.95);
    map(img, |c| [contrast_curve(c[0], pivot, g), contrast_curve(c[1], pivot, g), contrast_curve(c[2], pivot, g), c[3]])
}

pub fn levels(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (ib, iw) = (p.f("in_black"), p.f("in_white"));
    let span = (iw - ib).abs().max(1e-3) * if iw >= ib { 1.0 } else { -1.0 };
    let inv_g = 1.0 / p.f("gamma").max(0.01);
    let (ob, ow) = (p.f("out_black"), p.f("out_white"));
    let f = move |x: f32| ob + (ow - ob) * pow(((x - ib) / span).clamp(0.0, 1.0), inv_g);
    map(img, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]])
}

pub fn tone_curve(img: &Image, p: &Params, _: &Ctx) -> Image {
    let zones = [(0.12f32, p.f("shadows")), (0.37, p.f("darks")), (0.63, p.f("lights")), (0.88, p.f("highlights"))];
    // A 1024-entry table: the curve is smooth, fixed at the ends, and stays monotonic for any
    // settings because the table is forced to be non-decreasing.
    let mut lut = [0.0f32; 1025];
    let mut prev = 0.0f32;
    for (i, v) in lut.iter_mut().enumerate() {
        let x = i as f32 / 1024.0;
        let ends = (4.0 * x * (1.0 - x)).clamp(0.0, 1.0).sqrt();
        let mut y = x;
        for (c, a) in zones {
            y += a * 0.22 * (-((x - c) / 0.15).powi(2)).exp() * ends;
        }
        let y = y.clamp(0.0, 1.0).max(prev);
        prev = y;
        *v = y;
    }
    let f = move |x: f32| {
        let t = x.clamp(0.0, 1.0) * 1024.0;
        let i = (t as usize).min(1023);
        let fr = t - i as f32;
        lut[i] + (lut[i + 1] - lut[i]) * fr
    };
    map(img, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]])
}

pub fn shadows_highlights(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (s, h) = (p.f("shadows"), p.f("highlights"));
    let mut base = luma_plane(img);
    blur::blur_plane(&mut base, img.width, img.height, ctx.px(p.num("radius")));
    let w = img.width;
    map_xy(img, |x, y, c| {
        let b = base[y * w + x];
        let (ws, wh) = (1.0 - smoothstep(0.0, 0.6, b), smoothstep(0.4, 1.0, b));
        let (ws, wh) = (ws * ws.sqrt(), wh * wh.sqrt());
        let g = exp2(1.6 * (s * ws + h * wh));
        [shoulder(to_srgb(to_linear(c[0]) * g)), shoulder(to_srgb(to_linear(c[1]) * g)), shoulder(to_srgb(to_linear(c[2]) * g)), c[3]]
    })
}

pub fn fade(img: &Image, p: &Params, _: &Ctx) -> Image {
    let lift = p.f("lift");
    let top = 1.0 - p.f("cut");
    map(img, |c| [mix(lift, top, c[0].clamp(0.0, 1.0)), mix(lift, top, c[1].clamp(0.0, 1.0)), mix(lift, top, c[2].clamp(0.0, 1.0)), c[3]])
}

pub fn clarity(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = p.f("amount");
    let l = luma_plane(img);
    let mut base = l.clone();
    blur::blur_plane(&mut base, img.width, img.height, ctx.px(p.num("radius")));
    let w = img.width;
    map_xy(img, |x, y, c| {
        let i = y * w + x;
        let detail = l[i] - base[i];
        let mid = 1.0 - (2.0 * l[i] - 1.0).powi(2);
        let d = amount * detail * mid.max(0.0) * 1.6;
        [(c[0] + d).max(0.0), (c[1] + d).max(0.0), (c[2] + d).max(0.0), c[3]]
    })
}

// ---------------------------------------------------------------- Colour

pub fn white_balance(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (t, k) = (p.f("temperature"), p.f("tint"));
    let r = 2f32.powf(0.42 * t + 0.12 * k);
    let g = 2f32.powf(-0.26 * k);
    let b = 2f32.powf(-0.42 * t + 0.12 * k);
    // Keep the overall brightness: divide by the gains' luminance.
    let n = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let (r, g, b) = (r / n, g / n, b / n);
    map(img, |c| {
        [shoulder(to_srgb(to_linear(c[0]) * r)), shoulder(to_srgb(to_linear(c[1]) * g)), shoulder(to_srgb(to_linear(c[2]) * b)), c[3]]
    })
}

/// Applies `f` to each pixel's OKLCh `(L, C, h)`.
fn lch_map(img: &Image, f: impl Fn([f32; 3]) -> [f32; 3] + Sync + Send) -> Image {
    map(img, |c| {
        let lab = rgb_to_oklab(c);
        let lch = oklab_to_lch(lab);
        let out = f(lch);
        // Most adjustments keep the hue: then the new chroma is a scale of `a, b`, exact and free
        // of trigonometry.
        let ab = if out[2] == lch[2] && lch[1] > 1e-7 {
            let k = out[1] / lch[1];
            [lab[1] * k, lab[2] * k]
        } else {
            let o = lch_to_oklab(out);
            [o[1], o[2]]
        };
        oklab_to_rgb([out[0], ab[0], ab[1]], c[3])
    })
}

pub fn saturation(img: &Image, p: &Params, _: &Ctx) -> Image {
    let k = (1.0 + p.f("amount")).max(0.0);
    lch_map(img, |[l, c, h]| [l, c * k, h])
}

pub fn vibrance(img: &Image, p: &Params, _: &Ctx) -> Image {
    let a = p.f("amount");
    lch_map(img, |[l, c, h]| {
        // Quiet colours move most; skin hues (around 40–75° in OKLCh) are partly protected.
        let quiet = 1.0 - smoothstep(0.0, 0.22, c);
        let skin = 1.0 - 0.5 * (1.0 - smoothstep(0.0, 22.0, hue_delta(h, 58.0).abs()));
        [l, (c * (1.0 + a * quiet * skin * 1.2)).max(0.0), h]
    })
}

pub fn hue_shift(img: &Image, p: &Params, _: &Ctx) -> Image {
    // A turn of the OKLab `a, b` plane: the same as adding to the OKLCh hue, without per-pixel
    // trigonometry.
    let (s, c) = p.f("degrees").to_radians().sin_cos();
    map(img, |px| {
        let lab = rgb_to_oklab(px);
        oklab_to_rgb([lab[0], lab[1] * c - lab[2] * s, lab[1] * s + lab[2] * c], px[3])
    })
}

pub fn hue_band(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (center, half) = (p.f("center"), p.f("width").max(1.0) * 0.5);
    let (dh, ds, dl) = (p.f("hue"), p.f("saturation"), p.f("lightness"));
    lch_map(img, |[l, c, h]| {
        let d = hue_delta(center, h).abs();
        let w = (1.0 - smoothstep(half * 0.5, half, d)) * smoothstep(0.0, 0.035, c);
        if w <= 0.0 {
            return [l, c, h];
        }
        [(l + dl * 0.25 * w).clamp(0.0, 1.0), (c * (1.0 + ds * w)).max(0.0), (h + dh * w).rem_euclid(360.0)]
    })
}

pub fn split_tone(img: &Image, p: &Params, _: &Ctx) -> Image {
    let pivot = 0.5 + 0.3 * p.f("balance");
    let sh = hue_ab(p.f("shadow_hue"), p.f("shadow_amount") * 0.09);
    let hi = hue_ab(p.f("highlight_hue"), p.f("highlight_amount") * 0.09);
    map(img, |c| {
        let mut lab = rgb_to_oklab(c);
        let l = luma(c);
        let ws = 1.0 - smoothstep(pivot - 0.45, pivot + 0.15, l);
        let wh = smoothstep(pivot - 0.15, pivot + 0.45, l);
        lab[1] += sh[0] * ws + hi[0] * wh;
        lab[2] += sh[1] * ws + hi[1] * wh;
        oklab_to_rgb(lab, c[3])
    })
}

/// The OKLab `(a, b)` direction of a hue (degrees in the HSL wheel people know), scaled.
fn hue_ab(deg: f32, k: f32) -> [f32; 2] {
    let c = hue_color(deg);
    let lab = rgb_to_oklab([c[0], c[1], c[2], 1.0]);
    let n = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt().max(1e-6);
    [lab[1] / n * k, lab[2] / n * k]
}

pub fn lift_gamma_gain(img: &Image, p: &Params, _: &Ctx) -> Image {
    let lift = [p.f("lift_r"), p.f("lift_g"), p.f("lift_b")];
    let ig = [1.0 / p.f("gamma_r").max(0.01), 1.0 / p.f("gamma_g").max(0.01), 1.0 / p.f("gamma_b").max(0.01)];
    let gain = [p.f("gain_r"), p.f("gain_g"), p.f("gain_b")];
    map(img, |c| {
        let mut o = c;
        for i in 0..3 {
            let x = c[i].clamp(0.0, 1.0);
            let v = (x + lift[i] * (1.0 - x)) * gain[i];
            o[i] = shoulder(pow(v.max(0.0), ig[i]));
        }
        o
    })
}

pub fn channel_mixer(img: &Image, p: &Params, _: &Ctx) -> Image {
    let m = [p.f("rr"), p.f("rg"), p.f("rb"), p.f("gr"), p.f("gg"), p.f("gb"), p.f("br"), p.f("bg"), p.f("bb")];
    map(img, |c| {
        [
            (m[0] * c[0] + m[1] * c[1] + m[2] * c[2]).clamp(0.0, 1.0),
            (m[3] * c[0] + m[4] * c[1] + m[5] * c[2]).clamp(0.0, 1.0),
            (m[6] * c[0] + m[7] * c[1] + m[8] * c[2]).clamp(0.0, 1.0),
            c[3],
        ]
    })
}

pub fn channel_curves(img: &Image, p: &Params, _: &Ctx) -> Image {
    let ch = |n: &str| (p.f(&format!("{n}_black")), p.f(&format!("{n}_white")), 1.0 / p.f(&format!("{n}_gamma")).max(0.01));
    let k = [ch("r"), ch("g"), ch("b")];
    map(img, |c| {
        let mut o = c;
        for i in 0..3 {
            let (b, w, ig) = k[i];
            o[i] = b + (w - b) * pow(c[i].clamp(0.0, 1.0), ig);
        }
        o
    })
}

/// A 256-entry gradient through colour stops `(position, colour)`, interpolated in OKLab.
fn gradient_lut(stops: &[(f32, [f32; 3])]) -> Vec<[f32; 3]> {
    let labs: Vec<(f32, [f32; 3])> = stops.iter().map(|(t, c)| (*t, rgb_to_oklab([c[0], c[1], c[2], 1.0]))).collect();
    (0..256)
        .map(|i| {
            let t = i as f32 / 255.0;
            let mut lab = labs.first().map(|s| s.1).unwrap_or([0.0; 3]);
            for w in labs.windows(2) {
                let (a, b) = (w[0], w[1]);
                if t >= a.0 && t <= b.0 {
                    let f = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 0.0 };
                    lab = [mix(a.1[0], b.1[0], f), mix(a.1[1], b.1[1], f), mix(a.1[2], b.1[2], f)];
                    break;
                }
                if t > b.0 {
                    lab = b.1;
                }
            }
            let c = oklab_to_rgb(lab, 1.0);
            [c[0], c[1], c[2]]
        })
        .collect()
}

#[inline]
fn lut_at(lut: &[[f32; 3]], t: f32) -> [f32; 3] {
    let x = t.clamp(0.0, 1.0) * 255.0;
    let i = (x as usize).min(254);
    let f = x - i as f32;
    let (a, b) = (lut[i], lut[i + 1]);
    [mix(a[0], b[0], f), mix(a[1], b[1], f), mix(a[2], b[2], f)]
}

pub fn gradient_map(img: &Image, p: &Params, _: &Ctx) -> Image {
    let lut = gradient_lut(&[(0.0, p.color("shadow")), (p.f("midpoint").clamp(0.05, 0.95), p.color("mid")), (1.0, p.color("highlight"))]);
    map(img, |c| {
        let g = lut_at(&lut, luma(c));
        [g[0], g[1], g[2], c[3]]
    })
}

pub fn duotone(img: &Image, p: &Params, _: &Ctx) -> Image {
    let lut = gradient_lut(&[(0.0, p.color("dark")), (1.0, p.color("light"))]);
    let g = (p.f("contrast") * 1.3).exp();
    map(img, |c| {
        let t = contrast_curve(luma(c), 0.5, g);
        let v = lut_at(&lut, t);
        [v[0], v[1], v[2], c[3]]
    })
}

pub fn monochrome(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (r, g, b) = (p.f("red"), p.f("green"), p.f("blue"));
    map(img, |c| {
        let v = (r * c[0] + g * c[1] + b * c[2]).clamp(0.0, 1.0);
        [v, v, v, c[3]]
    })
}

pub fn colorize(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (h, s, dl) = (p.f("hue"), p.f("saturation"), p.f("lightness"));
    map(img, |c| {
        let l = luma(c).clamp(0.0, 1.0);
        let l = if dl >= 0.0 { l + (1.0 - l) * dl } else { l * (1.0 + dl) };
        hsl_to_rgb([h, s, l], c[3])
    })
}

pub fn channel_swap(img: &Image, p: &Params, _: &Ctx) -> Image {
    let idx = |ch: u8| match ch {
        b'r' => 0,
        b'g' => 1,
        _ => 2,
    };
    let order = p.text("order").as_bytes();
    let perm = if order.len() == 3 { [idx(order[0]), idx(order[1]), idx(order[2])] } else { [0, 1, 2] };
    map(img, |c| [c[perm[0]], c[perm[1]], c[perm[2]], c[3]])
}

pub fn color_splash(img: &Image, p: &Params, _: &Ctx) -> Image {
    let (hue, half, soft) = (p.f("hue"), p.f("width") * 0.5, p.f("softness").max(0.5));
    lch_map(img, |[l, c, h]| {
        let keep = 1.0 - smoothstep(half, half + soft, hue_delta(hue, h).abs());
        [l, c * keep, h]
    })
}

/// Fixed retro palettes (our own selections of colours, as encoded sRGB 0–255).
pub fn palette(name: &str) -> &'static [[u8; 3]] {
    match name {
        "handheld_green" => &[[15, 56, 15], [48, 98, 48], [139, 172, 15], [155, 188, 15]],
        "cga_cyan" => &[[0, 0, 0], [85, 255, 255], [255, 85, 255], [255, 255, 255]],
        "cga_warm" => &[[0, 0, 0], [85, 255, 85], [255, 85, 85], [255, 255, 85]],
        "ega16" => &[
            [0, 0, 0],
            [0, 0, 170],
            [0, 170, 0],
            [0, 170, 170],
            [170, 0, 0],
            [170, 0, 170],
            [170, 85, 0],
            [170, 170, 170],
            [85, 85, 85],
            [85, 85, 255],
            [85, 255, 85],
            [85, 255, 255],
            [255, 85, 85],
            [255, 85, 255],
            [255, 255, 85],
            [255, 255, 255],
        ],
        "teletext8" => &[[0, 0, 0], [255, 0, 0], [0, 255, 0], [255, 255, 0], [0, 0, 255], [255, 0, 255], [0, 255, 255], [255, 255, 255]],
        "sepia4" => &[[43, 28, 18], [112, 76, 48], [188, 146, 102], [240, 218, 180]],
        "neon6" => &[[8, 4, 20], [60, 10, 110], [255, 40, 160], [0, 230, 255], [40, 90, 255], [250, 245, 255]],
        "pastel6" => &[[250, 200, 210], [255, 226, 180], [250, 245, 200], [190, 235, 210], [185, 215, 245], [215, 195, 240]],
        "mono2" => &[[0, 0, 0], [255, 255, 255]],
        "noir3" => &[[10, 10, 12], [120, 120, 124], [240, 238, 232]],
        "sunset5" => &[[45, 15, 70], [150, 30, 110], [240, 90, 60], [255, 180, 70], [255, 235, 190]],
        "vapor6" => &[[25, 20, 60], [110, 50, 160], [255, 110, 200], [90, 220, 240], [150, 255, 200], [255, 230, 250]],
        _ => &[[0, 0, 0], [255, 255, 255]],
    }
}

/// The Bayer threshold (matrix of side `2^n`, `n` in 1..=3) at absolute `(x, y)`, in `0..1`.
pub(crate) fn bayer(n: u32, x: i64, y: i64) -> f32 {
    let n = n.clamp(1, 3);
    let size = 1i64 << n;
    let (mut x, mut y) = (x.rem_euclid(size) as u32, y.rem_euclid(size) as u32);
    let mut v = 0u32;
    for _ in 0..n {
        v = (v << 2) | (((x & 1) ^ (y & 1)) << 1 | (y & 1));
        x >>= 1;
        y >>= 1;
    }
    // The lowest coordinate bits end up most significant, as in the recursive Bayer matrix.
    (v as f32 + 0.5) / (size * size) as f32
}

pub fn palette_map(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let pal: Vec<([f32; 3], [f32; 3])> = palette(p.text("palette"))
        .iter()
        .map(|c| {
            let rgb = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
            (rgb, rgb_to_oklab([rgb[0], rgb[1], rgb[2], 1.0]))
        })
        .collect();
    let dither = p.f("dither");
    let spread = 0.6 / (pal.len() as f32).sqrt();
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let t = (bayer(3, c2.ax(x), c2.ay(y)) - 0.5) * dither * spread;
        let q = [c[0] + t, c[1] + t, c[2] + t, 1.0];
        let lab = rgb_to_oklab(q);
        let mut best = 0;
        let mut bd = f32::MAX;
        for (i, (_, pl)) in pal.iter().enumerate() {
            let d = (lab[0] - pl[0]).powi(2) * 1.4 + (lab[1] - pl[1]).powi(2) + (lab[2] - pl[2]).powi(2);
            if d < bd {
                bd = d;
                best = i;
            }
        }
        let rgb = pal.get(best).map(|e| e.0).unwrap_or([0.0; 3]);
        [rgb[0], rgb[1], rgb[2], c[3]]
    })
}
