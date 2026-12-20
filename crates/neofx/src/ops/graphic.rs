//! Graphic tools that turn a photograph into a designed picture: colour ramps with poster bands,
//! edge-preserving flattening, contour lines and layered paper.

use super::{luma_plane, map, map_xy};
use crate::blur;
use crate::color::{luma, mix, oklab_to_rgb, rgb_to_oklab, smoothstep};
use crate::image::{Ctx, Image};
use crate::noise;
use crate::par;
use neodag::Params;

/// A plane sampled between pixels, the edge repeated.
pub(super) fn plane_at(plane: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let (xf, yf) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
    let (x0, y0) = (xf.floor() as usize, yf.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (xf - x0 as f32, yf - y0 as f32);
    let top = mix(plane[y0 * w + x0], plane[y0 * w + x1], fx);
    let bottom = mix(plane[y1 * w + x0], plane[y1 * w + x1], fx);
    mix(top, bottom, fy)
}

/// The slope of a plane (central differences), in plane units per pixel.
pub(super) fn slope(plane: &[f32], w: usize, h: usize, x: usize, y: usize) -> (f32, f32) {
    let at = |x: usize, y: usize| plane[y * w + x];
    let (xl, xr) = (x.saturating_sub(1), (x + 1).min(w - 1));
    let (yu, yd) = (y.saturating_sub(1), (y + 1).min(h - 1));
    let gx = (at(xr, y) - at(xl, y)) / (xr - xl).max(1) as f32;
    let gy = (at(x, yd) - at(x, yu)) / (yd - yu).max(1) as f32;
    (gx, gy)
}

/// A smoothed luma plane.
pub(super) fn smooth_luma(img: &Image, sigma: f32) -> Vec<f32> {
    let mut l = luma_plane(img);
    if sigma > 0.3 {
        blur::blur_plane(&mut l, img.width, img.height, sigma);
    }
    l
}

/// The five colours of a ramp, mixed in Oklab, 256 entries.
fn ramp_lut(colours: [[f32; 3]; 5]) -> Vec<[f32; 3]> {
    let labs = colours.map(|c| rgb_to_oklab([c[0], c[1], c[2], 1.0]));
    (0..256)
        .map(|i| {
            let t = i as f32 / 255.0 * 4.0;
            let k = (t.floor() as usize).min(3);
            let f = t - k as f32;
            let (a, b) = (labs[k], labs[k + 1]);
            let o = oklab_to_rgb([mix(a[0], b[0], f), mix(a[1], b[1], f), mix(a[2], b[2], f)], 1.0);
            [o[0].clamp(0.0, 1.0), o[1].clamp(0.0, 1.0), o[2].clamp(0.0, 1.0)]
        })
        .collect()
}

fn lut_at(lut: &[[f32; 3]], t: f32) -> [f32; 3] {
    let x = t.clamp(0.0, 1.0) * 255.0;
    let i = (x as usize).min(254);
    let f = x - i as f32;
    let (a, b) = (lut[i], lut[i + 1]);
    [mix(a[0], b[0], f), mix(a[1], b[1], f), mix(a[2], b[2], f)]
}

/// Cuts a tone `t` (0..1) into `steps` flat bands, `soft` (0..1) of each band blending into the
/// next, and returns the band's position on the ramp (0..1).
fn banded(t: f32, steps: i64, soft: f32) -> f32 {
    if steps < 2 {
        return t.clamp(0.0, 1.0);
    }
    let n = steps as f32;
    let v = t.clamp(0.0, 1.0) * n;
    let k = v.floor().min(n - 1.0);
    let f = v - k;
    let q = if soft > 1e-3 && k < n - 1.0 { k + smoothstep(1.0 - soft, 1.0, f) } else { k };
    q / (n - 1.0)
}

pub fn ramp(img: &Image, p: &Params, _: &Ctx) -> Image {
    let lut = ramp_lut([p.color("c1"), p.color("c2"), p.color("c3"), p.color("c4"), p.color("c5")]);
    let steps = p.int("steps");
    let soft = p.f("softness").clamp(0.0, 1.0);
    let shift = p.f("shift");
    let g = (p.f("contrast") * 1.3).exp();
    map(img, move |c| {
        let x = (luma(c) + shift).clamp(0.0, 1.0);
        // An S-curve around the middle: positive contrast spreads the middle tones over the ramp.
        let t = if x < 0.5 { 0.5 * (2.0 * x).powf(g) } else { 1.0 - 0.5 * (2.0 * (1.0 - x)).powf(g) };
        let o = lut_at(&lut, banded(t, steps, soft));
        [o[0], o[1], o[2], c[3]]
    })
}

pub fn surface_blur(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let r = ctx.px(p.num("radius")).max(0.0);
    let tol = p.f("tolerance").max(0.005);
    if r < 0.75 || img.width == 0 || img.height == 0 {
        return img.clone();
    }
    // A bilateral filter on a sparse 9 × 9 grid of taps: neighbours count by distance and by how
    // close their colour is, so a surface becomes its average and an edge, a step larger than
    // `tolerance`, stays where it is. A second, finer round hides the grid of the first.
    //
    // A wide radius is smoothed on a reduced copy (cells of `k × k` pixels on the absolute grid, so
    // bands agree) and brought back to full size guided by the picture itself, which keeps edges
    // at full sharpness for a fraction of the work.
    let k = ((r / 4.0).round() as usize).clamp(1, 8);
    let low = if k == 1 { img.clone() } else { reduce(img, k, ctx) };
    let mut cur = low;
    let rk = r / k as f32;
    for step in [rk / 4.0, rk / 8.0] {
        cur = bilateral(&cur, step.max(0.5), tol);
    }
    if k == 1 { cur } else { joint_enlarge(img, &cur, k, ctx, tol) }
}

/// First absolute cell (of `k` pixels) that a buffer starting at `origin` touches.
fn cell0(origin: i64, k: usize) -> i64 {
    origin.div_euclid(k as i64)
}

/// The average of every `k × k` cell of the absolute grid that the buffer touches.
fn reduce(img: &Image, k: usize, ctx: &Ctx) -> Image {
    let (w, h) = (img.width as i64, img.height as i64);
    let ki = k as i64;
    let (gx0, gy0) = (cell0(ctx.origin[0], k), cell0(ctx.origin[1], k));
    let lw = ((ctx.origin[0] + w - 1).div_euclid(ki) - gx0 + 1) as usize;
    let lh = ((ctx.origin[1] + h - 1).div_euclid(ki) - gy0 + 1) as usize;
    let mut px = vec![[0.0f32; 4]; lw * lh];
    par::rows(&mut px, lw, |cy, row| {
        let y0 = ((gy0 + cy as i64) * ki - ctx.origin[1]).clamp(0, h);
        let y1 = ((gy0 + cy as i64 + 1) * ki - ctx.origin[1]).clamp(0, h);
        for (cx, o) in row.iter_mut().enumerate() {
            let x0 = ((gx0 + cx as i64) * ki - ctx.origin[0]).clamp(0, w);
            let x1 = ((gx0 + cx as i64 + 1) * ki - ctx.origin[0]).clamp(0, w);
            let mut acc = [0.0f32; 4];
            for yy in y0..y1 {
                for q in &img.data[(yy * w + x0) as usize..(yy * w + x1) as usize] {
                    for c in 0..4 {
                        acc[c] += q[c];
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)).max(1) as f32;
            *o = acc.map(|v| v / n);
        }
    });
    Image::from_pixels(lw, lh, px)
}

/// Enlarges a reduced copy back to `full`'s size: each pixel mixes the four nearest cells by
/// distance and by how close each cell's colour is to the pixel's own, so edges stay crisp.
fn joint_enlarge(full: &Image, low: &Image, k: usize, ctx: &Ctx, tol: f32) -> Image {
    let (gx0, gy0) = (cell0(ctx.origin[0], k), cell0(ctx.origin[1], k));
    let (lw, lh) = (low.width as i64, low.height as i64);
    let kf = k as f32;
    let inv = -0.5 / (tol * tol);
    let c2 = *ctx;
    map_xy(full, move |x, y, c| {
        let u = (c2.ax(x) as f32 + 0.5) / kf - 0.5 - gx0 as f32;
        let v = (c2.ay(y) as f32 + 0.5) / kf - 0.5 - gy0 as f32;
        let (i0, j0) = (u.floor(), v.floor());
        let (fx, fy) = (u - i0, v - j0);
        let mut acc = [0.0f32; 3];
        let mut wsum = 0.0f32;
        let mut nearest = ([0.0f32; 4], -1.0f32);
        for (dj, wy) in [(0i64, 1.0 - fy), (1, fy)] {
            for (di, wx) in [(0i64, 1.0 - fx), (1, fx)] {
                let ci = (i0 as i64 + di).clamp(0, lw - 1);
                let cj = (j0 as i64 + dj).clamp(0, lh - 1);
                let q = low.data[(cj * lw + ci) as usize];
                let d = ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2) + (q[2] - c[2]).powi(2)) / 3.0;
                let range = crate::fast::exp(d * inv);
                let wt = wx * wy * range;
                if range > nearest.1 {
                    nearest = (q, range);
                }
                acc[0] += q[0] * wt;
                acc[1] += q[1] * wt;
                acc[2] += q[2] * wt;
                wsum += wt;
            }
        }
        if wsum < 1e-4 {
            // No cell resembles the pixel (a thin line): keep the closest.
            let q = nearest.0;
            return [q[0], q[1], q[2], c[3]];
        }
        [acc[0] / wsum, acc[1] / wsum, acc[2] / wsum, c[3]]
    })
}

fn bilateral(img: &Image, step: f32, tol: f32) -> Image {
    const K: i32 = 4;
    let (w, h) = (img.width as isize, img.height as isize);
    let spatial: Vec<f32> = (-K..=K).flat_map(|j| (-K..=K).map(move |i| crate::fast::exp(-((i * i + j * j) as f32) / 8.0))).collect();
    let inv = -0.5 / (tol * tol);
    map_xy(img, |x, y, c| {
        let mut acc = [0.0f32; 3];
        let mut wsum = 0.0f32;
        let mut k = 0;
        for j in -K..=K {
            let yy = (y as isize + (j as f32 * step).round() as isize).clamp(0, h - 1);
            for i in -K..=K {
                let xx = (x as isize + (i as f32 * step).round() as isize).clamp(0, w - 1);
                let q = img.data[(yy * w + xx) as usize];
                let d = ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2) + (q[2] - c[2]).powi(2)) / 3.0;
                let wt = spatial[k] * crate::fast::exp(d * inv);
                acc[0] += q[0] * wt;
                acc[1] += q[1] * wt;
                acc[2] += q[2] * wt;
                wsum += wt;
                k += 1;
            }
        }
        let n = wsum.max(1e-6);
        [acc[0] / n, acc[1] / n, acc[2] / n, c[3]]
    })
}

pub fn contours(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let levels = p.int("levels").clamp(2, 64) as f32;
    let width = ctx.px(p.num("width")).max(0.2);
    let major = p.int("major").max(0);
    let fill = p.text("fill").to_owned();
    let lines = p.text("lines").to_owned();
    let (ink, paper) = (p.color("ink"), p.color("paper"));
    let l = smooth_luma(img, ctx.px(p.num("smooth")));
    map_xy(img, move |x, y, c| {
        let v = l[y * w + x] * levels;
        let (gx, gy) = slope(&l, w, h, x, y);
        // Level lines per pixel here; the distance to the nearest line follows from it.
        let g = (gx * gx + gy * gy).sqrt() * levels;
        let f = v - v.floor();
        let index = if f < 0.5 { v.floor() } else { v.floor() + 1.0 };
        let heavy = major > 0 && (index as i64).rem_euclid(major) == 0;
        let lw = if heavy { width * 2.0 } else { width };
        let dist = f.min(1.0 - f) / g.max(1e-6);
        let mut cover = 1.0 - smoothstep(0.5 * lw - 0.5, 0.5 * lw + 0.5, dist);
        // Where lines crowd closer than their own width they fade, so steep edges stay lines
        // instead of filling in.
        let spacing = 1.0 / g.max(1e-6);
        cover *= 0.35 + 0.65 * smoothstep(lw, 2.5 * lw, spacing);
        let base = match fill.as_str() {
            "picture" => [c[0], c[1], c[2]],
            "bands" => {
                let t = ((v.floor() + 0.5) / levels).clamp(0.0, 1.0);
                [t, t, t]
            }
            "dark" => [0.02, 0.02, 0.03],
            _ => paper,
        };
        let line = match lines.as_str() {
            // The picture's own colour, carried to full brightness: lit tubes.
            "picture" => {
                let m = c[0].max(c[1]).max(c[2]).max(0.05);
                let k = (0.35 + 0.65 * (index / levels).clamp(0.0, 1.0)) / m;
                [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)]
            }
            _ => ink,
        };
        [mix(base[0], line[0], cover), mix(base[1], line[1], cover), mix(base[2], line[2], cover), c[3]]
    })
}

/// Rebuilds the picture from the cells of a jittered grid (each pixel belongs to its nearest
/// site), each cell one colour: mosaic tiles with grout, glowing panes with dark leading, or
/// crystal facets that catch the light at their own angles.
pub fn cells(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let size = ctx.px(p.num("cell")).max(2.0);
    let jitter = p.f("jitter").clamp(0.0, 1.0);
    let line = ctx.px(p.num("line")).max(0.0);
    let lead = p.color("line_color");
    let relief = p.f("bevel").clamp(0.0, 1.0);
    let vivid = p.f("vivid").clamp(0.0, 1.0);
    let style = match p.text("style") {
        "glass" => 1,
        "facets" => 2,
        _ => 0,
    };
    let seed = p.int("seed") as u64 ^ ctx.seed;
    // Each cell takes the picture's colour around its site. Sites and their colours are worked
    // out once for every cell near the buffer.
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let c2 = *ctx;
    let spread = size * 0.22;
    // A pixel looks at the sites two cells around its own, and its site at two cells around that.
    const MARGIN: i64 = 4;
    let gx0 = (ctx.origin[0] as f32 / size).floor() as i64 - MARGIN;
    let gy0 = (ctx.origin[1] as f32 / size).floor() as i64 - MARGIN;
    let cols = (((ctx.origin[0] + img.width as i64) as f32 / size).floor() as i64 + MARGIN - gx0 + 1).max(1) as usize;
    let rows = (((ctx.origin[1] + img.height as i64) as f32 / size).floor() as i64 + MARGIN - gy0 + 1).max(1) as usize;
    let mut cells = Vec::with_capacity(cols * rows);
    for j in 0..rows as i64 {
        for i in 0..cols as i64 {
            let (gx, gy) = (gx0 + i, gy0 + j);
            let jx = (noise::rand(gx, gy, seed, 301) - 0.5) * jitter;
            let jy = (noise::rand(gx, gy, seed, 302) - 0.5) * jitter;
            let site = [(gx as f32 + 0.5 + jx) * size, (gy as f32 + 0.5 + jy) * size];
            // The average of nine samples around the site.
            let mut col = [0.0f32; 3];
            for dj in [-1.0f32, 0.0, 1.0] {
                for di in [-1.0f32, 0.0, 1.0] {
                    let q = img.sample(site[0] + di * spread - ox, site[1] + dj * spread - oy);
                    for (c, v) in col.iter_mut().zip(q) {
                        *c += v / 9.0;
                    }
                }
            }
            if vivid > 0.0 {
                let lab = rgb_to_oklab([col[0], col[1], col[2], 1.0]);
                let k = 1.0 + vivid * 1.2;
                let o = oklab_to_rgb([lab[0], lab[1] * k, lab[2] * k], 1.0);
                col = [o[0].clamp(0.0, 1.0), o[1].clamp(0.0, 1.0), o[2].clamp(0.0, 1.0)];
            }
            cells.push((site, col));
        }
    }
    // Light from the upper left.
    let light = [-std::f32::consts::FRAC_1_SQRT_2, -std::f32::consts::FRAC_1_SQRT_2];
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let (gx, gy) = ((ax / size).floor() as i64, (ay / size).floor() as i64);
        // The sites around the pixel; the nearest owns it.
        let at = |i: i64, j: i64| ((j - gy0) as usize * cols + (i - gx0) as usize).min(cells.len() - 1);
        let mut best = (f32::MAX, 0usize, (0i64, 0i64));
        for j in -2..=2 {
            for i in -2..=2 {
                let s = cells[at(gx + i, gy + j)].0;
                let d = (s[0] - ax) * (s[0] - ax) + (s[1] - ay) * (s[1] - ay);
                if d < best.0 {
                    best = (d, at(gx + i, gy + j), (gx + i, gy + j));
                }
            }
        }
        let (a, col) = cells[best.1];
        // Distance to the cell's border: the nearest bisector with any other site.
        let (mut edge, mut normal) = (f32::MAX, [0.0f32, 0.0]);
        for j in -2..=2 {
            for i in -2..=2 {
                let n = at(best.2.0 + i, best.2.1 + j);
                if n == best.1 {
                    continue;
                }
                let b = cells[n].0;
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                let (mx, my) = ((a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5);
                let d = -((ax - mx) * dx + (ay - my) * dy) / len;
                if d < edge {
                    edge = d;
                    normal = [dx / len, dy / len];
                }
            }
        }
        let (id_x, id_y) = best.2;
        let shade = match style {
            // Glass glows from the middle of each pane and darkens towards the leading; the
            // pane's own ripples catch the light.
            1 => {
                let inner = (edge / (size * 0.45)).clamp(0.0, 1.0);
                let ripple = noise::value2(f64::from(ax / (size * 0.35)), f64::from(ay / (size * 0.35)), seed ^ 0x51);
                1.0 + relief * (0.45 * inner - 0.3 + 0.12 * ripple)
            }
            // A facet is a plane tilted at its own angle: brightness runs across it.
            2 => {
                let t = noise::rand(id_x, id_y, seed, 303) * std::f32::consts::TAU;
                let (gs, gc) = t.sin_cos();
                let along = ((ax - a[0]) * gc + (ay - a[1]) * gs) / size;
                1.0 + relief * (0.9 * along + 0.25 * (noise::rand(id_x, id_y, seed, 304) - 0.5))
            }
            // A tile has a rounded edge: lit where it faces the light, shaded where it turns away.
            _ => {
                let band = (size * 0.16).max(1.0);
                let rim = 1.0 - (edge / band).clamp(0.0, 1.0);
                let facing = normal[0] * light[0] + normal[1] * light[1];
                1.0 + relief * rim * rim * 0.6 * facing
            }
        };
        let mut o = [col[0] * shade, col[1] * shade, col[2] * shade];
        if style == 1 {
            // Light through coloured glass: brighter panes take a soft glow.
            let g = relief * 0.15 * (edge / (size * 0.5)).clamp(0.0, 1.0);
            o = [o[0] + g * col[0], o[1] + g * col[1], o[2] + g * col[2]];
        }
        if line > 0.0 {
            let half = line * 0.5;
            let on = 1.0 - smoothstep(half - 0.6, half + 0.6, edge);
            // Leading and grout are slightly rounded too.
            let lit = if style == 1 { 1.0 + 0.5 * relief * (1.0 - (edge / half.max(0.5)).clamp(0.0, 1.0)) * 0.3 } else { 1.0 };
            for (v, l) in o.iter_mut().zip(lead) {
                *v = mix(*v, l * lit, on);
            }
        }
        [o[0].clamp(0.0, 1.0), o[1].clamp(0.0, 1.0), o[2].clamp(0.0, 1.0), c[3]]
    })
}

pub fn paper_cut(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let layers = p.int("layers").clamp(2, 12) as f32;
    let smooth = ctx.px(p.num("smooth"));
    let depth = ctx.px(p.num("depth")).max(0.0);
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let soft = p.f("softness").clamp(0.0, 1.0);
    let strength = p.f("shadow").clamp(0.0, 1.0);
    let tint = p.f("tint").clamp(0.0, 1.0);
    let (back, front) = (p.color("back"), p.color("front"));
    // The layer field: brightness, simplified into shapes, counted in layers.
    let level_plane: Vec<f32> = smooth_luma(img, smooth).iter().map(|v| (v * layers).clamp(0.0, layers - 1e-3)).collect();
    let level = &level_plane;
    let floor_at = move |x: f32, y: f32| plane_at(level, w, h, x, y).floor();
    // Where a higher layer lies between a pixel and the light, its shadow falls.
    const SAMPLES: usize = 12;
    let mut shade = vec![0.0f32; w * h];
    if depth > 0.5 && strength > 0.0 {
        par::rows(&mut shade, w, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let own = level[y * w + x].floor();
                let mut s = 0.0f32;
                for i in 0..SAMPLES {
                    let t = depth * (i as f32 + 0.5) / SAMPLES as f32;
                    let above = (floor_at(x as f32 - cs * t, y as f32 - sn * t) - own).clamp(0.0, 2.0);
                    // Higher layers throw longer shadows; each fades with distance.
                    s = s.max(above.min(1.0) * (1.0 - 0.55 * t / depth) * (0.8 + 0.2 * above));
                }
                *o = s;
            }
        });
        let sigma = soft * depth * 0.5;
        if sigma > 0.3 {
            blur::blur_plane(&mut shade, w, h, sigma);
        }
    }
    // The picture's colours, smoothed to wide patches, for tinted paper.
    let patches = if tint > 0.0 { Some(blur::gaussian(img, smooth.max(2.0))) } else { None };
    let rim = ctx.px(1.5).max(0.75);
    let (shade, patches) = (&shade, &patches);
    map_xy(img, move |x, y, c| {
        let v = level[y * w + x];
        let k = v.floor();
        let (gx, gy) = slope(level, w, h, x, y);
        let g = (gx * gx + gy * gy).sqrt();
        // A clean, anti-aliased cut where one layer meets the next.
        let up = if g > 1e-6 { (0.5 - (1.0 - (v - k)) / g).clamp(0.0, 1.0) } else { 0.0 };
        let colour = |k: f32| {
            let t = (k / (layers - 1.0)).clamp(0.0, 1.0);
            let mut col = [mix(back[0], front[0], t), mix(back[1], front[1], t), mix(back[2], front[2], t)];
            if let Some(pt) = patches {
                let q = pt.data[y * w + x];
                // The patch's hue and colourfulness at this layer's brightness.
                let (ql, cl) = (luma(q).max(0.04), luma([col[0], col[1], col[2], 1.0]));
                let s = (cl / ql).min(4.0);
                let tinted = [(q[0] * s).min(1.0), (q[1] * s).min(1.0), (q[2] * s).min(1.0)];
                col = [mix(col[0], tinted[0], tint), mix(col[1], tinted[1], tint), mix(col[2], tinted[2], tint)];
            }
            col
        };
        let (a, b) = (colour(k), colour((k + 1.0).min(layers - 1.0)));
        let mut o = [mix(a[0], b[0], up), mix(a[1], b[1], up), mix(a[2], b[2], up)];
        // The edge of a layer that faces the light catches it.
        let lit = (k - floor_at(x as f32 - cs * rim, y as f32 - sn * rim)).clamp(0.0, 1.0);
        let dark = 1.0 - strength * shade[y * w + x];
        for v in &mut o {
            *v = (*v * dark + 0.12 * lit * (1.0 - *v)).clamp(0.0, 1.0);
        }
        [o[0], o[1], o[2], c[3]]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::catalog;

    fn params(op: &str, set: &[(&str, neodag::Value)]) -> Params {
        let mut p = Params::defaults(&catalog().get(op).expect("op").params);
        for (k, v) in set {
            p.set(k, v.clone());
        }
        p
    }

    fn gradient(w: usize, h: usize) -> Image {
        let data = (0..w * h).map(|i| {
            let x = (i % w) as f32 / (w - 1) as f32;
            [x, x, x, 1.0]
        });
        Image::from_pixels(w, h, data.collect())
    }

    #[test]
    fn a_banded_ramp_has_as_many_flat_colours_as_bands() {
        use neodag::Value;
        let img = gradient(400, 4);
        let out = ramp(&img, &params("ramp", &[("steps", Value::Num(4.0)), ("softness", Value::Num(0.0))]), &Ctx::full(&img));
        let mut seen: Vec<[u8; 3]> = Vec::new();
        for q in &out.data[..400] {
            let k = [(q[0] * 255.0) as u8, (q[1] * 255.0) as u8, (q[2] * 255.0) as u8];
            if !seen.contains(&k) {
                seen.push(k);
            }
        }
        assert_eq!(seen.len(), 4, "{seen:?}");
        let smooth = ramp(&img, &params("ramp", &[("steps", Value::Num(0.0))]), &Ctx::full(&img));
        assert!(smooth.data[..400].windows(2).filter(|w| w[0] != w[1]).count() > 100, "without bands the ramp is continuous");
    }

    #[test]
    fn flattening_keeps_edges_and_smooths_texture() {
        use neodag::Value;
        // A hard edge between two noisy halves.
        let (w, h) = (80, 40);
        let data = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let n = if (x * 7 + y * 13) % 5 < 2 { 0.08 } else { -0.08 };
                let v = if x < w / 2 { 0.25 } else { 0.75 } + n;
                [v, v, v, 1.0]
            })
            .collect();
        let img = Image::from_pixels(w, h, data);
        let out =
            surface_blur(&img, &params("surface_blur", &[("radius", Value::Num(6.0)), ("tolerance", Value::Num(0.2))]), &Ctx::full(&img));
        let spread = |im: &Image, x0: usize| {
            let v: Vec<f32> = (10..30).flat_map(|y| (x0..x0 + 10).map(move |x| (y, x))).map(|(y, x)| im.data[y * w + x][0]).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            v.iter().map(|a| (a - m).abs()).sum::<f32>() / v.len() as f32
        };
        assert!(spread(&out, 10) < 0.3 * spread(&img, 10), "texture inside a surface is smoothed");
        let step = out.data[20 * w + w / 2 + 1][0] - out.data[20 * w + w / 2 - 2][0];
        assert!(step > 0.35, "the edge stays sharp: {step}");
    }

    #[test]
    fn contour_lines_follow_tone_and_leave_flat_areas_alone() {
        use neodag::Value;
        let img = gradient(400, 20);
        let p = params("contours", &[("levels", Value::Num(10.0)), ("smooth", Value::Num(0.0)), ("fill", Value::Text("paper".into()))]);
        let out = contours(&img, &p, &Ctx::full(&img));
        let row: Vec<f32> = out.data[10 * 400..11 * 400].iter().map(|q| q[0]).collect();
        let dark = row.windows(2).filter(|w| w[0] > 0.5 && w[1] <= 0.5).count();
        assert!((8..=11).contains(&dark), "about one line per level: {dark}");
        let flat = Image::filled(50, 50, [0.43, 0.43, 0.43, 1.0]);
        let o = contours(&flat, &p, &Ctx::full(&flat));
        assert!(o.data.iter().all(|q| q[0] > 0.8), "no slope, no lines");
    }

    #[test]
    fn a_paper_cut_has_flat_layers_and_shadows_below_higher_ones() {
        use neodag::Value;
        // A bright disc on a dark ground: two layers.
        let (w, h) = (120, 120);
        let data = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 - 60.0, (i / w) as f32 - 60.0);
                let v = if (x * x + y * y).sqrt() < 30.0 { 0.9 } else { 0.1 };
                [v, v, v, 1.0]
            })
            .collect();
        let img = Image::from_pixels(w, h, data);
        let p = params(
            "paper_cut",
            &[
                ("layers", Value::Num(2.0)),
                ("smooth", Value::Num(0.0)),
                ("depth", Value::Num(10.0)),
                ("angle", Value::Num(0.0)),
                ("tint", Value::Num(0.0)),
            ],
        );
        let out = paper_cut(&img, &p, &Ctx::full(&img));
        // Light from the left: the shadow falls on the ground to the right of the disc.
        let right = out.data[60 * w + 95][0];
        let left = out.data[60 * w + 25][0];
        assert!(right < 0.8 * left, "shadow beside the disc, away from the light: {right} vs {left}");
        let far = out.data[5 * w + 5][0];
        assert!((far - left).abs() < 0.02, "open ground is one flat colour");
    }
}
