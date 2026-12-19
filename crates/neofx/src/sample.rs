//! Procedural sample images, made entirely from code (our own work, no photographs), for previews,
//! tests and the agent's calibration.

use crate::color::{hsl_to_rgb, mix, smoothstep, to_srgb};
use crate::image::Image;
use crate::{noise, par};

/// A sunset landscape: a graded sky with a sun and glow, three layered ridges, a lake with a
/// rippled reflection, fine foreground texture, and a calibration strip (grey ramp and hue wheel)
/// along the bottom edge.
pub fn scene(width: usize, height: usize) -> Image {
    let (w, h) = (width.max(8), height.max(8));
    let horizon = 0.58f64;
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let u = (x as f64 + 0.5) / w as f64;
            let v = (y as f64 + 0.5) / h as f64;
            *o = scene_px(u, v, w as f64 / h as f64, horizon);
            // Calibration strip: the bottom 7%.
            if v > 0.93 {
                let t = u as f32;
                *o = if v < 0.965 {
                    let g = (t * 12.0).floor() / 11.0;
                    [g, g, g, 1.0]
                } else {
                    hsl_to_rgb([t * 360.0, 0.85, 0.5], 1.0)
                };
            }
        }
    });
    Image::from_pixels(w, h, data)
}

fn scene_px(u: f64, v: f64, aspect: f64, horizon: f64) -> [f32; 4] {
    let (sun_u, sun_v) = (0.62, horizon - 0.12);
    let du = (u - sun_u) * aspect;
    // Sky (linear light gradient, then encoded).
    let sky = |v: f64| -> [f32; 3] {
        let t = (v / horizon).clamp(0.0, 1.0) as f32;
        let top = [0.02f32, 0.03, 0.12];
        let mid = [0.22f32, 0.07, 0.32];
        let low = [1.0f32, 0.42, 0.12];
        let a = smoothstep(0.0, 0.65, t);
        let b = smoothstep(0.55, 1.0, t);
        let c: Vec<f32> = (0..3).map(|i| mix(mix(top[i], mid[i], a), low[i], b)).collect();
        [c[0], c[1], c[2]]
    };
    let sun_glow = |u: f64, v: f64| -> f32 {
        let d = ((u - sun_u) * aspect).hypot(v - sun_v);
        let disc = 1.0 - smoothstep(0.055, 0.06, d as f32);
        let glow = (-(d * d) / 0.01).exp() as f32 * 0.9 + (-(d * d) / 0.08).exp() as f32 * 0.35;
        disc * 2.2 + glow
    };
    // Ridges: three layers of fractal skylines, darker and bluer in front.
    let ridge = |u: f64, base: f64, amp: f64, seed: u64| base - amp * (0.5 + 0.5 * noise::fbm(u * 6.0, 0.0, 5, seed) as f64);
    let r1 = ridge(u, horizon - 0.02, 0.16, 11);
    let r2 = ridge(u, horizon + 0.0, 0.10, 23);
    let r3 = ridge(u, horizon + 0.01, 0.05, 37);
    let lin = if v < horizon {
        let mut c = sky(v);
        let g = sun_glow(u, v);
        let sun_col = [1.0f32, 0.78, 0.45];
        for i in 0..3 {
            c[i] += sun_col[i] * g;
        }
        // Thin clouds catching light.
        let cl = (noise::fbm(u * 5.0 * aspect, v * 22.0, 5, 3) as f64).max(0.0) * smoothstep(0.1, 0.45, v as f32) as f64;
        for i in 0..3 {
            c[i] += (cl * 0.25) as f32 * [1.0, 0.5, 0.45][i];
        }
        let haze = [0.55f32, 0.22, 0.30];
        if v > r1 {
            let k = 0.35;
            c = [mix(c[0], haze[0] * 0.5, 1.0 - k), mix(c[1], haze[1] * 0.5, 1.0 - k), mix(c[2], haze[2] * 0.5, 1.0 - k)];
        }
        if v > r2 {
            c = [0.08, 0.04, 0.12];
        }
        if v > r3 {
            c = [0.025, 0.02, 0.05];
        }
        c
    } else {
        // Lake: reflected sky with ripples, plus a sun path.
        let depth = (v - horizon) / (1.0 - horizon);
        let ripple = noise::fbm(u * 40.0 * aspect, v * 260.0 * (1.0 + depth * 2.0), 3, 5) as f64 * 0.012 * (0.4 + depth);
        let rv = (2.0 * horizon - v + ripple).clamp(0.0, horizon);
        let mut c = sky(rv);
        let g = sun_glow(u + ripple * 2.0, rv);
        let path = (-(du * du) / (0.002 + depth * 0.02)).exp() as f32;
        let sparkle = (noise::rand((u * 900.0) as i64, (v * 600.0) as i64, 9, 1) > 0.93) as i32 as f32 * path;
        for i in 0..3 {
            c[i] = c[i] * 0.55 + [1.0f32, 0.7, 0.4][i] * (g * 0.35 + sparkle * 0.8);
        }
        // Foreground reeds: fine dark texture near the bottom.
        let reeds = smoothstep(0.86, 0.93, v as f32) * (0.5 + 0.5 * noise::value2(u * 900.0, v * 40.0, 77)).clamp(0.0, 1.0);
        for v in &mut c {
            *v = mix(*v, 0.01, reeds * 0.9);
        }
        c
    };
    [to_srgb(lin[0].max(0.0)).min(1.0), to_srgb(lin[1].max(0.0)).min(1.0), to_srgb(lin[2].max(0.0)).min(1.0), 1.0]
}

/// A calibration chart: a smooth luma ramp, a hue × lightness field, flat patches, fine lines and
/// a skin-tone band. The agent measures each node's effect on it.
pub fn chart(width: usize, height: usize) -> Image {
    let (w, h) = (width.max(8), height.max(8));
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let u = (x as f32 + 0.5) / w as f32;
            let v = (y as f32 + 0.5) / h as f32;
            *o = if v < 0.18 {
                [u, u, u, 1.0]
            } else if v < 0.62 {
                let l = 0.15 + 0.7 * (1.0 - (v - 0.18) / 0.44);
                hsl_to_rgb([u * 360.0, 0.7, l], 1.0)
            } else if v < 0.78 {
                // Twelve flat patches, including skin, foliage and sky tones.
                let k = (u * 12.0).floor() as usize;
                let pal = [
                    [0.45, 0.32, 0.26],
                    [0.78, 0.58, 0.48],
                    [0.38, 0.48, 0.62],
                    [0.35, 0.42, 0.24],
                    [0.52, 0.5, 0.7],
                    [0.4, 0.74, 0.66],
                    [0.86, 0.48, 0.17],
                    [0.28, 0.35, 0.65],
                    [0.76, 0.32, 0.38],
                    [0.36, 0.22, 0.42],
                    [0.62, 0.74, 0.25],
                    [0.88, 0.63, 0.18],
                ];
                let c = pal[k.min(11)];
                [c[0], c[1], c[2], 1.0]
            } else if v < 0.88 {
                // Fine detail: lines and a soft-edged disc.
                let lines = if ((x / 2) % 2) == 0 { 0.8 } else { 0.2 };
                let d = ((u - 0.75) * 3.0).hypot((v - 0.83) * 10.0);
                let disc = 1.0 - smoothstep(0.2, 0.25, d);
                let g = if u < 0.5 { lines } else { mix(0.25, 0.95, disc) };
                [g, g, g, 1.0]
            } else {
                // Skin band: a ramp through several skin tones.
                let a = [0.95, 0.8, 0.7];
                let b = [0.36, 0.22, 0.15];
                [mix(a[0], b[0], u), mix(a[1], b[1], u), mix(a[2], b[2], u), 1.0]
            };
        }
    });
    Image::from_pixels(w, h, data)
}
