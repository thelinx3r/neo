//! Drawing kernels: pen hatching, stippling, character mosaics and pencil sketches.
//!
//! Every mark is placed on a grid of absolute canvas positions (so bands and reduced previews
//! agree), and its size or presence follows the tone of the picture underneath.

use super::{luma_plane, map_xy};
use crate::blur;
use crate::color::{luma, mix, smoothstep};
use crate::image::{Ctx, Image};
use crate::noise;
use neodag::Params;

/// Mixes two colours.
#[inline]
fn blend3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

/// A colour scaled to full brightness (its hue and saturation, lifted).
#[inline]
fn lifted(c: [f32; 4]) -> [f32; 3] {
    let m = c[0].max(c[1]).max(c[2]).max(0.05);
    [(c[0] / m).min(1.0), (c[1] / m).min(1.0), (c[2] / m).min(1.0)]
}

pub fn hatching(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let sp = ctx.px(p.num("spacing")).max(1.5);
    let layers = p.int("layers").clamp(1, 4) as usize;
    let a0 = p.f("angle");
    let weight = p.f("weight");
    let wobble = p.f("wobble");
    let tint = p.f("color");
    let (ink, paper) = (p.color("ink"), p.color("paper"));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    // Each further layer crosses the earlier ones and starts in a darker tone.
    let angles: Vec<(f32, f32)> = [0.0f32, 90.0, 45.0, -45.0].iter().take(layers).map(|d| (a0 + d).to_radians().sin_cos()).collect();
    let starts: Vec<f32> = (0..layers).map(|k| 0.3 + k as f32 * 0.6 / layers as f32).collect();
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let dark = 1.0 - luma(c).clamp(0.0, 1.0);
        let mut clear = 1.0f32;
        for (k, ((sn, cs), start)) in angles.iter().zip(&starts).enumerate() {
            let along = ax * cs + ay * sn;
            let mut across = -ax * sn + ay * cs;
            // A drawn line wavers a little along its length.
            let line = (across / sp).floor();
            across += wobble * sp * 0.35 * noise::value2(f64::from(along / (sp * 8.0)), f64::from(line) * 3.7, seed + k as u64);
            let d = ((across / sp).rem_euclid(1.0) - 0.5).abs() * sp;
            let half = weight * sp * 0.5 * smoothstep(*start, start + 0.3, dark);
            let cover = (half + 0.5 - d).clamp(0.0, 1.0) * smoothstep(0.0, 0.25, half);
            clear *= 1.0 - cover;
        }
        let col = lifted(c);
        let sheet = blend3(paper, [paper[0] * col[0], paper[1] * col[1], paper[2] * col[2]], tint * 0.8);
        let pen = blend3(ink, [c[0] * 0.55, c[1] * 0.55, c[2] * 0.55], tint * 0.5);
        let o = blend3(pen, sheet, clear);
        [o[0], o[1], o[2], c[3]]
    })
}

pub fn stipple(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let dot = ctx.px(p.num("dot")).max(0.8);
    let colour = p.text("style") == "color";
    let jitter = p.f("jitter");
    let contrast = p.f("contrast");
    let (ink, paper) = (p.color("ink"), p.color("paper"));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let cell = dot * 1.25;
    let c2 = *ctx;
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let tone = move |c: [f32; 4]| ((luma(c) - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let layers: &[u64] = if colour { &[0, 1] } else { &[0] };
        let mut cover = 0.0f32;
        let mut best = (-1.0f32, [0.0f32; 3], 0.0f32);
        for &layer in layers {
            // The second layer of colour dots sits half a cell over, filling the gaps.
            let shift = layer as f32 * cell * 0.5;
            let (gx, gy) = (((ax - shift) / cell).floor() as i64, ((ay - shift) / cell).floor() as i64);
            let s = seed.wrapping_add(layer * 0x51ed);
            for oy_ in -1..=1 {
                for ox_ in -1..=1 {
                    let (cx, cy) = (gx + ox_, gy + oy_);
                    let px = (cx as f32 + 0.5 + jitter * (noise::rand(cx, cy, s, 131) - 0.5)) * cell + shift;
                    let py = (cy as f32 + 0.5 + jitter * (noise::rand(cx, cy, s, 132) - 0.5)) * cell + shift;
                    let under = img.sample(px - ox, py - oy);
                    let dark = 1.0 - tone(under);
                    let z = noise::rand(cx, cy, s, 133);
                    let r = if colour {
                        dot * 0.5 * (0.9 + 0.35 * z)
                    } else {
                        if z >= smoothstep(0.06, 1.0, dark) {
                            continue;
                        }
                        dot * 0.5 * (0.6 + 0.7 * dark) * (0.85 + 0.3 * noise::rand(cx, cy, s, 134))
                    };
                    let d = (ax - px).hypot(ay - py);
                    let a = (r + 0.5 - d).clamp(0.0, 1.0);
                    if a <= 0.0 {
                        continue;
                    }
                    if colour {
                        if z > best.0 {
                            // Each dot is one vivid touch of the colour beneath it.
                            let lift = 1.0 + 0.12 * (noise::rand(cx, cy, s, 135) - 0.5);
                            let l = luma(under);
                            let vivid = [0, 1, 2].map(|i| ((l + (under[i] - l) * 1.35) * lift).clamp(0.0, 1.0));
                            best = (z, vivid, a);
                        }
                    } else {
                        cover = 1.0 - (1.0 - cover) * (1.0 - a);
                    }
                }
            }
        }
        let o = if colour {
            let ground = blend3(paper, [c[0], c[1], c[2]], 0.35);
            if best.0 >= 0.0 { blend3(ground, best.1, best.2) } else { ground }
        } else {
            blend3(paper, ink, cover)
        };
        [o[0], o[1], o[2], c[3]]
    })
}

/// 5×7 glyphs (one byte per row, top to bottom, bit 4 is the leftmost column), drawn for NeoSet.
/// The ramp runs from empty to dense: each glyph covers at least as much as the one before.
const RAMP: [[u8; 7]; 10] = [
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000], // space
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100], // .
    [0b00000, 0b00000, 0b00100, 0b00000, 0b00000, 0b00100, 0b00000], // :
    [0b00000, 0b00000, 0b00000, 0b01110, 0b00000, 0b00000, 0b00000], // -
    [0b00000, 0b00000, 0b01110, 0b00000, 0b01110, 0b00000, 0b00000], // =
    [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000], // +
    [0b00000, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0b00000], // *
    [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011], // %
    [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000], // #
    [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110], // @
];
const ZERO: [u8; 7] = [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110];
const ONE: [u8; 7] = [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110];

/// Whether glyph cell `(col, row)` of a 6×9 character box is inked.
#[inline]
fn glyph_bit(g: &[u8; 7], col: i32, row: i32) -> bool {
    // The 5×7 glyph sits in the box with a column of space on the right and a row above and below.
    let (c, r) = (col, row - 1);
    (0..5).contains(&c) && (0..7).contains(&r) && (g[r as usize] >> (4 - c)) & 1 == 1
}

pub fn ascii(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let cw = ctx.px(p.num("cell")).max(3.0);
    let ch = cw * 1.5;
    let unit = cw / 6.0;
    let charset = p.text("charset").to_owned();
    let palette = p.text("palette").to_owned();
    let contrast = p.f("contrast");
    let invert = p.flag("invert");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let ink_on_paper = palette == "ink";
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let (gx, gy) = ((ax / cw).floor(), (ay / ch).floor());
        // The cell's average colour, from a 4×4 grid of samples.
        let mut avg = [0.0f32; 3];
        for j in 0..4 {
            for i in 0..4 {
                let q = img.sample((gx + (i as f32 + 0.5) / 4.0) * cw - ox, (gy + (j as f32 + 0.5) / 4.0) * ch - oy);
                for k in 0..3 {
                    avg[k] += q[k] / 16.0;
                }
            }
        }
        let tone = ((luma([avg[0], avg[1], avg[2], 1.0]) - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
        // Light text on a dark screen draws bright areas densely; ink on paper draws dark ones.
        let mut level = if ink_on_paper { 1.0 - tone } else { tone };
        if invert {
            level = 1.0 - level;
        }
        let (cell_x, cell_y) = (gx as i64, gy as i64);
        let glyph: Option<&[u8; 7]> = match charset.as_str() {
            "blocks" => None,
            "binary" => Some(if noise::rand(cell_x, cell_y, seed, 141) < 0.5 { &ZERO } else { &ONE }),
            _ => Some(&RAMP[((level * 9.0).round() as usize).min(9)]),
        };
        let shade = (level * 4.0).round();
        // Coverage from 3×3 sub-samples of this pixel.
        let mut hits = 0u32;
        for sj in 0..3 {
            for si in 0..3 {
                let lx = ax - 0.5 + (si as f32 + 0.5) / 3.0 - gx * cw;
                let ly = ay - 0.5 + (sj as f32 + 0.5) / 3.0 - gy * ch;
                let (col, row) = ((lx / unit).floor() as i32, (ly / unit).floor() as i32);
                let on = match glyph {
                    Some(g) => glyph_bit(g, col, row),
                    None => {
                        // Shade blocks: an ordered 2×2 pattern fills the whole box.
                        let b = [0.0, 2.0, 3.0, 1.0][((row.rem_euclid(2)) * 2 + col.rem_euclid(2)) as usize];
                        b < shade
                    }
                };
                hits += u32::from(on);
            }
        }
        let cover = hits as f32 / 9.0;
        let brightness = if charset == "binary" { 0.2 + 0.8 * level } else { 1.0 };
        let (fg, bg) = match palette.as_str() {
            "mono" => ([0.92, 0.92, 0.9], [0.03, 0.03, 0.035]),
            "green" => ([0.35, 1.0, 0.5], [0.0, 0.05, 0.02]),
            "amber" => ([1.0, 0.72, 0.25], [0.06, 0.03, 0.0]),
            "ink" => ([0.07, 0.07, 0.09], [0.96, 0.95, 0.91]),
            _ => {
                let a = [avg[0], avg[1], avg[2], 1.0];
                (blend3([avg[0], avg[1], avg[2]], lifted(a), 0.6), [0.02, 0.02, 0.03])
            }
        };
        let fg = fg.map(|v| v * brightness);
        let o = blend3(bg, fg, cover);
        [o[0], o[1], o[2], c[3]]
    })
}

pub fn sketch(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let radius = ctx.px(p.num("radius")).max(0.5);
    let strength = p.f("strength");
    let strokes = p.f("strokes");
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let tint = p.f("color");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (w, h) = (img.width, img.height);
    let grey = luma_plane(img);
    // Colour dodge of the picture by its blurred negative: flat areas go white, edges stay dark.
    let mut soft: Vec<f32> = grey.iter().map(|g| 1.0 - g.clamp(0.0, 1.0)).collect();
    blur::blur_plane(&mut soft, w, h, radius);
    let sw = ctx.px(1.2).max(0.6);
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let i = y * w + x;
        let g = grey[i].clamp(0.0, 1.0);
        let dodge = (g / (1.0 - soft[i]).max(1e-3)).min(1.0);
        let mut v = (1.0 - (1.0 - dodge) * strength).clamp(0.0, 1.0);
        // Graphite shading: short strokes in one direction, heavier in the darker tones.
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let along = (ax * cs + ay * sn) / (sw * 10.0);
        let across = (-ax * sn + ay * cs) / sw;
        let n = 0.5 + 0.5 * noise::value2(f64::from(along), f64::from(across), seed);
        v *= 1.0 - strokes * 0.5 * crate::fast::pow(1.0 - g, 1.2) * n;
        let col = lifted(c);
        let o = blend3([v, v, v], [v * col[0], v * col[1], v * col[2]], tint);
        [o[0], o[1], o[2], c[3]]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_character_ramp_gets_denser() {
        let ink = |g: &[u8; 7]| g.iter().map(|r| r.count_ones()).sum::<u32>();
        assert!(RAMP.windows(2).all(|w| ink(&w[0]) <= ink(&w[1])));
        assert!(RAMP.iter().flatten().all(|r| *r < 32), "five columns");
    }
}
