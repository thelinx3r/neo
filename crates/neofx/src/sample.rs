//! Procedural sample images, made entirely from code (our own work, no photographs), for previews,
//! tests and trying looks out.

use std::sync::Arc;

use crate::color::{hsl_to_rgb, mix, smoothstep, to_srgb};
use crate::image::Image;
use crate::matte::Matte;
use crate::{noise, par};

/// A late-afternoon landscape with a broad palette: a blue sky warming to peach at the horizon,
/// a low sun with glow, drifting clouds, hazy blue mountains, green hills with texture, a lake with
/// a rippled reflection, a striped red-and-yellow balloon, and a calibration strip (grey ramp and
/// hue wheel) along the bottom edge.
pub fn scene(width: usize, height: usize) -> Image {
    let (w, h) = (width.max(8), height.max(8));
    let horizon = 0.6f64;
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
    Image::from_pixels(w, h, data).with_subject(Some(Arc::new(balloon(w, h))))
}

/// The balloon's size and place in the scene: its centre across and down, and its radius.
const BALLOON: (f64, f64, f64) = (0.26, 0.27, 0.075);

/// The scene's subject: the balloon with its basket (what is between them, a gap a person would
/// not cut out, belongs to it).
fn balloon(w: usize, h: usize) -> Matte {
    let (bu, bv, br) = BALLOON;
    let aspect = w as f64 / h as f64;
    let data = par::build(w, h, 0.0f32, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            // Sixteen samples a pixel give a smooth edge.
            let hits = (0..16)
                .filter(|s| {
                    let u = (x as f64 + (f64::from(s % 4) + 0.5) / 4.0) / w as f64;
                    let v = (y as f64 + (f64::from(s / 4) + 0.5) / 4.0) / h as f64;
                    let (dx, dy) = ((u - bu) * aspect, (v - bv) * 1.15);
                    let (kx, ky) = (dx, v - (bv + br * 1.25));
                    (dx.hypot(dy) < br && dy < br * 0.95) || (kx.abs() < 0.012 && ky > -br * 0.4 && ky < 0.012)
                })
                .count();
            *o = hits as f32 / 16.0;
        }
    });
    Matte::new(w, h, data)
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

/// Linear-light colour of the scene at `(u, v)` before the lake (used for reflections too).
fn land_and_sky(u: f64, v: f64, aspect: f64, horizon: f64) -> [f32; 3] {
    let (sun_u, sun_v) = (0.74, horizon - 0.1);
    let t = (v / horizon).clamp(0.0, 1.0) as f32;
    let mut c = mix3(mix3([0.025, 0.07, 0.26], [0.13, 0.27, 0.58], smoothstep(0.0, 0.6, t)), [0.8, 0.5, 0.3], smoothstep(0.6, 1.0, t));
    // Sun disc and glow.
    let d = ((u - sun_u) * aspect).hypot(v - sun_v);
    let disc = 1.0 - smoothstep(0.038, 0.043, d as f32);
    let glow = (-(d * d) / 0.003).exp() as f32 * 0.9 + (-(d * d) / 0.04).exp() as f32 * 0.22;
    for (i, s) in [1.0f32, 0.86, 0.62].iter().enumerate() {
        c[i] += s * (disc * 3.0 + glow);
    }
    // Clouds.
    let cl = (noise::fbm(u * 3.2 * aspect, v * 11.0, 6, 3) - 0.12).max(0.0)
        * 1.5
        * smoothstep(0.05, 0.4, v as f32)
        * (1.0 - smoothstep(0.42, 0.58, v as f32));
    c = mix3(c, [0.75, 0.66, 0.62], cl.min(0.7));
    // Mountains (hazy blue), then two green hills.
    let ridge = |base: f64, amp: f64, freq: f64, seed: u64| base - amp * (0.5 + 0.5 * noise::fbm(u * freq, 0.0, 5, seed) as f64);
    if v > ridge(horizon - 0.03, 0.13, 5.0, 11) {
        c = mix3(c, [0.12, 0.16, 0.3], 0.8);
    }
    let hill = ridge(horizon + 0.005, 0.07 * (1.2 - u), 3.0, 23);
    if v > hill {
        let tex = 0.8 + 0.25 * noise::fbm(u * 120.0, v * 60.0, 3, 41);
        let lit = 1.0 + 0.6 * (1.0 - smoothstep(0.0, 0.03, (v - hill) as f32));
        c = [0.035 * tex * lit, 0.13 * tex * lit, 0.03 * tex];
    }
    // The balloon: a striped envelope and a basket.
    let (bu, bv, br) = BALLOON;
    let (dx, dy) = ((u - bu) * aspect, (v - bv) * 1.15);
    let rr = dx.hypot(dy);
    if rr < br && dy < br * 0.95 {
        let stripe = ((dx / br * 4.0 + 8.0).floor() as i64).rem_euclid(2) == 0;
        let shade = (0.55 + 0.6 * (1.0 - (rr / br) as f32).sqrt()) * (1.0 - 0.35 * smoothstep(-0.3, 1.0, (dx / br) as f32));
        let col = if stripe { [0.85, 0.04, 0.03] } else { [0.95, 0.62, 0.05] };
        c = [col[0] * shade, col[1] * shade, col[2] * shade];
    }
    let (ku, kv) = ((u - bu) * aspect, v - (bv + br * 1.25));
    if ku.abs() < 0.012 && kv.abs() < 0.012 {
        c = [0.12, 0.06, 0.02];
    }
    c
}

fn scene_px(u: f64, v: f64, aspect: f64, horizon: f64) -> [f32; 4] {
    let lin = if v < horizon {
        land_and_sky(u, v, aspect, horizon)
    } else {
        // Lake: the mirrored scene, rippled and darkened, plus a sun path.
        let depth = (v - horizon) / (1.0 - horizon);
        let ripple = noise::fbm(u * 40.0 * aspect, v * 260.0 * (1.0 + depth * 2.0), 3, 5) as f64 * 0.01 * (0.4 + depth);
        let rv = (2.0 * horizon - v + ripple).clamp(0.0, horizon - 1e-3);
        let mut c = land_and_sky(u + ripple, rv, aspect, horizon);
        let du = (u - 0.74) * aspect;
        let path = (-(du * du) / (0.002 + depth * 0.02)).exp() as f32;
        let sparkle = (noise::rand((u * 900.0) as i64, (v * 600.0) as i64, 9, 1) > 0.94) as i32 as f32 * path;
        for (i, k) in c.iter_mut().enumerate() {
            *k = *k * 0.5 + [1.0f32, 0.8, 0.5][i] * sparkle * 1.2 + [0.0f32, 0.02, 0.04][i];
        }
        // Foreground reeds: fine dark texture near the bottom.
        let reeds = smoothstep(0.85, 0.93, v as f32) * (0.5 + 0.5 * noise::value2(u * 900.0, v * 40.0, 77)).clamp(0.0, 1.0);
        for k in &mut c {
            *k = mix(*k, 0.01, reeds * 0.9);
        }
        c
    };
    [to_srgb(lin[0].max(0.0)).min(1.0), to_srgb(lin[1].max(0.0)).min(1.0), to_srgb(lin[2].max(0.0)).min(1.0), 1.0]
}

/// A calibration chart: a smooth luma ramp, a hue × lightness field, flat patches, fine lines and
/// a skin-tone band. It shows what a node does to every tone and hue.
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
