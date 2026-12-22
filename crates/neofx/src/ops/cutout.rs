//! Cut-out kernels: what happens around the subject's outline. Stickers, torn paper, drawn lines,
//! light, ripples, repeats and shadows.
//!
//! They read the subject that travels with the picture ([`crate::Image::subject`]); a picture
//! without one, or one that is all subject, comes back unchanged.

use std::sync::Arc;

use super::trace::{Ink, contours};
use crate::blur::blur_plane;
use crate::color::{hue_delta, lch_to_oklab, luma, mix, oklab_to_lch, oklab_to_rgb, rgb_to_oklab, smoothstep, to_linear, to_srgb};
use crate::image::{Ctx, Image};
use crate::matte::{Matte, bilinear, subject_colors};
use crate::{noise, par};
use neodag::Params;

/// A colour.
pub(super) type Rgb = [f32; 3];

/// The subject ready to be worked on.
pub(super) struct Cut {
    pub w: usize,
    pub h: usize,
    pub matte: Arc<Matte>,
}

impl Cut {
    /// The picture's subject, if it has one with an outline.
    pub fn of(img: &Image) -> Option<Self> {
        let m = img.subject.as_ref()?;
        (m.width == img.width && m.height == img.height && !m.is_flat()).then(|| Self { w: img.width, h: img.height, matte: m.clone() })
    }

    /// The subject's own colours, without the background mixed into its soft edges.
    pub fn colors(&self, img: &Image) -> Vec<[f32; 4]> {
        subject_colors(&img.data, &self.matte, (self.w.min(self.h) as f32 * 0.02).max(3.0))
    }

    /// The matte that outlines follow: small holes closed and specks dropped, because nobody cuts
    /// a sticker around those.
    pub fn outline(&self) -> Matte {
        tidy(&self.matte)
    }
}

/// Closes holes smaller than a fiftieth of the subject and drops loose bits smaller than a
/// two-hundredth.
pub(super) fn tidy(m: &Matte) -> Matte {
    let (w, h) = (m.width, m.height);
    let total = m.data.iter().filter(|a| **a >= 0.5).count();
    let mut data = m.data.clone();
    let mut seen = vec![false; w * h];
    let mut stack = Vec::new();
    let mut region = Vec::new();
    for start in 0..w * h {
        if seen[start] {
            continue;
        }
        let inside = m.data[start] >= 0.5;
        let mut edge = false;
        region.clear();
        stack.push(start);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            region.push(i);
            let (x, y) = (i % w, i / w);
            edge |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            let mut visit = |j: usize| {
                if !seen[j] && (m.data[j] >= 0.5) == inside {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        let small = if inside { region.len() * 200 < total } else { !edge && region.len() * 50 < total };
        if small {
            region.iter().for_each(|i| data[*i] = if inside { 0.0 } else { 1.0 });
        }
    }
    Matte::new(w, h, data)
}

/// Lays colour `c` over a pixel with coverage `a`; what is covered becomes opaque.
#[inline]
pub(super) fn over(below: [f32; 4], c: Rgb, a: f32) -> [f32; 4] {
    let a = a.clamp(0.0, 1.0);
    let alpha = a + below[3] * (1.0 - a);
    if alpha <= 1e-6 {
        return below;
    }
    let f = |i: usize| (c[i] * a + below[i] * below[3] * (1.0 - a)) / alpha;
    [f(0), f(1), f(2), alpha]
}

/// Adds light (in linear light, rolling off towards white).
#[inline]
pub(super) fn lit(p: [f32; 4], c: Rgb, amount: f32) -> [f32; 4] {
    if amount <= 0.0 {
        return p;
    }
    let f = |i: usize| {
        let (a, b) = (to_linear(p[i]), to_linear(c[i]) * amount);
        // A screen blend: light on white stays white.
        to_srgb(a + b * (1.0 - a.min(1.0)).max(0.0))
    };
    [f(0), f(1), f(2), p[3]]
}

/// Mixes two colours evenly for the eye.
pub(super) fn between(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let (x, y) = (rgb_to_oklab([a[0], a[1], a[2], 1.0]), rgb_to_oklab([b[0], b[1], b[2], 1.0]));
    let c = oklab_to_rgb([mix(x[0], y[0], t), mix(x[1], y[1], t), mix(x[2], y[2], t)], 1.0);
    [c[0], c[1], c[2]]
}

/// Coverage of a pixel whose centre is `d` pixels outside an edge.
#[inline]
pub(super) fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// Whether to put a plain page around the cut-out.
fn page(p: &Params) -> bool {
    p.text("around") == "colour"
}

/// Turns `colors` around the colour wheel so the first one suits the subject, keeping how they
/// relate to each other, their lightness and their strength.
pub(super) fn matched(img: &Image, p: &Params, colors: &mut [Rgb]) {
    let turn = match p.text("harmony") {
        "opposite" => 180.0,
        "matching" => 0.0,
        "neighbour" => 40.0,
        "triad" => 120.0,
        _ => return,
    };
    let Some(hue) = main_hue(img) else { return };
    let lch = |c: &Rgb| oklab_to_lch(rgb_to_oklab([c[0], c[1], c[2], 1.0]));
    let Some(first) = colors.iter().map(lch).find(|c| c[1] > 0.03) else { return };
    let by = hue_delta(first[2], hue + turn);
    for c in colors {
        let mut v = lch(c);
        v[2] = (v[2] + by).rem_euclid(360.0);
        let o = oklab_to_rgb(lch_to_oklab(v), 1.0);
        *c = [o[0], o[1], o[2]];
    }
}

/// The hue most of the subject's colour has; `None` for a subject without colour.
fn main_hue(img: &Image) -> Option<f32> {
    const BINS: usize = 36;
    let m = img.subject.as_ref()?;
    let mut sum = [0.0f32; BINS];
    let step = (img.data.len() / 40_000).max(1);
    let mut seen = 0.0f32;
    for (p, a) in img.data.iter().zip(&m.data).step_by(step) {
        if *a > 0.5 {
            let c = oklab_to_lch(rgb_to_oklab(*p));
            seen += 1.0;
            // Strong colours speak louder: a red scarf decides over a grey coat.
            sum[(c[2] / 360.0 * BINS as f32) as usize % BINS] += c[1] * c[1];
        }
    }
    let near = |i: usize| sum[i] + 0.7 * (sum[(i + 1) % BINS] + sum[(i + BINS - 1) % BINS]);
    let best = (0..BINS).max_by(|a, b| near(*a).total_cmp(&near(*b)))?;
    if sum.iter().sum::<f32>() < seen.max(1.0) * 0.0004 {
        return None;
    }
    let (l, c, r) = (sum[(best + BINS - 1) % BINS], sum[best], sum[(best + 1) % BINS]);
    let shift = (r - l) / (l + c + r).max(1e-9);
    Some(((best as f32 + 0.5 + shift) * 360.0 / BINS as f32).rem_euclid(360.0))
}

/// A soft shadow of `shape`, moved by `(dx, dy)` and blurred.
pub(super) fn shadow_of(shape: &[f32], w: usize, h: usize, dx: f32, dy: f32, blur: f32) -> Vec<f32> {
    let mut s = par::build(w, h, 0.0f32, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (sx, sy) = (x as f32 + 0.5 - dx, y as f32 + 0.5 - dy);
            // What the frame cuts off goes on beyond it, so no light seam shows along the frame.
            *o = bilinear(shape, w, h, sx, sy);
        }
    });
    blur_plane(&mut s, w, h, blur);
    s
}

pub fn sticker(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let (width, line) = (ctx.px(p.num("width")), ctx.px(p.num("line")));
    let mut colors = [p.color("paper"), p.color("color"), p.color("line_color")];
    let plain = page(p);
    if plain {
        // The page suits the subject; the border keeps its own colour.
        matched(img, p, &mut colors[..1]);
    }
    let [paper, border, second] = colors;
    let outline = cut.outline();
    let d = outline.smooth_distance(ctx.px(p.num("smooth")));
    let raw = outline.distance();
    // A smoothed outline may cut a corner of the subject; the border always leaves a sliver there.
    let sliver = (width * 0.35).min(ctx.px(4.0));
    let edge: Vec<f32> = d.iter().zip(raw.iter()).map(|(s, r)| (s - width).min(r - sliver)).collect();
    let whole: Vec<f32> = edge.iter().map(|d| cover(d - line)).collect();
    let lift = ctx.px(p.num("lift"));
    let dark = p.f("shadow");
    let shadow = (dark > 0.0).then(|| {
        (shadow_of(&whole, w, h, lift * 0.45, lift * 0.8, lift * 0.6 + 0.4), shadow_of(&whole, w, h, 0.0, lift * 0.12, lift * 0.12 + 0.4))
    });
    let gloss = p.f("gloss");
    let own = cut.colors(img);
    let unit = ctx.scale.max(1e-4);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let mut c = if plain { over([0.0; 4], paper, 1.0) } else { img.data[i] };
            if let Some((far, near)) = &shadow {
                c = over(c, [0.02, 0.02, 0.05], (far[i] * 0.75 + near[i] * 0.35) * dark * if c[3] > 0.0 { 1.0 } else { 0.9 });
            }
            c = over(c, second, if line > 0.0 { whole[i] } else { 0.0 });
            let e = cover(edge[i]);
            c = over(c, border, e);
            let a = cut.matte.data[i];
            let f = own[i];
            c = over(c, [f[0], f[1], f[2]], a * f[3]);
            if gloss > 0.0 && whole[i] > 0.0 {
                // Light catches the sticker in broad diagonal bands and along its raised rim.
                let t = (x as f32 + y as f32 * 0.6) / unit;
                let wave = noise::value2(f64::from(t) / 210.0, 0.0, 7) * 0.5 + 0.5;
                let band = smoothstep(0.6, 0.66, wave) * (0.35 + 0.65 * smoothstep(0.6, 0.95, wave));
                let rim = (-((edge[i] + width * 0.5) / (width * 0.35).max(1.0)).powi(2)).exp() * 0.25;
                c = lit(c, [1.0, 1.0, 1.0], gloss * (band * 0.2 + rim) * whole[i]);
            }
            *o = c;
        }
    });
    img.with_data(data)
}

pub fn torn_edge(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let (margin, rim) = (ctx.px(p.num("margin")), ctx.px(p.num("rim")));
    let rough = p.f("roughness");
    let detail = p.f("detail").max(2.0);
    let fibre = p.color("color");
    let mut pages = [p.color("paper")];
    let plain = page(p);
    matched(img, p, &mut pages);
    let seed = p.int("seed") as u64 ^ ctx.seed;
    // Paper tears in broad curves, not around every hair.
    let d = cut.outline().smooth_distance((margin * 0.9).max(ctx.px(f64::from(detail) * 0.35)));
    let unit = ctx.scale.max(1e-4);
    let look = |x: usize, y: usize| (f64::from((x as f32 + 0.5) / unit), f64::from((y as f32 + 0.5) / unit));
    let scale = f64::from(detail);
    let swing = rough * (ctx.px(6.0) + margin.abs() * 0.55);
    // Two edges, each with its own course: the printed layer, and the paper's white core beyond it.
    let edges = par::build(w, h, [0.0f32; 3], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let (lx, ly) = look(x, y);
            let big = noise::fbm(lx / scale, ly / scale, 3, seed);
            let small = noise::fbm(lx / 7.0, ly / 7.0, 3, seed ^ 0x51);
            let print = d[i] - margin - big * swing - small * ctx.px(2.6) * (0.3 + rough);
            let wide = noise::fbm(lx / (scale * 0.55) + 40.0, ly / (scale * 0.55), 3, seed ^ 0xa7);
            // The core shows a lot in some places and hardly at all in others.
            let core = rim * (0.12 + (0.62 + wide * 0.95).max(0.0));
            let fuzz = noise::fbm(lx / 2.6, ly / 2.6, 2, seed ^ 0xc3) * ctx.px(2.2) * (0.4 + rough);
            *o = [print, print - core - fuzz, core];
        }
    });
    // Crumbs that the noise tears off altogether do not stay in the air.
    let sheet = tidy(&Matte::new(w, h, edges.iter().map(|e| cover(e[1] / 1.3)).collect())).data;
    let dark = p.f("shadow");
    let shadow = (dark > 0.0).then(|| {
        (
            shadow_of(&sheet, w, h, ctx.px(5.0), ctx.px(11.0), ctx.px(9.0) + 0.4),
            shadow_of(&sheet, w, h, ctx.px(1.0), ctx.px(2.0), ctx.px(1.6) + 0.4),
        )
    });
    let own = cut.colors(img);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let mut c = if plain { over([0.0; 4], pages[0], 1.0) } else { img.data[i] };
            if let Some((far, near)) = &shadow {
                c = over(c, [0.05, 0.03, 0.03], (far[i] * 0.7 + near[i] * 0.4) * dark);
            }
            let [print, _, core] = edges[i];
            let (lx, ly) = look(x, y);
            // Fibres: fine streaks and a soft shade where the core dips under the print.
            let grain = noise::fbm(lx / 3.2, ly / 1.7, 3, seed ^ 0x1d) * 0.055 + noise::value2(lx / 1.1, ly / 1.1, seed ^ 0x2e) * 0.02;
            let dip = (-(print.max(0.0) / ctx.px(3.5).max(0.7))).exp() * 0.1 * smoothstep(0.0, ctx.px(2.0).max(0.5), core);
            let white = fibre.map(|v| (v + grain - dip).clamp(0.0, 1.0));
            c = over(c, white, sheet[i]);
            // Inside the tear the photo stays as it was, background and all.
            let q = img.data[i];
            c = over(c, [q[0], q[1], q[2]], cover(print) * q[3]);
            // Hair that sticks out beyond the tear is torn off with the paper, except where the
            // margin is so tight that the subject itself is the edge.
            if margin <= 0.0 {
                let f = own[i];
                c = over(c, [f[0], f[1], f[2]], cut.matte.data[i] * cover(print) * f[3]);
            }
            *o = c;
        }
    });
    img.with_data(data)
}

pub fn doodle(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let unit = ctx.scale.max(1e-4);
    let (gap, radius) = (ctx.px(p.num("gap")), (ctx.px(p.num("width")) * 0.5).max(0.35));
    let (size, spacing) = (ctx.px(p.num("size")).max(1.0), ctx.px(p.num("spacing")).max(2.0));
    let wobble = p.f("wobble");
    let lines = p.int("lines").clamp(1, 6);
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let mut colors = [p.color("color"), p.color("color2")];
    matched(img, p, &mut colors);
    let style = p.text("style");
    let round = ctx.px(if style == "outline" { 10.0 } else { 26.0 });
    let field = cut.outline().smooth_distance(round);
    let shortest = ctx.px(90.0);
    let mut ink = [Ink::new(w, h), Ink::new(w, h)];
    // Slow noise along a line, in lengths of the look: a hand drifts, it does not tremble.
    let drift = |s: f32, over: f32, stream: u64| noise::fbm(f64::from(s / unit / over), 0.37 * stream as f64, 2, seed ^ (stream * 0x9e37));
    let roll = |k: i64, n: i64, stream: u64| noise::rand(k, n, seed, 200 + stream);
    let step = (2.2 * unit).max(1.0);
    // The path turned right points away from the subject.
    let place = |path: &super::trace::Path, s: f32, off: f32| -> [f32; 2] {
        let (q, d) = (path.at(s), path.direction(s, ctx.px(9.0)));
        [q[0] - d[1] * off, q[1] + d[0] * off]
    };
    match style {
        "outline" => {
            for n in 0..lines {
                let level = gap + n as f32 * spacing * 0.42;
                for (k, path) in contours(&field, w, h, level, shortest).iter().enumerate() {
                    let stream = 1 + n as u64 * 17 + k as u64;
                    let len = path.length();
                    // A closed line overshoots its start, as a hand does.
                    let end = if path.closed { len + (0.02 + 0.05 * wobble) * len.min(ctx.px(900.0)) } else { len };
                    let phase = if path.closed { roll(k as i64, n, 1) * len } else { 0.0 };
                    let count = (end / step).ceil() as usize;
                    let pts: Vec<[f32; 3]> = (0..=count)
                        .map(|i| {
                            let s = i as f32 * step;
                            let off = wobble * ctx.px(20.0) * drift(s, 150.0, stream) + wobble * ctx.px(2.5) * drift(s, 24.0, stream + 5);
                            let q = place(path, s + phase, off);
                            let press = 0.82 + 0.45 * drift(s, 130.0, stream + 9);
                            let tail = (s.min(end - s) / ctx.px(28.0)).clamp(0.0, 1.0).sqrt();
                            [q[0], q[1], radius * press.clamp(0.35, 1.3) * (0.25 + 0.75 * tail)]
                        })
                        .collect();
                    ink[(n % 2) as usize].stroke(&pts);
                }
            }
        }
        "rays" => {
            for n in 0..lines {
                let level = gap + n as f32 * size * 1.35;
                for (k, path) in contours(&field, w, h, level, shortest).iter().enumerate() {
                    let count = (path.length() / spacing).round().max(1.0) as i64;
                    let pitch = path.length() / count as f32;
                    for i in 0..count {
                        let j = i + n * 1000 + k as i64 * 100_000;
                        let s = (i as f32 + 0.5 * (n % 2) as f32 + wobble * 0.5 * (roll(j, 0, 2) - 0.5)) * pitch;
                        let long = size * (if i % 2 == 0 { 1.0 } else { 0.62 }) * (1.0 - wobble * 0.45 * roll(j, 1, 3));
                        let lean = wobble * 0.35 * (roll(j, 2, 4) - 0.5) * long;
                        let bend = wobble * 0.12 * (roll(j, 3, 5) - 0.5) * long;
                        let (a, b) = (place(path, s, 0.0), place(path, s + lean, long));
                        let m = [(a[0] + b[0]) * 0.5 + bend, (a[1] + b[1]) * 0.5 + bend];
                        ink[(i % 2) as usize].stroke(&[
                            [a[0], a[1], radius * 1.1],
                            [m[0], m[1], radius * 0.95],
                            [b[0], b[1], radius * 0.45],
                        ]);
                    }
                }
            }
        }
        "loops" => {
            for n in 0..lines {
                let r = size * 0.5;
                let level = gap + r + n as f32 * size * 0.8;
                for (k, path) in contours(&field, w, h, level, shortest).iter().enumerate() {
                    let turns = (path.length() / spacing).round().max(1.0);
                    let count = (turns * 22.0) as usize;
                    let stream = 31 + n as u64 * 7 + k as u64;
                    let pts: Vec<[f32; 3]> = (0..=count)
                        .map(|i| {
                            let t = i as f32 / count as f32;
                            let s = t * path.length();
                            let a = t * turns * std::f32::consts::TAU;
                            let grow = 1.0 + wobble * 0.7 * drift(s, 60.0, stream);
                            let q = place(
                                path,
                                s + r * grow * a.sin() + wobble * spacing * 0.3 * drift(s, 45.0, stream + 2),
                                -r * grow * a.cos(),
                            );
                            [q[0], q[1], radius * (0.9 + 0.25 * a.cos())]
                        })
                        .collect();
                    ink[(n % 2) as usize].stroke(&pts);
                }
            }
        }
        "zigzag" => {
            for n in 0..lines {
                let level = gap + n as f32 * size * 0.75;
                for (k, path) in contours(&field, w, h, level, shortest).iter().enumerate() {
                    let count = ((path.length() / (spacing * 0.5)).round() as i64).max(2) / 2 * 2;
                    let pitch = path.length() / count as f32;
                    let pts: Vec<[f32; 3]> = (0..=count)
                        .map(|i| {
                            let j = if path.closed { i % count } else { i } + n * 1000 + k as i64 * 100_000;
                            let s = (i as f32 + wobble * 0.5 * (roll(j, 4, 6) - 0.5)) * pitch;
                            let off = if i % 2 == 0 { 0.0 } else { size } + wobble * size * 0.4 * (roll(j, 5, 7) - 0.5);
                            let q = place(path, s, off);
                            [q[0], q[1], radius]
                        })
                        .collect();
                    ink[(n % 2) as usize].stroke(&pts);
                }
            }
        }
        "dashes" => {
            for n in 0..lines {
                let level = gap + n as f32 * spacing;
                for (k, path) in contours(&field, w, h, level, shortest).iter().enumerate() {
                    let count = (path.length() / (size + spacing)).round().max(1.0) as i64;
                    let pitch = path.length() / count as f32;
                    for i in 0..count {
                        let j = i + n * 1000 + k as i64 * 100_000;
                        let s0 = (i as f32 + 0.5 * (n % 2) as f32) * pitch + wobble * spacing * 0.5 * (roll(j, 6, 8) - 0.5);
                        let long = size * (1.0 - wobble * 0.5 * roll(j, 7, 9));
                        let steps = (long / step).ceil().max(1.0) as usize;
                        let pts: Vec<[f32; 3]> = (0..=steps)
                            .map(|t| {
                                let s = s0 + long * t as f32 / steps as f32;
                                let q = place(path, s, wobble * ctx.px(5.0) * drift(s, 60.0, 51 + n as u64));
                                [q[0], q[1], radius]
                            })
                            .collect();
                        ink[((i + n) % 2) as usize].stroke(&pts);
                    }
                }
            }
        }
        _ => {
            // Sparkles: four-pointed stars, crosses and dots strewn along the outline.
            for n in 0..lines {
                let level = gap + (n as f32 + 0.5) * size * 0.9;
                for (k, path) in contours(&field, w, h, level, shortest).iter().enumerate() {
                    let count = (path.length() / (spacing * 1.6)).round().max(1.0) as i64;
                    let pitch = path.length() / count as f32;
                    for i in 0..count {
                        let j = i + n * 1000 + k as i64 * 100_000;
                        let s = (i as f32 + 0.9 * (roll(j, 8, 10) - 0.5)) * pitch;
                        let q = place(path, s, size * (0.3 + wobble) * (roll(j, 9, 11) - 0.5));
                        let kind = roll(j, 10, 12);
                        let r = size * 0.5 * (0.25 + 0.75 * roll(j, 11, 13).powi(2));
                        let which = &mut ink[usize::from(roll(j, 12, 14) > 0.6)];
                        if kind < 0.62 {
                            // Arms that narrow towards their points: |x|^½ + |y|^½ < r^½.
                            let long = r * 1.45;
                            which.shape(q[0], q[1], long, |x, y| {
                                let (ax, ay) = ((x - q[0]).abs() / r, (y - q[1]).abs() / long);
                                let f = ax.sqrt() + ay.sqrt();
                                // Distance to first order: the value over its slope.
                                let slope = (0.25 / (ax.max(2e-3) * r * r) + 0.25 / (ay.max(2e-3) * long * long)).sqrt();
                                ((f - 1.0) / slope.max(1e-3)).max(-1.0)
                            });
                        } else if kind < 0.82 {
                            let r = r * 0.7;
                            which.stroke(&[[q[0] - r, q[1], radius * 0.8], [q[0] + r, q[1], radius * 0.8]]);
                            which.stroke(&[[q[0], q[1] - r, radius * 0.8], [q[0], q[1] + r, radius * 0.8]]);
                        } else {
                            let r = (r * 0.3).max(radius);
                            which.shape(q[0], q[1], r, |x, y| (x - q[0]).hypot(y - q[1]) - r);
                        }
                    }
                }
            }
        }
    }
    let chalk = p.f("chalk");
    let front = p.flag("front");
    let own = cut.colors(img);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let mut c = img.data[i];
            let marks = [ink[0].cover[i], ink[1].cover[i]];
            if marks[0] + marks[1] <= 0.0 {
                *o = c;
                continue;
            }
            // Chalk skips the hollows of the paper.
            let (lx, ly) = (f64::from((x as f32 + 0.5) / unit), f64::from((y as f32 + 0.5) / unit));
            let tooth = noise::fbm(lx / 2.4, ly / 2.4, 2, seed ^ 0x77) * 0.5 + 0.5;
            let hold = 1.0 - chalk * smoothstep(0.62 - chalk * 0.35, 0.75, tooth);
            for (m, col) in marks.iter().zip(&colors) {
                c = over(c, *col, m * hold);
            }
            if !front {
                let f = own[i];
                c = over(c, [f[0], f[1], f[2]], cut.matte.data[i] * f[3]);
            }
            *o = c;
        }
    });
    img.with_data(data)
}

pub fn glow_behind(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let size = ctx.px(p.num("size")).max(1.0);
    let strength = p.f("strength");
    let mut colors = [p.color("color"), p.color("color2")];
    matched(img, p, &mut colors);
    let neon = ctx.px(p.num("neon"));
    let (dim, wrap) = (p.f("dim"), p.f("wrap"));
    let outline = cut.outline();
    let d = outline.smooth_distance(ctx.px(p.num("smooth")));
    let own = cut.colors(img);
    // Light that has gone a long way is softer than the outline it came from.
    let far = outline.smooth_distance((size * 0.6).max(ctx.px(p.num("smooth"))));
    let tube = neon * 1.4 + ctx.px(5.0);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let q = img.data[i];
            let shade = 1.0 - dim * 0.92;
            let mut c = [0, 1, 2].map(|k| to_srgb(to_linear(q[k]) * shade));
            let mut c4 = [c[0], c[1], c[2], q[3]];
            let near = d[i].max(0.0);
            let wide = far[i].max(0.0);
            let a = (-(near / (size * 0.22))).exp() * 0.75 + (-(wide / (size * 0.6))).exp() * 0.5;
            let b = (-(wide / size).powi(2) * 0.6).exp() * 0.55;
            let mixd = smoothstep(size * 0.15, size * 1.1, wide);
            c4 = lit(c4, between(colors[0], colors[1], mixd), strength * (a + b));
            if neon > 0.0 {
                let e = (d[i] - tube).abs() - neon * 0.5;
                c4 = lit(c4, colors[0], strength * 1.4 * (-(e.max(0.0) / (neon * 1.6 + 1.0))).exp());
                let core = between(colors[0], [1.0, 1.0, 1.0], 0.82);
                c4 = over(c4, core, cover(e) * strength.min(1.0));
            }
            c = [c4[0], c4[1], c4[2]];
            let f = own[i];
            let mut s = [f[0], f[1], f[2], 1.0];
            if wrap > 0.0 {
                let depth = (-d[i]).max(0.0);
                let l = 0.35 + 0.9 * luma(f);
                s = lit(
                    s,
                    colors[0],
                    wrap * strength * l * (1.1 * (-(depth / (size * 0.1).max(1.0))).exp() + 0.35 * (-(depth / (size * 0.4))).exp()),
                );
            }
            *o = over([c[0], c[1], c[2], c4[3]], [s[0], s[1], s[2]], cut.matte.data[i] * f[3]);
        }
    });
    img.with_data(data)
}

pub fn contour_rings(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let n = p.int("rings").clamp(1, 30) as usize;
    let growth = p.f("growth");
    let mut colors = [p.color("color"), p.color("color2"), p.color("color3")];
    matched(img, p, &mut colors);
    let alternate = p.text("order") == "alternate";
    let shade = p.f("shadow");
    let fill = p.flag("fill");
    // Where each band ends, and its colour.
    let mut ends = Vec::with_capacity(n);
    let mut width = ctx.px(p.num("width"));
    let mut at = 0.0f32;
    for k in 0..n {
        at += width;
        width *= growth;
        let c = if alternate {
            colors[k % 3]
        } else {
            let t = if n > 1 { k as f32 / (n - 1) as f32 * 2.0 } else { 0.0 };
            if t < 1.0 { between(colors[0], colors[1], t) } else { between(colors[1], colors[2], t - 1.0) }
        };
        ends.push((at, c));
    }
    let outline = cut.outline();
    let smooth = ctx.px(p.num("smooth"));
    let (near, far) = (outline.smooth_distance(smooth * 0.5), outline.smooth_distance(smooth * 2.0));
    let raw = outline.distance();
    let own = cut.colors(img);
    let reach = at.max(1.0);
    let soft = ctx.px(9.0).max(0.8);
    let last = ends.last().map_or(colors[2], |e| e.1);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            // Bands follow the outline closely at first and get rounder as they spread.
            let t = smoothstep(0.0, reach.min(ctx.px(260.0)), raw[i]);
            let d = mix(near[i], far[i], t).min(raw[i] + smooth);
            let mut c = if fill { over([0.0; 4], last, 1.0) } else { img.data[i] };
            // From the outermost band inwards, each sheet lies on the ones outside it.
            for (k, (end, col)) in ends.iter().enumerate().rev() {
                if shade > 0.0 && (fill || k + 1 < n) {
                    // The sheet's shadow on what lies below it.
                    let s = (-((d - end).max(0.0) / soft)).exp();
                    c = over(c, [0.02, 0.01, 0.04], s * shade * 0.6);
                }
                c = over(c, *col, cover(d - end));
            }
            if shade > 0.0 {
                c = over(c, [0.02, 0.01, 0.04], (-(raw[i].max(0.0) / (soft * 1.6))).exp() * shade * 0.7);
            }
            let f = own[i];
            *o = over(c, [f[0], f[1], f[2]], cut.matte.data[i] * f[3]);
        }
    });
    img.with_data(data)
}

pub fn repeats(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let Some(ext) = cut.matte.extent() else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let n = p.int("copies").clamp(1, 16);
    let dist = ctx.px(p.num("distance"));
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let (scale, turn) = (p.f("scale").clamp(0.5, 2.0), p.f("turn").to_radians());
    let mut colors = [p.color("color"), p.color("color2")];
    matched(img, p, &mut colors);
    let style = p.text("fill").to_owned();
    let line = ctx.px(p.num("line"));
    let fade = p.f("fade");
    let sides: &[f32] = if p.flag("both") { &[1.0, -1.0] } else { &[1.0] };
    // Copies turn and shrink around the middle of the subject's foot, so they stay standing.
    let pivot = [ext.centre[0], if turn == 0.0 { ext.y1 } else { ext.centre[1] }];
    let own = cut.colors(img);
    let dist_field = (style == "outline").then(|| cut.outline().smooth_distance(ctx.px(3.0)));
    let copies: Vec<([f32; 2], f32, f32, f32, Rgb, f32)> = (1..=n)
        .rev()
        .flat_map(|k| sides.iter().map(move |s| (k as f32, *s)))
        .map(|(k, side)| {
            let t = if n > 1 { (k - 1.0) / (n - 1) as f32 } else { 0.0 };
            // Direction 0 is right, 90 is up.
            let shift = [cs * dist * k * side, -sn * dist * k * side];
            let z = scale.powf(k);
            let (s, c) = (turn * k * side).sin_cos();
            (shift, 1.0 / z, s, c, between(colors[0], colors[1], t), 1.0 - fade * (k / (n as f32 + 0.5)))
        })
        .collect();
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let mut c = img.data[i];
            for (shift, inv, s, co, col, strength) in &copies {
                let (dx, dy) = (x as f32 + 0.5 - pivot[0] - shift[0], y as f32 + 0.5 - pivot[1] - shift[1]);
                let (sx, sy) = (pivot[0] + (dx * co + dy * s) * inv, pivot[1] + (-dx * s + dy * co) * inv);
                // A subject cut off by the frame's bottom goes on below it.
                let sy = if ext.y1 >= h as f32 { sy.min(h as f32 - 0.5) } else { sy };
                if let Some(f) = &dist_field {
                    if sx >= 0.0 && sx <= w as f32 && sy >= 0.0 {
                        let d = bilinear(f, w, h, sx, sy) / inv;
                        c = over(c, *col, cover((d + line * 0.5).abs() - line * 0.5) * strength);
                    }
                    continue;
                }
                let a = cut.matte.sample(sx, sy);
                if a <= 0.0 {
                    continue;
                }
                let paint = if style == "photo" {
                    let (px, py) = ((sx - 0.5).clamp(0.0, (w - 1) as f32), (sy - 0.5).clamp(0.0, (h - 1) as f32));
                    let (x0, y0) = (px as usize, py as usize);
                    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                    let (tx, ty) = (px - x0 as f32, py - y0 as f32);
                    let q = |k: usize| {
                        let top = mix(own[y0 * w + x0][k], own[y0 * w + x1][k], tx);
                        mix(top, mix(own[y1 * w + x0][k], own[y1 * w + x1][k], tx), ty)
                    };
                    [q(0), q(1), q(2)]
                } else {
                    *col
                };
                c = over(c, paint, a * strength);
            }
            let f = own[i];
            *o = over(c, [f[0], f[1], f[2]], cut.matte.data[i] * f[3]);
        }
    });
    img.with_data(data)
}

pub fn cast_shadow(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let Some(ext) = cut.matte.extent() else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let (dist, soft) = (ctx.px(p.num("distance")), ctx.px(p.num("softness")));
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let strength = p.f("strength");
    let col = p.color("color");
    let a = &cut.matte.data;
    let shade: Vec<f32> = match p.text("style") {
        "long" => {
            // Walk back towards the light in steps the distance field proves empty.
            let field = cut.matte.distance();
            let mut s = par::build(w, h, 0.0f32, |y, row| {
                for (x, o) in row.iter_mut().enumerate() {
                    let mut t = 0.0f32;
                    let mut best = f32::MAX;
                    while t <= dist {
                        let (sx, sy) = (x as f32 + 0.5 - cs * t, y as f32 + 0.5 - sn * t);
                        if sx < 0.0 || sy < 0.0 || sx > w as f32 || sy > h as f32 {
                            break;
                        }
                        let d = bilinear(&field, w, h, sx, sy);
                        best = best.min(d);
                        if d <= -0.5 {
                            break;
                        }
                        t += d.abs().max(0.6);
                    }
                    *o = cover(best) * (1.0 - 0.55 * (t / dist.max(1.0)).min(1.0));
                }
            });
            blur_plane(&mut s, w, h, soft * 0.35);
            s
        }
        "floor" => {
            // The subject lies down from its feet, away from the viewer and to one side; the
            // further from the feet, the softer.
            let foot = ext.y1;
            let tall = ext.height().max(1.0);
            let flat = (dist / tall).clamp(0.02, 3.0);
            let lean = cs * 0.9;
            let fall = |plane: &[f32]| {
                par::build(w, h, 0.0f32, |y, row| {
                    for (x, o) in row.iter_mut().enumerate() {
                        let up = (foot - (y as f32 + 0.5)) / flat;
                        if up < 0.0 || up > tall * 1.1 {
                            continue;
                        }
                        let (sx, sy) = (x as f32 + 0.5 - lean * up * flat.max(0.35), foot - up);
                        if sx >= 0.0 && sx <= w as f32 && sy >= 0.0 {
                            *o = bilinear(plane, w, h, sx, sy);
                        }
                    }
                })
            };
            let mut near = fall(a);
            let mut far = near.clone();
            blur_plane(&mut near, w, h, soft * 0.15 + 0.4);
            blur_plane(&mut far, w, h, soft + 0.4);
            par::build(w, h, 0.0f32, |y, row| {
                for (x, o) in row.iter_mut().enumerate() {
                    let t = ((foot - y as f32) / (tall * flat).max(1.0)).clamp(0.0, 1.0);
                    *o = mix(near[y * w + x], far[y * w + x], t.sqrt()) * (1.0 - 0.6 * t);
                }
            })
        }
        _ => {
            let mut s = shadow_of(a, w, h, cs * dist, sn * dist, soft);
            // Close to the subject the shadow is darker: less light finds its way in.
            let tight = shadow_of(a, w, h, cs * dist * 0.35, sn * dist * 0.35, soft * 0.45);
            s.iter_mut().zip(&tight).for_each(|(s, t)| *s = 1.0 - (1.0 - *s * 0.8) * (1.0 - t * 0.35));
            s
        }
    };
    let own = cut.colors(img);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let q = img.data[i];
            let s = (shade[i] * strength).clamp(0.0, 1.0);
            // A shadow tints what it falls on; it never hides its texture. On nothing it is a film.
            let mut c = [0.0f32; 4];
            for k in 0..3 {
                c[k] = to_srgb(to_linear(q[k]) * (1.0 - s) + to_linear(col[k]) * s * (0.4 + 0.6 * to_linear(luma(q))));
            }
            c[3] = q[3];
            if q[3] < 1.0 {
                c = over([col[0], col[1], col[2], s], [c[0], c[1], c[2]], q[3]);
            }
            let f = own[i];
            *o = over(c, [f[0], f[1], f[2]], a[i] * f[3]);
        }
    });
    img.with_data(data)
}

pub fn rim_light(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let width = ctx.px(p.num("width")).max(1.0);
    // Where the light comes from: 0 is right, 90 is above.
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let light = [cs, -sn];
    let (s1, s2) = (p.f("strength"), p.f("strength2"));
    let (c1, c2) = (p.color("color"), p.color("color2"));
    let outline = cut.outline();
    let d = outline.smooth_distance(width * 0.25);
    // Which way the surface turns: from a rounder field, so folds in the outline do not flicker.
    let bulk = outline.smooth_distance(width * 1.2);
    let own = cut.colors(img);
    let at = |x: usize, y: usize| bulk[y * w + x];
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let a = cut.matte.data[i];
            if a <= 0.0 {
                *o = img.data[i];
                continue;
            }
            let gx = at((x + 1).min(w - 1), y) - at(x.saturating_sub(1), y);
            let gy = at(x, (y + 1).min(h - 1)) - at(x, y.saturating_sub(1));
            let n = gx.hypot(gy).max(1e-6);
            let facing = (gx * light[0] + gy * light[1]) / n;
            let depth = (-d[i]).max(0.0) / width;
            // A bright line at the very edge, and a softer glow further in.
            let fall = (-(depth * 5.0)).exp() * 1.1 + (-(depth * 1.9).powi(2)).exp() * 0.6;
            let q = own[i];
            // Light brings out what is there: bright skin and hair catch more of it than black cloth.
            let catch = 0.35 + 1.0 * luma(q);
            let side = |f: f32| smoothstep(-0.05, 0.85, f);
            let mut c = [q[0], q[1], q[2], 1.0];
            c = lit(c, c1, s1 * side(facing) * fall * catch);
            c = lit(c, c2, s2 * side(-facing) * fall * catch);
            *o = over(img.data[i], [c[0], c[1], c[2]], a * q[3]);
        }
    });
    img.with_data(data)
}
