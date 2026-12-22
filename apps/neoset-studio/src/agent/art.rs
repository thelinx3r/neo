//! How NeoAgent looks: its colours run from the LINXEN magenta to the studio's blue, and they
//! move only while it is at work.

use std::f32::consts::TAU;

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::icons;
use crate::theme::{self, tokens};

/// The colour at `k` (0 to 1) from magenta to blue. Darkened so white words stay easy to read.
pub fn hue(k: f32) -> Color32 {
    let t = tokens();
    let (a, m, b) = (theme::shade(t.brand, 0.82), Color32::from_rgb(140, 92, 240), theme::shade(t.accent, 0.92));
    let k = k.clamp(0.0, 1.0);
    if k < 0.5 { a.lerp_to_gamma(m, k * 2.0) } else { m.lerp_to_gamma(b, k * 2.0 - 1.0) }
}

/// The outline of a rounded rectangle, clockwise.
fn outline(r: Rect, radius: f32) -> Vec<Pos2> {
    let q = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let corners = [
        (pos2(r.right() - q, r.top() + q), -0.25),
        (pos2(r.right() - q, r.bottom() - q), 0.0),
        (pos2(r.left() + q, r.bottom() - q), 0.25),
        (pos2(r.left() + q, r.top() + q), 0.5),
    ];
    let mut pts = Vec::with_capacity(40);
    for (c, from) in corners {
        pts.extend((0..=8).map(|i| c + Vec2::angled((from + 0.25 * i as f32 / 8.0) * TAU) * q));
    }
    pts
}

/// Fills a rounded rectangle with a colour for each place across it (0 left, 1 right).
pub fn fill(p: &egui::Painter, r: Rect, radius: f32, color: impl Fn(f32) -> Color32) {
    let pts = outline(r, radius);
    let at = |x: f32| color((x - r.left()) / r.width().max(1.0));
    let mut m = egui::Mesh::default();
    // Strips across, so a colour that goes up and down in between shows.
    let n = 24;
    let edge = |x: f32| {
        let q = radius.min(r.width() / 2.0).min(r.height() / 2.0);
        let d = (r.left() + q - x).max(x - (r.right() - q)).max(0.0);
        let cut = q - (q * q - d * d).max(0.0).sqrt();
        (r.top() + cut, r.bottom() - cut)
    };
    let mut xs: Vec<f32> = (0..=n).map(|i| r.left() + r.width() * i as f32 / n as f32).chain(pts.iter().map(|q| q.x)).collect();
    xs.sort_by(f32::total_cmp);
    for (i, x) in xs.iter().enumerate() {
        let (top, low) = edge(*x);
        m.colored_vertex(pos2(*x, top), at(*x));
        m.colored_vertex(pos2(*x, low), at(*x));
        if i > 0 {
            let k = 2 * i as u32;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(m);
}

/// A line around a rounded rectangle in NeoAgent's colours. `turn` moves them around it.
pub fn ring(p: &egui::Painter, r: Rect, radius: f32, width: f32, turn: f32, alpha: f32) {
    let pts = outline(r, radius);
    let n = pts.len();
    // Long sides are cut up so the colours can change along them.
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let steps = (a.distance(b) / 24.0).ceil().max(1.0) as usize;
        for s in 0..steps {
            let (u, v) = (a.lerp(b, s as f32 / steps as f32), a.lerp(b, (s + 1) as f32 / steps as f32));
            let angle = (u - r.center()).angle() / TAU + turn;
            let k = (angle.rem_euclid(1.0) * 2.0 - 1.0).abs();
            p.line_segment([u, v], Stroke::new(width, theme::fade(hue(k), alpha)));
        }
    }
}

/// The thin line that runs while NeoAgent is at work.
pub fn running(ui: &Ui, r: Rect) {
    let time = ui.input(|i| i.time) as f32;
    fill(ui.painter(), r, r.height() / 2.0, |x| {
        let k = ((x - time * 0.55).rem_euclid(1.0) * 2.0 - 1.0).abs();
        theme::fade(hue(k), 0.25 + 0.75 * k * k)
    });
    ui.ctx().request_repaint();
}

/// A light that passes over a place where something will appear.
pub fn shimmer(ui: &Ui, p: &egui::Painter, r: Rect, radius: f32, delay: f32) {
    let time = ui.input(|i| i.time) as f32;
    let at = ((time * 0.45 - delay).rem_euclid(1.0)) * 1.8 - 0.4;
    fill(p, r, radius, |x| {
        let k = (1.0 - ((x - at) / 0.32).abs()).max(0.0);
        theme::fade(hue(x).lerp_to_gamma(Color32::WHITE, 0.35), 0.05 + 0.20 * k * k)
    });
    ui.ctx().request_repaint();
}

/// NeoAgent's star, quietly turning its colours while at work.
pub fn star(ui: &Ui, c: Pos2, r: f32, busy: bool) {
    let time = if busy { ui.input(|i| i.time) as f32 } else { 0.0 };
    let k = if busy { 0.5 - 0.5 * (time * 2.4).cos() } else { 0.0 };
    let size = if busy { r * (0.9 + 0.12 * (time * 4.8).sin()) } else { r };
    let bright = |c: Color32| theme::shade(c, 1.2);
    icons::star(ui.painter(), c, size, bright(hue(k * 0.6)), bright(hue(1.0 - k * 0.6)));
    if busy {
        ui.ctx().request_repaint();
    }
}

/// The button that matters most: filled with NeoAgent's colours, with its star.
pub fn button(ui: &mut Ui, text: &str, width: Option<f32>, enabled: bool) -> Response {
    let t = tokens();
    let g = ui.painter().layout_no_wrap(text.to_owned(), theme::semibold(13.0), Color32::WHITE);
    let w = width.unwrap_or(g.size().x + 50.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    let hot = enabled && (resp.hovered() || resp.has_focus());
    let lift = if hot { 1.12 } else { 1.0 };
    let alpha = if enabled { 1.0 } else { 0.35 };
    fill(ui.painter(), r, 16.0, |x| theme::fade(theme::shade(hue(x), lift), alpha));
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(2.0), 18.0, Stroke::new(1.5, t.accent), StrokeKind::Outside);
    }
    let ink = theme::fade(Color32::WHITE, if enabled { 1.0 } else { 0.7 });
    let x = r.center().x - (g.size().x + 20.0) / 2.0;
    icons::star(ui.painter(), pos2(x + 6.0, r.center().y), 7.5, ink, ink);
    ui.painter().galley_with_override_text_color(pos2(x + 20.0, r.center().y - g.size().y / 2.0), g, ink);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Something to ask for with one click.
pub fn idea(ui: &mut Ui, text: &str) -> Response {
    let t = tokens();
    let g = ui.painter().layout(text.to_owned(), FontId::proportional(12.0), t.text, ui.max_rect().width() - 20.0);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(20.0, 11.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    let hot = resp.hovered() || resp.has_focus();
    let alpha = if ui.is_enabled() { 1.0 } else { 0.4 };
    ui.painter().rect_filled(r, 14.0, theme::fade(hue(0.35), if hot { 0.42 } else { 0.16 } * alpha));
    ring(ui.painter(), r.shrink(0.5), 14.0, 1.0, 0.1, if hot { 1.0 } else { 0.55 } * alpha);
    let ink = theme::fade(t.text, alpha);
    ui.painter().galley_with_override_text_color(r.center() - g.size() / 2.0, g, ink);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
