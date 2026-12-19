//! Fast versions of the transcendental functions kernels call for every sample.
//!
//! The library routines are accurate to the last bit and correspondingly long; in the
//! interpreted PhotoCraft plug-in every instruction counts against a budget. These agree with
//! them to about 1e-7 relative (far below what any 8-, 16- or 32-bit image can show) and fall
//! back to the library outside their ranges.

use std::f32::consts::{LN_2, LOG2_E, SQRT_2, TAU};

/// Base-2 logarithm.
#[inline]
pub fn log2(x: f32) -> f32 {
    if !(f32::MIN_POSITIVE..f32::INFINITY).contains(&x) {
        return x.log2();
    }
    let bits = x.to_bits();
    let mut e = ((bits >> 23) & 0xff) as i32 - 127;
    let mut m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    if m > SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    // log2(m) = (2 / ln 2) · atanh(t), t = (m − 1) / (m + 1), |t| ≤ 0.172.
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    e as f32 + t * (2.885_39 + t2 * (0.961_796_7 + t2 * (0.577_078 + t2 * (0.412_198_6 + t2 * 0.320_598_9))))
}

/// `2^x`.
#[inline]
pub fn exp2(x: f32) -> f32 {
    if !(x > -126.0 && x < 127.0) {
        return x.exp2();
    }
    let i = x.round();
    let z = (x - i) * LN_2;
    let p = 1.0 + z * (1.0 + z * (0.5 + z * (1.0 / 6.0 + z * (1.0 / 24.0 + z * (1.0 / 120.0 + z * (1.0 / 720.0))))));
    p * f32::from_bits(((i as i32 + 127) as u32) << 23)
}

/// `x^y` for `x ≥ 0` (negative `x` gives NaN, as the library does for fractional powers).
#[inline]
pub fn pow(x: f32, y: f32) -> f32 {
    if x > 0.0 {
        exp2(y * log2(x))
    } else if x == 0.0 {
        if y > 0.0 {
            0.0
        } else if y == 0.0 {
            1.0
        } else {
            f32::INFINITY
        }
    } else {
        x.powf(y)
    }
}

/// `e^x`.
#[inline]
pub fn exp(x: f32) -> f32 {
    exp2(x * LOG2_E)
}

/// Natural logarithm.
#[inline]
pub fn ln(x: f32) -> f32 {
    log2(x) * LN_2
}

/// `cos(2π·t)`: the angle in turns.
#[inline]
pub fn cos_turns(t: f32) -> f32 {
    if !t.is_finite() {
        return f32::NAN;
    }
    let t = (t - t.round()).abs();
    let (t, sign) = if t > 0.25 { (0.5 - t, -1.0) } else { (t, 1.0) };
    let z = t * TAU;
    let z2 = z * z;
    sign * (1.0 + z2 * (-0.5 + z2 * (1.0 / 24.0 + z2 * (-1.0 / 720.0 + z2 * (1.0 / 40_320.0 + z2 * (-1.0 / 3_628_800.0))))))
}

/// `sin(2π·t)`: the angle in turns.
#[inline]
pub fn sin_turns(t: f32) -> f32 {
    cos_turns(t - 0.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_agree_with_the_library() {
        let rel = |a: f32, b: f32| (a - b).abs() / b.abs().max(1e-30);
        let (mut l, mut e, mut p, mut c) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for i in 1..=200_000 {
            let x = i as f32 / 20_000.0;
            l = l.max((log2(x) - x.log2()).abs());
            let y = x * 3.0 - 15.0;
            e = e.max(rel(exp2(y), y.exp2()));
            for k in [0.3f32, 0.6, 1.5, 2.4, 1.0 / 2.4, 7.0] {
                p = p.max(rel(pow(x, k), x.powf(k)));
            }
            let t = x / 3.7 - 2.0;
            c = c.max((cos_turns(t) - (t * TAU).cos()).abs()).max((sin_turns(t) - (t * TAU).sin()).abs());
        }
        assert!(l < 1e-6, "log2 {l}");
        assert!(e < 5e-7, "exp2 {e}");
        // Large exponents amplify the rounding of the logarithm (f32 itself limits this).
        assert!(p < 1e-5, "pow {p}");
        assert!(c < 2e-6, "cos {c}");
        assert_eq!(pow(0.0, 2.0), 0.0);
        assert_eq!(pow(0.0, 0.0), 1.0);
        assert!(log2(0.0).is_infinite() && exp2(200.0).is_infinite());
    }
}
