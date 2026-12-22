//! What the signs are drawn with: a few shapes on a square of 24 by 24, in the tones of a tile.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, epaint, vec2};

use crate::theme;

/// Line widths: thin, normal and bold.
pub const N: f32 = 1.15;
pub const W: f32 = 1.75;
pub const B: f32 = 2.5;

/// A point on the square.
pub type P = (f32, f32);

/// The tones a sign is drawn in, so it fits whatever colour its tile has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Ink,
    /// Halfway between the ink and the tile.
    Soft,
    /// Just off the tile.
    Faint,
    /// The tile itself: cuts a hole into what is there.
    Back,
    /// One of the effect's own colours (ink, where it has none).
    Tint(usize),
    Rgb(u8, u8, u8),
}

/// Collects the shapes of one sign.
pub struct Pen<'a> {
    pub ink: Color32,
    pub back: Color32,
    /// The colours the effect works with, as it is set.
    pub tints: &'a [Color32],
    center: Pos2,
    unit: f32,
    pub out: Vec<Shape>,
}

impl<'a> Pen<'a> {
    pub fn new(r: Rect, ink: Color32, back: Color32, tints: &'a [Color32]) -> Self {
        Self { ink, back, tints, center: r.center(), unit: r.width().min(r.height()) / 24.0, out: Vec::new() }
    }

    fn at(&self, (x, y): P) -> Pos2 {
        self.center + vec2(x - 12.0, y - 12.0) * self.unit
    }

    fn rect(&self, [x0, y0, x1, y1]: [f32; 4]) -> Rect {
        Rect::from_min_max(self.at((x0, y0)), self.at((x1, y1)))
    }

    pub fn color(&self, t: Tone) -> Color32 {
        match t {
            Tone::Ink => self.ink,
            Tone::Soft => theme::mix(self.back, self.ink, 0.55),
            Tone::Faint => theme::mix(self.back, self.ink, 0.28),
            Tone::Back => self.back,
            Tone::Tint(i) => self.tints.get(i).copied().unwrap_or_else(|| theme::mix(self.back, self.ink, [1.0, 0.55, 0.78, 0.35][i % 4])),
            Tone::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        }
    }

    fn stroke(&self, t: Tone, w: f32) -> Stroke {
        Stroke::new((w * self.unit).max(0.6), self.color(t))
    }

    fn path(&mut self, t: Tone, w: f32, pts: Vec<Pos2>) {
        let pts = apart(pts, false);
        let s = self.stroke(t, w);
        // Round ends.
        if s.width > 1.2 {
            for q in [pts.first(), pts.last()].into_iter().flatten() {
                self.out.push(Shape::circle_filled(*q, s.width / 2.0, s.color));
            }
        }
        self.out.push(Shape::line(pts, s));
    }

    /// A line through `pts`.
    pub fn line(&mut self, t: Tone, w: f32, pts: &[P]) {
        let pts = pts.iter().map(|q| self.at(*q)).collect();
        self.path(t, w, pts);
    }

    /// A closed line through `pts`.
    pub fn shut(&mut self, t: Tone, w: f32, pts: &[P]) {
        let s = self.stroke(t, w);
        self.around_edge(pts.iter().map(|q| self.at(*q)).collect(), s);
    }

    /// A closed line, in pieces between corners so sharp that egui would draw a spike there.
    fn around_edge(&mut self, pts: Vec<Pos2>, s: Stroke) {
        let pts = apart(pts, true);
        let n = pts.len();
        let turn = |i: usize| {
            let at = |k: usize| pts.get((i + k) % n.max(1)).copied().unwrap_or_default();
            (at(1) - at(0)).normalized().dot((at(2) - at(1)).normalized())
        };
        // Corner `i + 1` is sharp.
        let sharp: Vec<usize> = (0..n).filter(|i| turn(*i) < -0.5).map(|i| (i + 1) % n).collect();
        let Some(&first) = sharp.first() else {
            self.out.push(Shape::closed_line(pts, s));
            return;
        };
        let mut piece = Vec::new();
        for i in (first..=first + n).map(|i| i % n) {
            piece.extend(pts.get(i).copied());
            if piece.len() > 1 && sharp.contains(&i) {
                self.out.push(Shape::line(std::mem::take(&mut piece), s));
                piece.extend(pts.get(i).copied());
            }
        }
    }

    /// A filled shape without dents.
    pub fn fill(&mut self, t: Tone, pts: &[P]) {
        let c = self.color(t);
        self.out.push(Shape::convex_polygon(apart(pts.iter().map(|q| self.at(*q)).collect(), true), c, Stroke::NONE));
    }

    /// A filled shape whose every edge can be seen from `mid`.
    pub fn fan(&mut self, t: Tone, mid: P, pts: &[P]) {
        let c = self.color(t);
        let mut m = epaint::Mesh::default();
        m.colored_vertex(self.at(mid), c);
        for q in pts {
            m.colored_vertex(self.at(*q), c);
        }
        let n = pts.len() as u32;
        for i in 0..n {
            m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
        }
        self.out.push(Shape::mesh(m));
        // Smooth edges.
        let edge = pts.iter().map(|q| self.at(*q)).collect();
        self.around_edge(edge, Stroke::new((0.35 * self.unit).clamp(0.5, 1.5), c));
    }

    /// A curve with two handles.
    pub fn curve(&mut self, t: Tone, w: f32, [a, b, c, d]: [P; 4]) {
        let mix = |k: f32| {
            let j = 1.0 - k;
            let f = |a: f32, b: f32, c: f32, d: f32| j * j * j * a + 3.0 * j * j * k * b + 3.0 * j * k * k * c + k * k * k * d;
            (f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1))
        };
        let pts = (0..=18).map(|i| self.at(mix(i as f32 / 18.0))).collect();
        self.path(t, w, pts);
    }

    /// Part of an ellipse, in degrees clockwise from the right.
    pub fn arc(&mut self, t: Tone, w: f32, (x, y): P, (rx, ry): P, from: f32, to: f32) {
        let n = ((to - from).abs() / 9.0).ceil().max(4.0) as usize;
        let at = |i: usize| (from + (to - from) * i as f32 / n as f32).to_radians();
        let pts = (0..=n).map(|i| self.at((x + rx * at(i).cos(), y + ry * at(i).sin()))).collect();
        self.path(t, w, pts);
    }

    pub fn ring(&mut self, t: Tone, w: f32, c: P, r: f32) {
        let s = self.stroke(t, w);
        self.out.push(Shape::circle_stroke(self.at(c), r * self.unit, s));
    }

    pub fn disc(&mut self, t: Tone, c: P, r: f32) {
        self.out.push(Shape::circle_filled(self.at(c), r * self.unit, self.color(t)));
    }

    /// Part of a disc, in degrees.
    pub fn slice(&mut self, t: Tone, (x, y): P, r: f32, from: f32, to: f32) {
        let pts: Vec<P> =
            (0..=24).map(|i| (from + (to - from) * i as f32 / 24.0).to_radians()).map(|a| (x + r * a.cos(), y + r * a.sin())).collect();
        self.fill(t, &pts);
    }

    /// A filled box: left, top, right, bottom.
    pub fn slab(&mut self, t: Tone, r: [f32; 4], round: f32) {
        self.out.push(Shape::rect_filled(self.rect(r), self.corner(round), self.color(t)));
    }

    /// The outline of a box.
    pub fn frame(&mut self, t: Tone, w: f32, r: [f32; 4], round: f32) {
        let s = self.stroke(t, w);
        self.out.push(Shape::rect_stroke(self.rect(r), self.corner(round), s, StrokeKind::Middle));
    }

    fn corner(&self, round: f32) -> CornerRadius {
        CornerRadius::same((round * self.unit).round().clamp(0.0, 255.0) as u8)
    }

    /// A wave from left to right along `y`.
    pub fn wave(&mut self, t: Tone, w: f32, (x0, x1): P, y: f32, high: f32, turns: f32) {
        let pts = (0..=30)
            .map(|i| i as f32 / 30.0)
            .map(|k| self.at((x0 + (x1 - x0) * k, y - high * (k * turns * std::f32::consts::TAU).sin())))
            .collect();
        self.path(t, w, pts);
    }

    /// A wave from top to bottom along `x`.
    pub fn wave_down(&mut self, t: Tone, w: f32, (y0, y1): P, x: f32, wide: f32, turns: f32) {
        let pts = (0..=30)
            .map(|i| i as f32 / 30.0)
            .map(|k| self.at((x + wide * (k * turns * std::f32::consts::TAU).sin(), y0 + (y1 - y0) * k)))
            .collect();
        self.path(t, w, pts);
    }

    /// A spiral out of `c`, up to `r` wide.
    pub fn spiral(&mut self, t: Tone, w: f32, (x, y): P, r: f32, turns: f32, start: f32) {
        let n = (turns * 24.0) as usize;
        let pts = (0..=n)
            .map(|i| i as f32 / n as f32)
            .map(|k| {
                let a = start.to_radians() + k * turns * std::f32::consts::TAU;
                self.at((x + r * k * a.cos(), y + r * k * a.sin()))
            })
            .collect();
        self.path(t, w, pts);
    }

    /// Rays around a middle.
    pub fn rays(&mut self, t: Tone, w: f32, (x, y): P, near: f32, far: f32, n: usize, start: f32) {
        for i in 0..n {
            let a = start.to_radians() + i as f32 * std::f32::consts::TAU / n as f32;
            self.line(t, w, &[(x + near * a.cos(), y + near * a.sin()), (x + far * a.cos(), y + far * a.sin())]);
        }
    }

    /// A star with `n` points, `near` and `far` from its middle.
    pub fn star(&mut self, t: Tone, c: P, near: f32, far: f32, n: usize) {
        self.fan(t, c, &star(c, near, far, n));
    }

    /// An arrow from `a` to `b`.
    pub fn arrow(&mut self, t: Tone, w: f32, a: P, b: P) {
        self.line(t, w, &[a, b]);
        let d = Vec2::new(b.0 - a.0, b.1 - a.1).normalized() * (1.2 + w);
        let side = egui::emath::Rot2::from_angle(2.45);
        let (p, q) = (side * d, side.inverse() * d);
        self.line(t, w, &[(b.0 + p.x, b.1 + p.y), b, (b.0 + q.x, b.1 + q.y)]);
    }

    /// A drop with its tip at the top.
    pub fn drop(&self, (x, y): P, r: f32) -> Vec<P> {
        let mut pts = vec![(x, y - 2.0 * r)];
        pts.extend((0..=20).map(|i| (-32.0 + 244.0 * i as f32 / 20.0f32).to_radians()).map(|a| (x + r * a.cos(), y + r * a.sin())));
        pts
    }

    /// Head and shoulders, `s` times as big as they are with the head at `top`.
    pub fn person(&mut self, t: Tone, (x, top): P, s: f32) {
        self.disc(t, (x, top + 2.6 * s), 2.6 * s);
        self.fill(t, &shoulders((x, top), s, 0.0));
    }

    /// The outline of head and shoulders, `out` away from them.
    pub fn around(&mut self, t: Tone, w: f32, c: P, s: f32, out: f32) {
        self.shut(t, w, &outline(c, s, out));
    }

    /// Everything within that outline.
    pub fn within(&mut self, t: Tone, c: P, s: f32, out: f32) {
        self.fan(t, (c.0, c.1 + 6.2 * s), &outline(c, s, out));
    }
}

/// Leaves out points that nearly fall together: egui would draw a spike there.
fn apart(mut pts: Vec<Pos2>, closed: bool) -> Vec<Pos2> {
    pts.dedup_by(|b, a| a.distance(*b) < 0.3);
    if closed && pts.len() > 2 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.distance(*b) < 0.3) {
        pts.pop();
    }
    pts
}

/// The corners of a star.
pub fn star((x, y): P, near: f32, far: f32, n: usize) -> Vec<P> {
    (0..2 * n)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / n as f32;
            let r = if i % 2 == 0 { far } else { near };
            (x + r * a.cos(), y + r * a.sin())
        })
        .collect()
}

fn shoulders((x, top): P, s: f32, out: f32) -> Vec<P> {
    let base = top + 10.4 * s;
    let mut pts: Vec<P> = (0..=20)
        .map(|i| (180.0 + 180.0 * i as f32 / 20.0f32).to_radians())
        .map(|a| (x + (4.8 * s + out) * a.cos(), base + (4.4 * s + out) * a.sin()))
        .collect();
    if out > 0.0 {
        pts.push((x + 4.8 * s + out, base + out));
        pts.push((x - 4.8 * s - out, base + out));
    }
    pts
}

/// Head and shoulders in one line, clockwise from the lower left.
fn outline((x, top): P, s: f32, out: f32) -> Vec<P> {
    let (r, head) = (2.6 * s + out, top + 2.6 * s);
    let body = shoulders((x, top), s, out);
    // The head joins the shoulders where the two shapes meet.
    let below = |q: &P| (q.0 - x).hypot(q.1 - head) > r;
    let mut pts: Vec<P> = body.iter().copied().take(21).filter(|q| q.0 <= x && below(q)).collect();
    let neck = pts.last().copied().unwrap_or((x - 1.0, head + r));
    let a = (neck.1 - head).atan2(neck.0 - x).to_degrees().max(100.0);
    pts.extend((0..=24).map(|i| (a + (540.0 - 2.0 * a) * i as f32 / 24.0).to_radians()).map(|a| (x + r * a.cos(), head + r * a.sin())));
    pts.extend(body.iter().copied().take(21).filter(|q| q.0 >= x && below(q)));
    pts.extend(body.iter().copied().skip(21));
    pts
}
