//! Blend modes, on display-encoded values, following the standard separable and non-separable
//! compositing formulas.

use neodag::BlendMode;

#[inline(always)]
fn sep(mode: BlendMode, b: f32, s: f32) -> f32 {
    match mode {
        BlendMode::Normal => s,
        BlendMode::Multiply => b * s,
        BlendMode::Screen => b + s - b * s,
        BlendMode::Overlay => hard(s, b),
        BlendMode::HardLight => hard(b, s),
        BlendMode::SoftLight => {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.max(0.0).sqrt() };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }
        BlendMode::ColorDodge => {
            if b <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }
        BlendMode::Darken => b.min(s),
        BlendMode::Lighten => b.max(s),
        BlendMode::Difference => (b - s).abs(),
        BlendMode::Exclusion => b + s - 2.0 * b * s,
        BlendMode::Add => b + s,
        BlendMode::Subtract => (b - s).max(0.0),
        _ => s,
    }
}

#[inline]
fn hard(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b * 2.0 * s
    } else {
        let s2 = 2.0 * s - 1.0;
        b + s2 - b * s2
    }
}

#[inline]
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 && (l - n).abs() > 1e-9 {
        for v in &mut out {
            *v = l + (*v - l) * l / (l - n);
        }
    }
    if x > 1.0 && (x - l).abs() > 1e-9 {
        for v in &mut out {
            *v = l + (*v - l) * (1.0 - l) / (x - l);
        }
    }
    out
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    if max - min <= 1e-9 {
        return [0.0; 3];
    }
    c.map(|v| (v - min) * s / (max - min))
}

/// The colour of `top` blended onto `base` with `mode` (alpha untouched).
#[inline(always)]
pub fn blend(mode: BlendMode, base: [f32; 4], top: [f32; 4]) -> [f32; 4] {
    let b = [base[0], base[1], base[2]];
    let s = [top[0], top[1], top[2]];
    let c = match mode {
        BlendMode::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        BlendMode::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        BlendMode::Color => set_lum(s, lum(b)),
        BlendMode::Luminosity => set_lum(b, lum(s)),
        m => [sep(m, b[0], s[0]), sep(m, b[1], s[1]), sep(m, b[2], s[2])],
    };
    [c[0], c[1], c[2], top[3]]
}

/// Composites `top` over `base`: blended colour mixed in by `amount` (0..=1), alpha mixed too.
#[inline(always)]
pub fn composite(mode: BlendMode, base: [f32; 4], top: [f32; 4], amount: f32) -> [f32; 4] {
    if amount <= 0.0 {
        return base;
    }
    let c = blend(mode, base, top);
    let t = amount.min(1.0);
    [base[0] + (c[0] - base[0]) * t, base[1] + (c[1] - base[1]) * t, base[2] + (c[2] - base[2]) * t, base[3] + (top[3] - base[3]) * t]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_layers_leave_the_base_alone() {
        let base = [0.3, 0.6, 0.2, 1.0];
        let grey = [0.5, 0.5, 0.5, 1.0];
        let white = [1.0, 1.0, 1.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let close = |a: [f32; 4], b: [f32; 4]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5);
        assert!(close(blend(BlendMode::Overlay, base, grey), base));
        assert!(close(blend(BlendMode::SoftLight, base, grey), base));
        assert!(close(blend(BlendMode::Multiply, base, white), base));
        assert!(close(blend(BlendMode::Screen, base, black), base));
        assert!(close(blend(BlendMode::Luminosity, base, base), base));
    }
}
