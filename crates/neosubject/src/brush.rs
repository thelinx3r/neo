//! Fixing a found subject by hand: brush strokes that add to it or take away from it.
//!
//! A stroke is kept as the path the person drew, not as pixels, so it can be undone, saved in a few
//! bytes and applied again at any size. With [`Stroke::snap`] a stroke needs no steady hand: its
//! middle is certain, and towards its rim it stops at the picture's own edges.

use neofx::color::smoothstep;
use neofx::{Image, Matte};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::classic::Interrupt;
use crate::classic::gmm::{DEFAULT_REG, Gmm};
use crate::classic::grid::{FREE, HARD_BG, HARD_FG, RgbImage, contrast_beta, data_costs, grid_cut, subsample};
use crate::refine::refine;

/// How many pixels the edges inside a stroke are looked for on.
const WORK_PX: usize = 90_000;
/// The part of a stroke's radius that is certain.
const CORE: f32 = 0.4;

/// One brush stroke.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stroke {
    /// Whether it adds to the subject; otherwise it takes away.
    pub add: bool,
    /// The brush's radius as a share of the picture's shorter side.
    pub radius: f32,
    /// How much of the radius fades out (0 to 1).
    pub softness: f32,
    /// Whether the stroke stops at the picture's edges.
    pub snap: bool,
    /// Where it was drawn: shares of the picture's width and height.
    pub points: Vec<[f32; 2]>,
}

impl Default for Stroke {
    fn default() -> Self {
        Self { add: true, radius: 0.04, softness: 0.25, snap: true, points: Vec::new() }
    }
}

/// A rectangle of pixels, the end not included.
#[derive(Clone, Copy, Debug)]
struct Area {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
}

impl Stroke {
    /// The pixels of a `w × h` picture the stroke can touch, with some room around them.
    fn area(&self, w: usize, h: usize, room: f32) -> Option<Area> {
        let r = self.radius_px(w, h) * (1.0 + room) + 2.0;
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &self.points {
            let q = [p[0] * w as f32, p[1] * h as f32];
            if !(q[0].is_finite() && q[1].is_finite()) {
                return None;
            }
            for k in 0..2 {
                lo[k] = lo[k].min(q[k] - r);
                hi[k] = hi[k].max(q[k] + r);
            }
        }
        let clip = |v: f32, n: usize| v.clamp(0.0, n as f32) as usize;
        let (x0, y0, x1, y1) = (clip(lo[0], w), clip(lo[1], h), clip(hi[0].ceil(), w), clip(hi[1].ceil(), h));
        (x1 > x0 && y1 > y0).then(|| Area { x0, y0, w: x1 - x0, h: y1 - y0 })
    }

    fn radius_px(&self, w: usize, h: usize) -> f32 {
        (self.radius.clamp(0.0005, 1.0) * w.min(h) as f32).max(0.5)
    }

    /// How far the pixels of `area` are from the stroke's path, in pixels of the whole picture.
    /// `step` pixels of the picture make one of the result.
    fn distance(&self, w: usize, h: usize, area: Area, step: usize) -> Vec<f32> {
        let path: Vec<[f32; 2]> = self.points.iter().map(|p| [p[0] * w as f32, p[1] * h as f32]).collect();
        let aw = area.w.div_ceil(step);
        let mut out = vec![f32::MAX; aw * area.h.div_ceil(step)];
        out.par_chunks_mut(aw).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let q = [area.x0 as f32 + (x as f32 + 0.5) * step as f32, area.y0 as f32 + (y as f32 + 0.5) * step as f32];
                if let [p] = path.as_slice() {
                    *o = (q[0] - p[0]).hypot(q[1] - p[1]);
                }
                for s in path.windows(2) {
                    let d = [s[1][0] - s[0][0], s[1][1] - s[0][1]];
                    let v = [q[0] - s[0][0], q[1] - s[0][1]];
                    let t = ((v[0] * d[0] + v[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
                    *o = o.min((v[0] - d[0] * t).hypot(v[1] - d[1] * t));
                }
            }
        });
        out
    }
}

/// `matte` (of `img`'s subject, at its size) with `strokes` painted over it in order.
pub fn fix(img: &Image, matte: &Matte, strokes: &[Stroke]) -> Matte {
    let (w, h) = (img.width, img.height);
    let mut data = if (matte.width, matte.height) == (w, h) { matte.data.clone() } else { matte.resized(w, h).data };
    for s in strokes {
        paint(img, &mut data, s);
    }
    Matte::new(w, h, data)
}

fn paint(img: &Image, matte: &mut [f32], s: &Stroke) {
    let (w, h) = (img.width, img.height);
    let Some(area) = s.area(w, h, 0.0) else { return };
    let r = s.radius_px(w, h);
    let snapped = if s.snap { snap(img, matte, s) } else { None };
    // A snapped stroke ends at the edge it found, so its own rim only has to be smooth.
    let fade = if snapped.is_some() { s.softness * 0.3 } else { s.softness };
    let inner = (r * (1.0 - fade.clamp(0.0, 1.0))).min(r - 0.7);
    let d = s.distance(w, h, area, 1);
    for y in 0..area.h {
        for x in 0..area.w {
            let cover = 1.0 - smoothstep(inner, r + 0.3, d[y * area.w + x]);
            if cover <= 0.0 {
                continue;
            }
            let (px, py) = (area.x0 + x, area.y0 + y);
            let own = snapped.as_ref().map_or(if s.add { 1.0 } else { 0.0 }, |(a, m)| m[(py - a.y0) * a.w + px - a.x0]);
            let o = &mut matte[py * w + px];
            let target = if s.add { o.max(own) } else { o.min(own) };
            *o += (target - *o) * cover;
        }
    }
}

/// Finds the picture's edges between a stroke's certain middle and its rim. Returns the coverage of
/// an area around the stroke, or `None` when there is nothing to tell apart.
fn snap(img: &Image, matte: &[f32], s: &Stroke) -> Option<(Area, Vec<f32>)> {
    let (w, h) = (img.width, img.height);
    // The surroundings tell what the stroke has to be told apart from.
    let area = s.area(w, h, 1.0)?;
    let step = ((area.w * area.h) as f64 / WORK_PX as f64).sqrt().ceil().max(1.0) as usize;
    let (sw, sh) = (area.w.div_ceil(step), area.h.div_ceil(step));
    let mut small = RgbImage::new(sw, sh);
    let mut now = vec![0.0f32; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let (mut c, mut m, mut n) = ([0.0f32; 3], 0.0f32, 0.0f32);
            for py in area.y0 + y * step..(area.y0 + (y + 1) * step).min(area.y0 + area.h) {
                for px in area.x0 + x * step..(area.x0 + (x + 1) * step).min(area.x0 + area.w) {
                    let q = img.data[py * w + px];
                    for k in 0..3 {
                        c[k] += q[k].clamp(0.0, 1.0);
                    }
                    m += matte[py * w + px];
                    n += 1.0;
                }
            }
            small.px[y * sw + x] = c.map(|v| v / n.max(1.0));
            now[y * sw + x] = m / n.max(1.0);
        }
    }
    let d = s.distance(w, h, area, step);
    let r = s.radius_px(w, h);
    let certain = if s.add { HARD_FG } else { HARD_BG };
    let fixed: Vec<u8> = d
        .iter()
        .zip(&now)
        .map(|(d, a)| {
            if *d <= r * CORE {
                certain
            } else if *d < r {
                FREE
            } else if *a >= 0.5 {
                HARD_FG
            } else {
                HARD_BG
            }
        })
        .collect();
    let side = |label: u8| -> Vec<[f32; 3]> {
        subsample(&small.px.iter().zip(&fixed).filter(|(_, f)| **f == label).map(|(p, _)| *p).collect::<Vec<_>>(), 20_000)
    };
    let (fg, bg) = (side(HARD_FG), side(HARD_BG));
    if fg.len() < 12 || bg.len() < 12 {
        return None;
    }
    let (fg, bg) = (Gmm::fit(&fg, 4, DEFAULT_REG)?, Gmm::fit(&bg, 4, DEFAULT_REG)?);
    let (cost_fg, cost_bg) = data_costs(&small, &fg, &bg);
    let beta = contrast_beta(&small);
    let never = || false;
    let ctl = Interrupt(&never);
    let cut = grid_cut(&small, &cost_fg, &cost_bg, &fixed, |d2| 50.0 * (-beta * d2).exp(), &|| ctl.cancelled())?;
    let labels: Vec<f32> = cut.iter().map(|c| if *c { 1.0 } else { 0.0 }).collect();
    let part = Image::from_pixels(
        area.w,
        area.h,
        (0..area.h).flat_map(|y| img.data[(area.y0 + y) * w + area.x0..][..area.w].iter().copied()).collect(),
    );
    // The enlarged labels cover whole steps, so the refinement gets the area they stand for.
    let mut labels_full = neofx::matte::resize(&labels, sw, sh, sw * step, sh * step);
    if (sw * step, sh * step) != (area.w, area.h) {
        labels_full = (0..area.h).flat_map(|y| labels_full[y * sw * step..][..area.w].to_vec()).collect();
    }
    Some((area, refine(&part, &labels_full, area.w, area.h, 4, 1e-4)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A red disc of radius 40 in the middle of a green 200 × 160 picture.
    fn picture() -> Image {
        Image::from_pixels(
            200,
            160,
            (0..200 * 160)
                .map(|i| if inside(i, 40.0) { [0.8, 0.15, 0.1, 1.0] } else { [0.2, 0.6 + (i % 7) as f32 * 0.01, 0.25, 1.0] })
                .collect(),
        )
    }

    fn inside(i: usize, r: f32) -> bool {
        ((i % 200) as f32 + 0.5 - 100.0).hypot((i / 200) as f32 + 0.5 - 80.0) < r
    }

    #[test]
    fn a_plain_stroke_paints_exactly_its_shape() {
        let img = picture();
        let none = Matte::new(200, 160, vec![0.0; 200 * 160]);
        let s = Stroke { radius: 0.05, softness: 0.0, snap: false, points: vec![[0.2, 0.5], [0.8, 0.5]], ..Stroke::default() };
        let m = fix(&img, &none, std::slice::from_ref(&s));
        let sum: f32 = m.data.iter().sum();
        let want = 120.0 * 16.0 + std::f32::consts::PI * 64.0;
        assert!((sum - want).abs() < want * 0.03, "{sum} instead of {want}");
        let gone = fix(&img, &m, &[Stroke { add: false, radius: 0.06, ..s }]);
        assert!(gone.data.iter().sum::<f32>() < 1.0, "the same stroke, a little wider, takes it away");
    }

    #[test]
    fn a_careless_stroke_snaps_to_the_object_under_it() {
        let img = picture();
        let none = Matte::new(200, 160, vec![0.0; 200 * 160]);
        // The brush reaches far over the disc's edge; its middle stays on the disc.
        let s = Stroke { radius: 0.38, points: vec![[0.49, 0.5], [0.51, 0.5]], ..Stroke::default() };
        let m = fix(&img, &none, &[s]);
        let wrong = m.data.iter().enumerate().filter(|(i, a)| (**a >= 0.5) != inside(*i, 40.0)).count();
        assert!(wrong < 150, "{wrong} of 5027 pixels are wrong");
        // And taking away: a stroke on the green side leaves the disc whole.
        let all = Matte::new(200, 160, (0..200 * 160).map(|i| if inside(i, 58.0) { 1.0 } else { 0.0 }).collect());
        let ring: Vec<[f32; 2]> = (0..=40)
            .map(|k| (k as f32 / 40.0 * std::f32::consts::TAU).sin_cos())
            .map(|(s, c)| [0.5 + c * 54.0 / 200.0, 0.5 + s * 54.0 / 160.0])
            .collect();
        let m = fix(&img, &all, &[Stroke { add: false, radius: 0.13, points: ring, ..Stroke::default() }]);
        let wrong = m.data.iter().enumerate().filter(|(i, a)| (**a >= 0.5) != inside(*i, 40.0)).count();
        assert!(wrong < 200, "{wrong} of 5027 pixels are wrong");
    }

    #[test]
    fn strokes_fall_in_the_same_place_at_any_size() {
        let s = Stroke { snap: false, points: vec![[0.3, 0.4]], ..Stroke::default() };
        let share = |w: usize, h: usize| {
            let img = Image::from_pixels(w, h, vec![[0.5, 0.5, 0.5, 1.0]; w * h]);
            let e = fix(&img, &Matte::new(w, h, vec![0.0; w * h]), std::slice::from_ref(&s));
            let e = e.extent().expect("a dot");
            [e.share, e.centre[0] / w as f32, e.centre[1] / h as f32]
        };
        let (a, b) = (share(300, 200), share(1200, 800));
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.002), "{a:?} {b:?}");
    }

    #[test]
    fn odd_strokes_do_no_harm() {
        let img = picture();
        let none = Matte::new(200, 160, vec![0.0; 200 * 160]);
        for points in [vec![], vec![[f32::NAN, 0.5]], vec![[5.0, 5.0]], vec![[-0.01, -0.01], [1.01, 1.01]]] {
            for snap in [false, true] {
                let m = fix(&img, &none, &[Stroke { points: points.clone(), snap, ..Stroke::default() }]);
                assert!(m.data.iter().all(|a| a.is_finite()));
            }
        }
    }
}
