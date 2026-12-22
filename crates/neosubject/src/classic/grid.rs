//! The pixel grid the classical finder works on: min cuts over it, connected parts, holes.
//!
//! Adapted from PhotoCraft (`crates/algo/src/segment.rs`, commit d0bea90),
//! Copyright (c) 2026 ArtCraft Team and the PhotoCraft contributors, MIT OR Apache-2.0.
//! Changes for NeoSet: the parts Select Subject needs, on plain images.

use rayon::prelude::*;

use super::gmm::Gmm;
use super::maxflow::Graph;

/// Row-major RGB image, samples in `0..=1`.
#[derive(Clone, Debug, PartialEq)]
pub struct RgbImage {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 3]>,
}

impl RgbImage {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![[0.0; 3]; w * h] }
    }
    #[inline]
    pub fn at(&self, x: usize, y: usize) -> [f32; 3] {
        self.px[y * self.w + x]
    }
    /// Box-average downsampling by an integer `step` (output `ceil(w/step) × ceil(h/step)`).
    pub fn downsample(&self, step: usize) -> RgbImage {
        if step <= 1 {
            return self.clone();
        }
        let (ow, oh) = (self.w.div_ceil(step), self.h.div_ceil(step));
        let mut out = RgbImage::new(ow, oh);
        for oy in 0..oh {
            for ox in 0..ow {
                let mut acc = [0.0f32; 3];
                let mut n = 0.0;
                for y in oy * step..((oy + 1) * step).min(self.h) {
                    for x in ox * step..((ox + 1) * step).min(self.w) {
                        let p = self.at(x, y);
                        for c in 0..3 {
                            acc[c] += p[c];
                        }
                        n += 1.0;
                    }
                }
                out.px[oy * ow + ox] = acc.map(|v| v / n);
            }
        }
        out
    }
}

#[inline]
pub fn d2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    x * x + y * y + z * z
}

/// The 4 forward neighbour offsets of an 8-connected grid and their lengths.
const NB: [(i32, i32, f32); 4] = [(1, 0, 1.0), (0, 1, 1.0), (1, 1, std::f32::consts::SQRT_2), (-1, 1, std::f32::consts::SQRT_2)];

/// GrabCut's contrast parameter: `β = 1 / (2 ⟨‖z_m − z_n‖²⟩)` over 8-neighbour pairs.
pub fn contrast_beta(img: &RgbImage) -> f32 {
    let (w, h) = (img.w as i32, img.h as i32);
    let mut sum = 0.0f64;
    let mut n = 0u64;
    for y in 0..h {
        for x in 0..w {
            let a = img.px[(y * w + x) as usize];
            for (dx, dy, _) in NB {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && nx < w && ny < h {
                    sum += d2(a, img.px[(ny * w + nx) as usize]) as f64;
                    n += 1;
                }
            }
        }
    }
    if n == 0 || sum <= 1e-12 { 0.0 } else { (n as f64 / (2.0 * sum)) as f32 }
}

/// Pixel label constraint for [`grid_cut`].
pub const FREE: u8 = 0;
pub const HARD_FG: u8 = 1;
pub const HARD_BG: u8 = 2;

/// Binary labelling of a grid by one min cut (Boykov & Jolly 2001):
/// minimises `Σ D_p(l_p) + Σ_{p~q} [l_p ≠ l_q] weight(‖z_p−z_q‖²) / dist(p,q)` over the
/// 8-connected grid. `cost_fg[i]` / `cost_bg[i]` are the data costs of labelling pixel `i`
/// foreground / background; `fixed[i]` is [`FREE`], [`HARD_FG`] or [`HARD_BG`]. Only free pixels
/// become graph nodes (links to fixed neighbours fold into terminal capacities). Returns `true`
/// for foreground, or `None` when `cancel` returned true.
pub fn grid_cut(
    img: &RgbImage,
    cost_fg: &[f32],
    cost_bg: &[f32],
    fixed: &[u8],
    weight: impl Fn(f32) -> f32,
    cancel: &dyn Fn() -> bool,
) -> Option<Vec<bool>> {
    let (w, h) = (img.w as i32, img.h as i32);
    let Some(n) = img.w.checked_mul(img.h).filter(|&n| n < u32::MAX as usize - 2) else { return Some(Vec::new()) };
    if img.w > i32::MAX as usize
        || img.h > i32::MAX as usize
        || [img.px.len(), cost_fg.len(), cost_bg.len(), fixed.len()].iter().any(|&len| len < n)
    {
        return Some(Vec::new());
    }
    let mut idx = vec![u32::MAX; n];
    let mut count = 0u32;
    for i in 0..n {
        if fixed[i] == FREE {
            idx[i] = count;
            count += 1;
        }
    }
    let mut out: Vec<bool> = fixed.iter().map(|f| *f == HARD_FG).collect();
    if count == 0 {
        return Some(out);
    }
    if cancel() {
        return None;
    }
    let mut g = Graph::with_capacity(count as usize, count as usize * 4);
    for i in 0..n {
        if idx[i] != u32::MAX {
            g.add_tweights(idx[i] as usize, cost_bg[i], cost_fg[i]);
        }
    }
    let mut visit = |i: usize, x: i32, y: i32| {
        let a = img.px[i];
        for (dx, dy, len) in NB {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || nx >= w || ny >= h {
                continue;
            }
            let j = (ny as usize) * img.w + nx as usize;
            if idx[i] == u32::MAX && idx[j] == u32::MAX {
                continue;
            }
            let wt = weight(d2(a, img.px[j])) / len;
            match (idx[i] != u32::MAX, idx[j] != u32::MAX) {
                (true, true) => g.add_edge(idx[i] as usize, idx[j] as usize, wt, wt),
                (true, false) => add_fixed_link(&mut g, idx[i] as usize, fixed[j], wt),
                (false, true) => add_fixed_link(&mut g, idx[j] as usize, fixed[i], wt),
                (false, false) => {}
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            visit((y as usize) * img.w + x as usize, x, y);
        }
    }
    if cancel() {
        return None;
    }
    g.maxflow_bk_with(cancel)?;
    for i in 0..n {
        if idx[i] != u32::MAX {
            out[i] = g.in_source(idx[i] as usize);
        }
    }
    Some(out)
}

fn add_fixed_link(g: &mut Graph, node: usize, fixed: u8, wt: f32) {
    if fixed == HARD_FG {
        // Labelling `node` background cuts the link.
        g.add_tweights(node, wt, 0.0);
    } else {
        g.add_tweights(node, 0.0, wt);
    }
}

/// Data costs `(−ln p(z|fg), −ln p(z|bg))` for every pixel.
pub fn data_costs(img: &RgbImage, fg: &Gmm, bg: &Gmm) -> (Vec<f32>, Vec<f32>) {
    let eval = |p: &[f32; 3]| (fg.neg_log(*p), bg.neg_log(*p));
    let v: Vec<(f32, f32)> = img.px.par_iter().map(eval).collect();
    v.into_iter().unzip()
}

/// Labels 8-connected components of `mask`; returns (labels with 0 = background, sizes indexed by label).
pub fn components(mask: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<usize>) {
    let mut lab = vec![0u32; w * h];
    let mut sizes = vec![0usize];
    let mut stack = Vec::new();
    for s in 0..w * h {
        if !mask[s] || lab[s] != 0 {
            continue;
        }
        let l = sizes.len() as u32;
        sizes.push(0);
        lab[s] = l;
        stack.push(s);
        while let Some(i) = stack.pop() {
            sizes[l as usize] += 1;
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if mask[j] && lab[j] == 0 {
                        lab[j] = l;
                        stack.push(j);
                    }
                }
            }
        }
    }
    (lab, sizes)
}

/// Keeps the connected components of `mask` that contain a `seed` pixel.
pub fn keep_seeded(mask: &[bool], seeds: &[bool], w: usize, h: usize) -> Vec<bool> {
    let (lab, sizes) = components(mask, w, h);
    let mut keep = vec![false; sizes.len()];
    for (l, s) in lab.iter().zip(seeds) {
        if *s && *l != 0 {
            keep[*l as usize] = true;
        }
    }
    lab.iter().map(|l| keep[*l as usize] && *l != 0).collect()
}

/// Fills the holes of `mask` (4-connected background areas not touching the border) by what
/// they look like: a hole up to `speck_frac` of the mask's area always fills; a larger one, up
/// to `hole_frac`, only when its pixels fit the foreground model `fg` better than `bg` on
/// average, so an enclosed patch of backdrop stays open.
pub fn fill_holes_by_model(mask: &[bool], img: &RgbImage, fg: &Gmm, bg: &Gmm, speck_frac: f32, hole_frac: f32) -> Vec<bool> {
    let (w, h) = (img.w, img.h);
    let mut out = mask.to_vec();
    let area = out.iter().filter(|v| **v).count();
    let max_speck = (area as f32 * speck_frac) as usize;
    let max_hole = (area as f32 * hole_frac) as usize;
    let inv: Vec<bool> = out.iter().map(|v| !v).collect();
    let (hl, hs) = components4(&inv, w, h);
    let mut touches = vec![false; hs.len()];
    for x in 0..w {
        touches[hl[x] as usize] = true;
        touches[hl[(h - 1) * w + x] as usize] = true;
    }
    for y in 0..h {
        touches[hl[y * w] as usize] = true;
        touches[hl[y * w + w - 1] as usize] = true;
    }
    // Summed data costs per hole; only holes small enough to be candidates are evaluated.
    let mut cost = vec![(0.0f64, 0.0f64); hs.len()];
    for (i, l) in hl.iter().enumerate() {
        let l = *l as usize;
        if l == 0 || touches[l] || hs[l] > max_hole || hs[l] <= max_speck {
            continue;
        }
        if let Some(p) = img.px.get(i) {
            cost[l].0 += f64::from(fg.neg_log(*p));
            cost[l].1 += f64::from(bg.neg_log(*p));
        }
    }
    for (o, l) in out.iter_mut().zip(&hl) {
        let l = *l as usize;
        if l == 0 || touches[l] || hs[l] > max_hole {
            continue;
        }
        if hs[l] <= max_speck || cost[l].0 <= cost[l].1 {
            *o = true;
        }
    }
    out
}

fn components4(mask: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<usize>) {
    let mut lab = vec![0u32; w * h];
    let mut sizes = vec![0usize];
    let mut stack = Vec::new();
    for s in 0..w * h {
        if !mask[s] || lab[s] != 0 {
            continue;
        }
        let l = sizes.len() as u32;
        sizes.push(0);
        lab[s] = l;
        stack.push(s);
        while let Some(i) = stack.pop() {
            sizes[l as usize] += 1;
            let (x, y) = (i % w, i / w);
            let n = [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)];
            for j in n.into_iter().flatten() {
                if mask[j] && lab[j] == 0 {
                    lab[j] = l;
                    stack.push(j);
                }
            }
        }
    }
    (lab, sizes)
}

/// Deterministic pseudo-random numbers (xorshift) for sampling and tests.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// Uniform in `[0, 1)`.
    pub fn f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Every `k`-th element so that at most `max` remain.
pub fn subsample<T: Copy>(v: &[T], max: usize) -> Vec<T> {
    if v.len() <= max {
        return v.to_vec();
    }
    let k = v.len().div_ceil(max);
    v.iter().step_by(k).copied().collect()
}
