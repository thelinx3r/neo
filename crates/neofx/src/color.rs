//! Colour helpers: transfer curves, perceptual (OKLab / OKLCh) and HSL spaces.
//!
//! Creative adjustments run on display-encoded values (what people see and tune). Operations that
//! model light (exposure, bloom, blur of highlights) convert to linear light first. Hue,
//! saturation and lightness changes go through OKLab, a perceptual space in which rotating the hue
//! keeps lightness steady, so a hue shift never turns yellows muddy or blues neon.

/// Rec. 709 luma of encoded RGB.
#[inline]
pub fn luma(p: [f32; 4]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

mod tables {
    include!(concat!(env!("OUT_DIR"), "/srgb_tables.rs"));
}

/// Linear interpolation in a transfer table, for `x` in `0..=1`.
#[inline]
fn lookup(table: &[f32; tables::TABLE_STEPS + 1], x: f32) -> f32 {
    let f = x * tables::TABLE_STEPS as f32;
    let i = (f as usize).min(tables::TABLE_STEPS - 1);
    let w = f - i as f32;
    table[i] + (table[i + 1] - table[i]) * w
}

/// sRGB decode (encoded → linear light). Negative values mirror. In `0..=1` it reads a table
/// (within 1e-6 of the formula); values outside it (high dynamic range) use the formula.
#[inline]
pub fn to_linear(c: f32) -> f32 {
    if (0.0..=1.0).contains(&c) {
        return lookup(&tables::DECODE, c);
    }
    let a = c.abs();
    let l = if a <= 0.04045 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) };
    l.copysign(c)
}

/// sRGB encode (linear light → encoded). Negative values mirror. In `0..=1` it reads a table
/// (within 3e-5 of the formula, a hundredth of an 8-bit level).
#[inline]
pub fn to_srgb(l: f32) -> f32 {
    if (0.003_130_8..=1.0).contains(&l) {
        return lookup(&tables::ENCODE, l);
    }
    let a = l.abs();
    let c = if a <= 0.003_130_8 { a * 12.92 } else { 1.055 * a.powf(1.0 / 2.4) - 0.055 };
    c.copysign(l)
}

/// Cube root: a bit-level first guess and three Newton steps (full `f32` precision, a fraction
/// of the cost of the library routine, which matters in the interpreted plug-in).
#[inline]
pub fn cbrt(x: f32) -> f32 {
    let a = x.abs();
    if !(1e-30..=1e30).contains(&a) {
        return x.cbrt();
    }
    let mut y = f32::from_bits(a.to_bits() / 3 + 709_921_077);
    for _ in 0..3 {
        y = (2.0 * y + a / (y * y)) * (1.0 / 3.0);
    }
    y.copysign(x)
}

/// `atan2(y, x)` in degrees, `0..360`, within 0.001° (Abramowitz & Stegun 4.4.49).
#[inline]
pub fn hue_angle(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let (lo, hi) = (ax.min(ay), ax.max(ay));
    if hi <= 0.0 || hi.is_nan() {
        return 0.0;
    }
    let t = lo / hi;
    let s = t * t;
    let mut r = t * (0.999_866 + s * (-0.330_299_5 + s * (0.180_141 + s * (-0.085_133 + s * 0.020_835_1))));
    if ay > ax {
        r = std::f32::consts::FRAC_PI_2 - r;
    }
    if x < 0.0 {
        r = std::f32::consts::PI - r;
    }
    let d = r.to_degrees();
    if y < 0.0 { 360.0 - d } else { d }
}

/// Encoded RGB → OKLab `[L, a, b]`.
#[inline]
pub fn rgb_to_oklab(p: [f32; 4]) -> [f32; 3] {
    let r = to_linear(p[0]);
    let g = to_linear(p[1]);
    let b = to_linear(p[2]);
    let l = 0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let l = cbrt(l);
    let m = cbrt(m);
    let s = cbrt(s);
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab → encoded RGB (alpha taken from `alpha`). Out-of-gamut results are clamped to `0..=1`
/// per channel after a gentle chroma reduction so hue survives.
#[inline]
pub fn oklab_to_rgb(lab: [f32; 3], alpha: f32) -> [f32; 4] {
    let inside = |rgb: &[f32; 3]| rgb.iter().all(|c| (-0.0005..=1.0005).contains(c));
    let mut rgb = oklab_to_linear(lab);
    if !inside(&rgb) {
        // The largest share of the chroma that fits, keeping lightness and hue. Bisection makes it
        // continuous in the input, so a smooth gradient that crosses the gamut edge stays smooth
        // (a fixed reduction step would leave visible bands).
        // Nine halvings place the chroma within 1/512 of the edge: steps far below what an
        // 8- or 16-bit image shows, at a third of the cost of full precision.
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..9 {
            let mid = 0.5 * (lo + hi);
            if inside(&oklab_to_linear([lab[0], lab[1] * mid, lab[2] * mid])) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        rgb = oklab_to_linear([lab[0], lab[1] * lo, lab[2] * lo]);
    }
    [to_srgb(rgb[0]).clamp(0.0, 1.0), to_srgb(rgb[1]).clamp(0.0, 1.0), to_srgb(rgb[2]).clamp(0.0, 1.0), alpha]
}

#[inline]
fn oklab_to_linear(lab: [f32; 3]) -> [f32; 3] {
    let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let l = l * l * l;
    let m = m * m * m;
    let s = s * s * s;
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// OKLab → `(L, chroma, hue in degrees 0..360)`.
#[inline]
pub fn oklab_to_lch(lab: [f32; 3]) -> [f32; 3] {
    let c = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    let h = hue_angle(lab[2], lab[1]);
    [lab[0], c, if h >= 360.0 { h - 360.0 } else { h }]
}

/// `(L, chroma, hue°)` → OKLab.
#[inline]
pub fn lch_to_oklab(lch: [f32; 3]) -> [f32; 3] {
    let h = lch[2].to_radians();
    [lch[0], lch[1] * h.cos(), lch[1] * h.sin()]
}

/// Encoded RGB → HSL `(hue° 0..360, saturation 0..1, lightness 0..1)`.
pub fn rgb_to_hsl(p: [f32; 4]) -> [f32; 3] {
    let (r, g, b) = (p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0), p[2].clamp(0.0, 1.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-6 {
        return [0.0, 0.0, l];
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s, l]
}

/// HSL → encoded RGB.
pub fn hsl_to_rgb(hsl: [f32; 3], alpha: f32) -> [f32; 4] {
    let h = hsl[0].rem_euclid(360.0) / 360.0;
    let s = hsl[1].clamp(0.0, 1.0);
    let l = hsl[2].clamp(0.0, 1.0);
    if s <= 0.0 {
        return [l, l, l, alpha];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |t: f32| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0), alpha]
}

/// A fully saturated colour of hue `deg` at half lightness.
pub fn hue_color(deg: f32) -> [f32; 3] {
    let c = hsl_to_rgb([deg, 1.0, 0.5], 1.0);
    [c[0], c[1], c[2]]
}

/// Smallest signed angle from `a` to `b`, in degrees (`-180..180`).
#[inline]
pub fn hue_delta(a: f32, b: f32) -> f32 {
    (b - a + 540.0).rem_euclid(360.0) - 180.0
}

/// Hermite smoothstep.
#[inline]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if e1 <= e0 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Linear mix.
#[inline]
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Mixes the colour channels of two pixels, keeping `a`'s alpha.
#[inline]
pub fn mix_px(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t), a[3]]
}

/// Saturation (HSV-style chroma over value) of encoded RGB, 0 grey – 1 pure.
#[inline]
pub fn saturation(p: [f32; 4]) -> f32 {
    let max = p[0].max(p[1]).max(p[2]);
    let min = p[0].min(p[1]).min(p[2]);
    if max <= 1e-6 { 0.0 } else { ((max - min) / max).clamp(0.0, 1.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_round_trips_in_gamut_colours() {
        for p in [[0.2, 0.5, 0.8, 1.0], [1.0, 1.0, 1.0, 1.0], [0.9, 0.1, 0.05, 1.0], [0.0, 0.0, 0.0, 1.0]] {
            let back = oklab_to_rgb(rgb_to_oklab(p), 1.0);
            for i in 0..3 {
                assert!((back[i] - p[i]).abs() < 2e-3, "{p:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn fast_paths_agree_with_the_formulas() {
        let exact_decode = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        let exact_encode = |l: f32| if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        let (mut dec, mut enc, mut cb, mut hue) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for i in 0..=100_000 {
            let x = i as f32 / 100_000.0;
            dec = dec.max((to_linear(x) - exact_decode(x)).abs());
            enc = enc.max((to_srgb(x) - exact_encode(x)).abs());
            let v = x * 3.0 - 1.0;
            cb = cb.max((cbrt(v) - v.cbrt()).abs() / v.cbrt().abs().max(1e-9));
            let a = x * std::f32::consts::TAU;
            let (y, xx) = (a.sin() * 0.3, a.cos() * 0.3);
            let want = y.atan2(xx).to_degrees().rem_euclid(360.0);
            let d = (hue_angle(y, xx) - want).abs();
            hue = hue.max(d.min(360.0 - d));
        }
        assert!(dec < 2e-6, "decode {dec}");
        assert!(enc < 3e-5, "encode {enc}");
        assert!(cb < 1e-6, "cbrt {cb}");
        assert!(hue < 1e-3, "hue {hue}");
        // Outside 0..1 the formulas still apply, mirrored below zero.
        assert!((to_linear(1.5) - exact_decode(1.5)).abs() < 1e-5);
        assert!((to_srgb(-0.25) + exact_encode(0.25)).abs() < 1e-6);
    }

    #[test]
    fn hsl_round_trips() {
        let p = [0.3, 0.7, 0.45, 1.0];
        let back = hsl_to_rgb(rgb_to_hsl(p), 1.0);
        for i in 0..3 {
            assert!((back[i] - p[i]).abs() < 1e-4);
        }
    }
}
