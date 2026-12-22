//! The subject of a picture: how much of each pixel belongs to it.
//!
//! A [`Matte`] travels with the picture ([`crate::Image::subject`]), so a block can apply to the
//! subject or to the background alone, and the cut-out effects can work around the subject's
//! outline. Finding it is another crate's job (`neosubject`); this module is what the effects need
//! once it is known: its outline as a distance field, a grown or softened version, and the
//! subject's own colours along its edge, where the picture mixes them with the background.

use std::sync::{Arc, OnceLock};

use neodag::hash::Fnv;

use crate::blur::{blur_plane, blur_rgba};
use crate::color::smoothstep;
use crate::par;

/// How much of each pixel belongs to the subject (0 background – 1 subject), row-major.
#[derive(Clone, Debug)]
pub struct Matte {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
    /// Identity of the content, for caches.
    pub fp: u64,
    distance: OnceLock<Arc<Vec<f32>>>,
}

impl PartialEq for Matte {
    fn eq(&self, o: &Self) -> bool {
        (self.width, self.height) == (o.width, o.height) && self.data == o.data
    }
}

/// Where the subject is, in pixels of its matte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// The subject's centre of mass.
    pub centre: [f32; 2],
    /// The share of the picture it covers.
    pub share: f32,
}

impl Extent {
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }
}

impl Matte {
    /// Wraps coverage values (`width × height` of them; missing ones are background).
    pub fn new(width: usize, height: usize, mut data: Vec<f32>) -> Self {
        data.resize(width * height, 0.0);
        let mut h = Fnv::new();
        h.write_u64(width as u64);
        h.write_u64(height as u64);
        for v in &mut data {
            *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            // Eight bits are what the eye, and a saved matte, can tell apart.
            h.write(&[(*v * 255.0 + 0.5) as u8]);
        }
        Self { width, height, data, fp: h.finish(), distance: OnceLock::new() }
    }

    /// Whether there is nothing to cut out: no subject, or nothing around it.
    pub fn is_flat(&self) -> bool {
        self.data.iter().all(|v| *v < 0.5) || self.data.iter().all(|v| *v >= 0.5)
    }

    /// This matte at another size (averaged when smaller, interpolated when larger).
    pub fn resized(&self, width: usize, height: usize) -> Matte {
        if (width, height) == (self.width, self.height) || self.data.is_empty() || width * height == 0 {
            return if self.data.is_empty() { Matte::new(width, height, Vec::new()) } else { self.clone() };
        }
        let data = resize(&self.data, self.width, self.height, width, height);
        Matte::new(width, height, data)
    }

    /// Coverage at `(x, y)`, clamped to the edge.
    #[inline]
    pub fn at(&self, x: isize, y: isize) -> f32 {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        self.data[y * self.width + x]
    }

    /// Bilinear coverage at continuous coordinates; nothing beyond the picture belongs to the
    /// subject.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        if x < 0.0 || y < 0.0 || x > self.width as f32 || y > self.height as f32 {
            return 0.0;
        }
        bilinear(&self.data, self.width, self.height, x, y)
    }

    /// The distance of every pixel to the subject's outline, in pixels: positive outside, negative
    /// inside. Kept once computed.
    pub fn distance(&self) -> Arc<Vec<f32>> {
        if let Some(d) = self.distance.get() {
            return Arc::clone(d);
        }
        // Not made inside `get_or_init`: the work is spread over threads, and one that waits for its
        // part to be done takes up other work meanwhile. When that is another picture of the same
        // subject, it would wait here for itself, and every other thread for it. Two pictures that
        // start together may both do the work instead; the first one done is kept.
        let made = Arc::new(signed_distance(&self.data, self.width, self.height));
        Arc::clone(self.distance.get_or_init(|| made))
    }

    /// The outline's distance field with its corners rounded over `radius` pixels: what an outline
    /// drawn by hand, or cut with scissors, follows.
    pub fn smooth_distance(&self, radius: f32) -> Vec<f32> {
        let mut d = self.distance().as_ref().clone();
        if radius > 0.3 {
            // Beyond this distance the field no longer shapes the outline; clamping it keeps far
            // away parts of the picture from pulling at the near ones.
            let far = radius * 4.0 + 2.0;
            let raw = d.clone();
            d.iter_mut().for_each(|v| *v = v.clamp(-far, far));
            blur_plane(&mut d, self.width, self.height, radius * 0.5);
            for (s, r) in d.iter_mut().zip(&raw) {
                // Exact again where the clamp cut the field off.
                let t = smoothstep(far * 0.55, far * 0.95, r.abs());
                *s += (r - *s) * t;
            }
        }
        d
    }

    /// The matte with its edge moved by `grow` pixels (outwards when positive) and softened over
    /// `feather` pixels.
    pub fn shaped(&self, grow: f32, feather: f32) -> Matte {
        let mut data = self.data.clone();
        if grow.abs() > 0.05 {
            let d = self.distance();
            for (a, d) in data.iter_mut().zip(d.iter()) {
                let edge = (0.5 - (d - grow)).clamp(0.0, 1.0);
                *a = if grow > 0.0 { a.max(edge) } else { a.min(edge) };
            }
        }
        blur_plane(&mut data, self.width, self.height, feather * 0.5);
        Matte::new(self.width, self.height, data)
    }

    /// Where the subject is; `None` when there is none.
    pub fn extent(&self) -> Option<Extent> {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        let (mut sx, mut sy, mut sum) = (0.0f64, 0.0f64, 0.0f64);
        for (y, row) in self.data.chunks(self.width.max(1)).enumerate() {
            for (x, a) in row.iter().enumerate() {
                if *a >= 0.5 {
                    x0 = x0.min(x);
                    x1 = x1.max(x + 1);
                    y0 = y0.min(y);
                    y1 = y1.max(y + 1);
                }
                let a = f64::from(*a);
                sx += a * (x as f64 + 0.5);
                sy += a * (y as f64 + 0.5);
                sum += a;
            }
        }
        (x1 > x0 && y1 > y0).then(|| Extent {
            x0: x0 as f32,
            y0: y0 as f32,
            x1: x1 as f32,
            y1: y1 as f32,
            centre: [(sx / sum) as f32, (sy / sum) as f32],
            share: (sum / self.data.len().max(1) as f64) as f32,
        })
    }
}

/// Bilinear sample of a plane (pixel centres at `i + 0.5`), edges clamped.
#[inline]
pub fn bilinear(p: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let (fx, fy) = ((x - 0.5).clamp(0.0, (w - 1) as f32), (y - 0.5).clamp(0.0, (h - 1) as f32));
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let top = p[y0 * w + x0] + (p[y0 * w + x1] - p[y0 * w + x0]) * tx;
    let bottom = p[y1 * w + x0] + (p[y1 * w + x1] - p[y1 * w + x0]) * tx;
    top + (bottom - top) * ty
}

/// Resizes a plane: a box average going down, bilinear going up.
pub fn resize(p: &[f32], w: usize, h: usize, nw: usize, nh: usize) -> Vec<f32> {
    let (fx, fy) = (w as f32 / nw as f32, h as f32 / nh as f32);
    par::build(nw, nh, 0.0f32, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = if fx <= 1.0 && fy <= 1.0 {
                bilinear(p, w, h, (x as f32 + 0.5) * fx, (y as f32 + 0.5) * fy)
            } else {
                // The exact average of the area the new pixel covers.
                let (x0, x1) = (x as f32 * fx, ((x + 1) as f32 * fx).min(w as f32));
                let (y0, y1) = (y as f32 * fy, ((y + 1) as f32 * fy).min(h as f32));
                let (mut sum, mut area) = (0.0f32, 0.0f32);
                for sy in y0 as usize..(y1.ceil() as usize).min(h) {
                    let wy = (y1.min(sy as f32 + 1.0) - y0.max(sy as f32)).max(0.0);
                    for sx in x0 as usize..(x1.ceil() as usize).min(w) {
                        let k = wy * (x1.min(sx as f32 + 1.0) - x0.max(sx as f32)).max(0.0);
                        sum += p[sy * w + sx] * k;
                        area += k;
                    }
                }
                if area > 0.0 { sum / area } else { 0.0 }
            };
        }
    })
}

const FAR: f64 = 1e12;

/// The Euclidean distance to the half-coverage outline: to the nearest pixel beside the outline,
/// plus the part of a pixel the outline is away from that one, read from its coverage.
fn signed_distance(a: &[f32], w: usize, h: usize) -> Vec<f32> {
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let at = |x: isize, y: isize| a[y.clamp(0, h as isize - 1) as usize * w + x.clamp(0, w as isize - 1) as usize];
    // For pixels beside the outline, how far away it is; for all others, nothing.
    let gap = par::build(w, h, -1.0f32, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (xi, yi) = (x as isize, y as isize);
            let c = at(xi, yi);
            let near = [at(xi - 1, yi), at(xi + 1, yi), at(xi, yi - 1), at(xi, yi + 1)];
            if near.iter().any(|n| (*n >= 0.5) != (c >= 0.5)) {
                // Across the outline coverage falls by its slope for every pixel. The steeper of
                // the two sides is the one the outline is on.
                let slope = |l: f32, r: f32| (r - c).abs().max((c - l).abs());
                let g = slope(near[0], near[1]).hypot(slope(near[2], near[3]));
                *o = ((c - 0.5).abs() / g.max(1e-4)).min(1.0);
            }
        }
    });
    if gap.iter().all(|g| *g < 0.0) {
        // No outline: everything is far inside, or far outside.
        let far = (w + h) as f32;
        return vec![if a[0] >= 0.5 { -far } else { far }; w * h];
    }
    let side = |inside: bool| {
        let sites: Vec<bool> = gap.iter().zip(a).map(|(g, a)| *g >= 0.0 && (*a >= 0.5) == inside).collect();
        nearest(&sites, w, h)
    };
    let (outside, inside) = (side(false), side(true));
    par::build(w, h, 0.0f32, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let is = a[i] >= 0.5;
            let site = if is { inside[i] } else { outside[i] } as usize;
            // The nearest pixel beside the outline need not be the one the outline passes closest
            // to: its neighbours may do better.
            let mut d = f32::MAX;
            let (cx, cy) = (site % w, site / w);
            for sy in cy.saturating_sub(1)..(cy + 2).min(h) {
                for sx in cx.saturating_sub(1)..(cx + 2).min(w) {
                    let j = sy * w + sx;
                    if gap[j] >= 0.0 && (a[j] >= 0.5) == is {
                        d = d.min((sx as f32 - x as f32).hypot(sy as f32 - y as f32) + gap[j]);
                    }
                }
            }
            *o = if is { -d } else { d };
        }
    })
}

/// The nearest site of every pixel: the lower envelope of parabolas (Felzenszwalb and Huttenlocher,
/// "Distance Transforms of Sampled Functions", 2012), over the columns and then the rows.
fn nearest(sites: &[bool], w: usize, h: usize) -> Vec<u32> {
    // Per column (stored as rows): the squared distance to the nearest site above or below, and
    // the row it is in.
    let cols = par::build(h, w, (0.0f64, 0u32), |x, col| {
        let f: Vec<f64> = (0..h).map(|y| if sites[y * w + x] { 0.0 } else { FAR }).collect();
        envelope(&f, col);
    });
    par::build(w, h, (0.0f64, 0u32), |y, row| {
        let f: Vec<f64> = (0..w).map(|x| cols[x * h + y].0).collect();
        envelope(&f, row);
        for o in row.iter_mut() {
            let x = o.1 as usize;
            o.1 += cols[x * h + y].1 * w as u32;
        }
    })
    .into_iter()
    .map(|o| o.1)
    .collect()
}

/// For every position, the least of `f[p] + (q - p)²` and the `p` it is reached at.
fn envelope(f: &[f64], out: &mut [(f64, u32)]) {
    let n = f.len();
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f64; n + 1];
    let mut k = 0usize;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    let cross = |q: usize, p: usize| ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
    for q in 1..n {
        let mut s = cross(q, v[k]);
        while k > 0 && s <= z[k] {
            k -= 1;
            s = cross(q, v[k]);
        }
        if s > z[k] {
            k += 1;
        }
        v[k] = q;
        z[k] = if k == 0 { f64::NEG_INFINITY } else { s };
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let d = q as f64 - v[k] as f64;
        *o = ((d * d + f[v[k]]).min(FAR), v[k] as u32);
    }
}

/// The subject's own colours. Along a soft edge (hair, fur, a blurred shoulder) a pixel of the
/// picture mixes the subject with what was behind it; put on a new background as it is, it would
/// keep a rim of the old one. This estimates the subject's part of the mix, following "Approximate
/// Fast Foreground Colour Estimation" (M. Forte, ICIP 2021): the local averages of both sides,
/// corrected so that mixing them gives the picture's pixel again.
pub fn subject_colors(img: &[[f32; 4]], a: &Matte, radius: f32) -> Vec<[f32; 4]> {
    let (w, h) = (a.width, a.height);
    if radius <= 0.2 || !a.data.iter().any(|a| *a > 0.0 && *a < 0.999) {
        return img.to_vec();
    }
    // The local average of one side. `trust` says how fast mixed pixels stop counting.
    let average = |from: &[[f32; 4]], radius: f32, trust: &(dyn Fn(f32) -> f32 + Sync)| {
        let mut m = par::build(w, h, [0.0f32; 4], |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let (p, k) = (from[i], trust(a.data[i]));
                *o = [p[0] * k, p[1] * k, p[2] * k, k];
            }
        });
        blur_rgba(&mut m, w, h, radius, radius);
        m
    };
    // Wide first, for thick soft edges, from the pixels that are clearly on one side; then close
    // up, from the first answer.
    let (mut fg, mut bg) = (img.to_vec(), img.to_vec());
    for (r, power) in [(radius, 4), (radius * 0.35, 2), ((radius * 0.12).max(1.0), 1)] {
        let f = average(&fg, r, &|a| a.powi(power) + 1e-5);
        let b = average(&bg, r, &|a| (1.0 - a).powi(power) + 1e-5);
        let both = par::build(w, h, [[0.0f32; 4]; 2], |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let (p, al) = (img[i], a.data[i]);
                for c in 0..3 {
                    let (ff, bb) = (f[i][c] / f[i][3], b[i][c] / b[i][3]);
                    // What the two averages leave unexplained goes to each side by its share.
                    let left = p[c] - al * ff - (1.0 - al) * bb;
                    let top = p[c].max(1.0);
                    o[0][c] = if al >= 0.999 { p[c] } else { (ff + al * left).clamp(0.0, top) };
                    o[1][c] = if al <= 0.001 { p[c] } else { (bb + (1.0 - al) * left).clamp(0.0, top) };
                }
                o[0][3] = p[3];
                o[1][3] = p[3];
            }
        });
        fg = both.iter().map(|o| o[0]).collect();
        bg = both.iter().map(|o| o[1]).collect();
    }
    fg
}

/// The background with the subject taken out: the hole is filled from its rim inwards, smoothly.
/// Good enough to blur, tint or half cover; it does not invent detail.
pub fn background_colors(img: &[[f32; 4]], a: &Matte) -> Vec<[f32; 4]> {
    // Averages over ever larger squares (weighted by how much is background), then back down:
    // every pixel takes the finest level that saw enough background.
    struct Level {
        w: usize,
        h: usize,
        px: Vec<[f32; 4]>,
    }
    // A pixel or two inside the edge still shows the subject's colour, so it does not count.
    let clear: Vec<f32> = a.shaped(1.5, 0.0).data;
    let mut levels = vec![Level {
        w: a.width,
        h: a.height,
        px: img
            .iter()
            .zip(&clear)
            .map(|(p, a)| {
                let b = (1.0 - a).powi(2);
                [p[0] * b, p[1] * b, p[2] * b, b]
            })
            .collect(),
    }];
    while let Some(last) = levels.last()
        && last.w.max(last.h) > 1
    {
        let (w, h) = (last.w.div_ceil(2), last.h.div_ceil(2));
        let px = par::build(w, h, [0.0f32; 4], |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                for (sx, sy) in [(2 * x, 2 * y), (2 * x + 1, 2 * y), (2 * x, 2 * y + 1), (2 * x + 1, 2 * y + 1)] {
                    let p = last.px[sy.min(last.h - 1) * last.w + sx.min(last.w - 1)];
                    for c in 0..4 {
                        o[c] += p[c] * 0.25;
                    }
                }
            }
        });
        levels.push(Level { w, h, px });
    }
    let mut below: Option<Level> = None;
    while let Some(l) = levels.pop() {
        let px = par::build(l.w, l.h, [0.0f32; 4], |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let p = l.px[y * l.w + x];
                let own = p[3].min(1.0);
                let far = below.as_ref().map_or([0.5, 0.5, 0.5, 1.0], |b| {
                    let (fx, fy) = ((x as f32 + 0.5) * 0.5 - 0.5, (y as f32 + 0.5) * 0.5 - 0.5);
                    let (fx, fy) = (fx.clamp(0.0, (b.w - 1) as f32), fy.clamp(0.0, (b.h - 1) as f32));
                    let (x0, y0) = (fx as usize, fy as usize);
                    let (x1, y1) = ((x0 + 1).min(b.w - 1), (y0 + 1).min(b.h - 1));
                    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
                    let mut m = [0.0f32; 4];
                    for (c, m) in m.iter_mut().enumerate() {
                        let t = b.px[y0 * b.w + x0][c] * (1.0 - tx) + b.px[y0 * b.w + x1][c] * tx;
                        let u = b.px[y1 * b.w + x0][c] * (1.0 - tx) + b.px[y1 * b.w + x1][c] * tx;
                        *m = t * (1.0 - ty) + u * ty;
                    }
                    m
                });
                // `p` is weighted by `own`, so this mixes the level's own colour with the coarser one.
                *o = [p[0] + far[0] * (1.0 - own), p[1] + far[1] * (1.0 - own), p[2] + far[2] * (1.0 - own), 1.0];
            }
        });
        below = Some(Level { w: l.w, h: l.h, px });
    }
    below.map(|b| b.px).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(w: usize, h: usize, r: f32) -> Matte {
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let data = (0..w * h)
            .map(|i| {
                let d = ((i % w) as f32 + 0.5 - cx).hypot((i / w) as f32 + 0.5 - cy);
                (r - d + 0.5).clamp(0.0, 1.0)
            })
            .collect();
        Matte::new(w, h, data)
    }

    #[test]
    fn the_distance_to_a_discs_outline_is_exact_to_a_third_of_a_pixel() {
        let m = disc(120, 90, 25.0);
        let d = m.distance();
        for (i, d) in d.iter().enumerate() {
            let want = ((i % 120) as f32 + 0.5 - 60.0).hypot((i / 120) as f32 + 0.5 - 45.0) - 25.0;
            assert!((d - want).abs() < 0.34, "pixel {i}: {d} instead of {want}");
        }
    }

    #[cfg(feature = "parallel")]
    #[test]
    fn many_pictures_of_one_subject_never_wait_for_each_other() {
        use rayon::prelude::*;
        // Looks rendered side by side all ask for the distance at once, from threads that also
        // carry out each other's work.
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().expect("a pool");
            pool.install(|| {
                for i in 0..300 {
                    let m = disc(160, 120, 20.0 + (i % 30) as f32);
                    (0..24).into_par_iter().for_each(|_| assert_eq!(m.distance().len(), m.data.len()));
                }
            });
            let _ = done.send(());
        });
        finished.recv_timeout(std::time::Duration::from_secs(60)).expect("they wait for each other forever");
    }

    #[test]
    fn growing_and_shrinking_move_the_edge_by_the_asked_distance() {
        let m = disc(120, 120, 25.0);
        let area = |m: &Matte| m.data.iter().sum::<f32>();
        let radius = |m: &Matte| (area(m) / std::f32::consts::PI).sqrt();
        assert!((radius(&m.shaped(8.0, 0.0)) - 33.0).abs() < 0.5);
        assert!((radius(&m.shaped(-8.0, 0.0)) - 17.0).abs() < 0.5);
        assert!((radius(&m.shaped(0.0, 6.0)) - 25.0).abs() < 0.5, "softening keeps the size");
        assert!(m.shaped(0.0, 6.0).data.iter().filter(|a| **a > 0.05 && **a < 0.95).count() > 400, "softening widens the edge");
    }

    #[test]
    fn a_picture_without_an_outline_has_no_near_edge() {
        for v in [0.0, 1.0] {
            let m = Matte::new(20, 10, vec![v; 200]);
            assert!(m.is_flat() && m.distance().iter().all(|d| d.abs() >= 30.0));
        }
        assert_eq!(Matte::new(20, 10, vec![0.0; 200]).extent(), None);
    }

    #[test]
    fn resizing_keeps_the_subjects_share_and_place() {
        let m = disc(200, 100, 30.0);
        for (w, h) in [(67, 33), (400, 200)] {
            let r = m.resized(w, h);
            let (a, b) = (m.extent().expect("subject"), r.extent().expect("subject"));
            assert!((a.share - b.share).abs() < 0.01);
            assert!((a.centre[0] / 200.0 - b.centre[0] / w as f32).abs() < 0.01);
        }
    }

    #[test]
    fn the_subjects_colour_is_recovered_from_a_soft_edge() {
        // A red subject on blue with a wide soft edge: the mixed pixels go back to red.
        let m = disc(120, 120, 30.0).shaped(0.0, 12.0);
        let (red, blue) = ([0.9f32, 0.1, 0.1], [0.1f32, 0.2, 0.9]);
        let img: Vec<[f32; 4]> = m
            .data
            .iter()
            .map(|a| {
                let c = [0, 1, 2].map(|i| red[i] * a + blue[i] * (1.0 - a));
                [c[0], c[1], c[2], 1.0]
            })
            .collect();
        let f = subject_colors(&img, &m, 12.0);
        let b = background_colors(&img, &m);
        for (i, a) in m.data.iter().enumerate() {
            if *a > 0.25 {
                assert!((f[i][2] - red[2]).abs() < 0.16, "a pixel {a} covered still shows {} of the blue", f[i][2]);
            }
            assert!(b[i][0] < 0.35 && b[i][2] > 0.6, "the filled background stays blue: {:?}", b[i]);
        }
    }
}
