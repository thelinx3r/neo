//! Outlines as lines: tracing a level of a distance field, walking along it, and drawing pen
//! strokes.

use std::collections::HashMap;

/// A traced outline with its length measured along the way.
#[derive(Clone, Debug)]
pub struct Path {
    points: Vec<[f32; 2]>,
    /// The distance from the start to each point.
    along: Vec<f32>,
    pub closed: bool,
}

impl Path {
    fn new(mut points: Vec<[f32; 2]>, closed: bool) -> Self {
        if closed && let Some(first) = points.first().copied() {
            points.push(first);
        }
        let mut along = Vec::with_capacity(points.len());
        let mut total = 0.0f32;
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                let q = points[i - 1];
                total += (p[0] - q[0]).hypot(p[1] - q[1]);
            }
            along.push(total);
        }
        Self { points, along, closed }
    }

    pub fn length(&self) -> f32 {
        self.along.last().copied().unwrap_or(0.0)
    }

    /// The point `s` along the path (a closed one goes round again).
    pub fn at(&self, s: f32) -> [f32; 2] {
        let total = self.length();
        if self.points.len() < 2 || total <= 0.0 {
            return self.points.first().copied().unwrap_or([0.0, 0.0]);
        }
        let s = if self.closed { s.rem_euclid(total) } else { s.clamp(0.0, total) };
        let i = self.along.partition_point(|a| *a <= s).clamp(1, self.points.len() - 1);
        let (a, b) = (self.along[i - 1], self.along[i]);
        let t = if b > a { (s - a) / (b - a) } else { 0.0 };
        let (p, q) = (self.points[i - 1], self.points[i]);
        [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]
    }

    /// The direction of travel at `s`, measured over `span` so that pixel steps do not show.
    pub fn direction(&self, s: f32, span: f32) -> [f32; 2] {
        let (a, b) = (self.at(s - span), self.at(s + span));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let n = dx.hypot(dy);
        if n > 1e-6 { [dx / n, dy / n] } else { [1.0, 0.0] }
    }
}

/// Traces where `field` crosses `level` (marching squares), longest first. Points are in pixels
/// (pixel centres at `i + 0.5`). The side below the level is on the left of the direction of
/// travel on every path, so [`Path::direction`] turned right points up the field.
pub fn contours(field: &[f32], w: usize, h: usize, level: f32, shortest: f32) -> Vec<Path> {
    if w < 2 || h < 2 || field.len() < w * h {
        return Vec::new();
    }
    // Where each segment that starts on a cell edge goes, keyed by edge: twice the pixel's index,
    // plus one for the edge downwards.
    let mut next: HashMap<usize, usize> = HashMap::new();
    let mut starts: Vec<usize> = Vec::new();
    let v = |x: usize, y: usize| field[y * w + x] - level;
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let (a, b, c, d) = (v(x, y), v(x + 1, y), v(x + 1, y + 1), v(x, y + 1));
            let case = usize::from(a < 0.0) | usize::from(b < 0.0) << 1 | usize::from(c < 0.0) << 2 | usize::from(d < 0.0) << 3;
            if case == 0 || case == 15 {
                continue;
            }
            let i = y * w + x;
            let (top, right, bottom, left) = (2 * i, 2 * (i + 1) + 1, 2 * (i + w), 2 * i + 1);
            // Each arm names where the segment ends and where it starts, the low side on its left.
            let mut put = |to: usize, from: usize| {
                next.insert(from, to);
                starts.push(from);
            };
            match case {
                1 => put(top, left),
                2 => put(right, top),
                3 => put(right, left),
                4 => put(bottom, right),
                6 => put(bottom, top),
                7 => put(bottom, left),
                8 => put(left, bottom),
                9 => put(top, bottom),
                11 => put(right, bottom),
                12 => put(left, right),
                13 => put(top, right),
                14 => put(left, top),
                5 | 10 => {
                    // A saddle: the middle of the cell decides which corners join.
                    let joined = a + b + c + d < 0.0;
                    match (case, joined) {
                        (5, true) => {
                            put(top, right);
                            put(bottom, left);
                        }
                        (5, false) => {
                            put(top, left);
                            put(bottom, right);
                        }
                        (_, true) => {
                            put(left, top);
                            put(right, bottom);
                        }
                        (_, false) => {
                            put(right, top);
                            put(left, bottom);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let place = |e: usize| -> [f32; 2] {
        let (i, down) = (e / 2, e % 2 == 1);
        let (x, y) = (i % w, i / w);
        let a = v(x, y);
        let b = if down { v(x, (y + 1).min(h - 1)) } else { v((x + 1).min(w - 1), y) };
        let t = if (a - b).abs() > 1e-9 { (a / (a - b)).clamp(0.0, 1.0) } else { 0.5 };
        if down { [x as f32 + 0.5, y as f32 + 0.5 + t] } else { [x as f32 + 0.5 + t, y as f32 + 0.5] }
    };
    // Open paths begin where nothing leads to; closed ones anywhere.
    let ends: std::collections::HashSet<usize> = next.values().copied().collect();
    let mut order: Vec<usize> = starts.iter().copied().filter(|s| !ends.contains(s)).collect();
    order.extend(&starts);
    let mut paths = Vec::new();
    for s in order {
        let mut e = s;
        let mut points = Vec::new();
        while let Some(to) = next.remove(&e) {
            points.push(place(e));
            e = to;
        }
        if points.is_empty() {
            continue;
        }
        let closed = e == s;
        if !closed {
            points.push(place(e));
        }
        let path = Path::new(points, closed);
        if path.length() >= shortest {
            paths.push(path);
        }
    }
    paths.sort_by(|a, b| b.length().total_cmp(&a.length()));
    paths
}

/// Ink on paper: how much of each pixel pen strokes cover.
#[derive(Clone, Debug)]
pub struct Ink {
    pub w: usize,
    pub h: usize,
    pub cover: Vec<f32>,
}

impl Ink {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, cover: vec![0.0; w * h] }
    }

    /// Covers pixels by a shape given as a signed distance (negative inside), looking only inside a
    /// box around `(x, y)`.
    pub fn shape(&mut self, x: f32, y: f32, reach: f32, distance: impl Fn(f32, f32) -> f32) {
        let r = reach + 1.0;
        let clip = |v: f32, n: usize| v.clamp(0.0, n as f32) as usize;
        let (x0, x1) = (clip((x - r).floor(), self.w), clip((x + r).ceil(), self.w));
        let (y0, y1) = (clip((y - r).floor(), self.h), clip((y + r).ceil(), self.h));
        for py in y0..y1 {
            for px in x0..x1 {
                let a = (0.5 - distance(px as f32 + 0.5, py as f32 + 0.5)).clamp(0.0, 1.0);
                let o = &mut self.cover[py * self.w + px];
                *o = o.max(a);
            }
        }
    }

    /// Draws a stroke through `points` (`x, y, radius`), round at every joint.
    pub fn stroke(&mut self, points: &[[f32; 3]]) {
        for s in points.windows(2) {
            let ([ax, ay, ar], [bx, by, br]) = (s[0], s[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = (dx * dx + dy * dy).max(1e-9);
            let reach = len2.sqrt() * 0.5 + ar.max(br);
            self.shape((ax + bx) * 0.5, (ay + by) * 0.5, reach, |x, y| {
                let t = (((x - ax) * dx + (y - ay) * dy) / len2).clamp(0.0, 1.0);
                (x - ax - dx * t).hypot(y - ay - dy * t) - (ar + (br - ar) * t)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cone(w: usize, h: usize) -> Vec<f32> {
        (0..w * h).map(|i| ((i % w) as f32 + 0.5 - w as f32 / 2.0).hypot((i / w) as f32 + 0.5 - h as f32 / 2.0)).collect()
    }

    #[test]
    fn a_level_of_a_cone_is_one_closed_circle_seen_from_inside_on_the_left() {
        let f = cone(100, 80);
        let c = contours(&f, 100, 80, 20.0, 5.0);
        assert_eq!(c.len(), 1);
        assert!(c[0].closed);
        assert!((c[0].length() - 2.0 * std::f32::consts::PI * 20.0).abs() < 2.0, "{}", c[0].length());
        for k in 0..12 {
            let s = k as f32 * 10.0;
            let p = c[0].at(s);
            assert!(((p[0] - 50.0).hypot(p[1] - 40.0) - 20.0).abs() < 0.2);
            // Turned right (y points down), the direction of travel points away from the centre.
            let d = c[0].direction(s, 2.0);
            let out = [-d[1], d[0]];
            let away = [(p[0] - 50.0) / 20.0, (p[1] - 40.0) / 20.0];
            assert!(out[0] * away[0] + out[1] * away[1] > 0.95, "at {s}: {out:?} against {away:?}");
        }
    }

    #[test]
    fn an_outline_cut_by_the_frame_is_open() {
        let f = cone(100, 30);
        let c = contours(&f, 100, 30, 25.0, 5.0);
        assert_eq!(c.len(), 2, "the circle leaves the frame at the top and at the bottom");
        assert!(c.iter().all(|p| !p.closed));
    }

    #[test]
    fn a_stroke_covers_its_width() {
        let mut ink = Ink::new(60, 20);
        ink.stroke(&[[10.0, 10.0, 2.5], [50.0, 10.0, 2.5]]);
        let column: f32 = (0..20).map(|y| ink.cover[y * 60 + 30]).sum();
        assert!((column - 5.0).abs() < 0.1, "{column}");
    }
}
