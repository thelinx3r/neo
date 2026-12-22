//! The studio's icons, drawn with lines and shapes so they are crisp at any size and always
//! there (a font may lack a symbol). Each fits a square and takes one colour.

use std::f32::consts::{PI, TAU};

use eframe::egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::theme::{self, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Eye,
    EyeOff,
    /// Light up what a block changes.
    Light,
    /// A setting that could become a control / that follows one.
    Diamond,
    DiamondFull,
    Reset,
    Grip,
    Right,
    Down,
    Plus,
    Minus,
    Close,
    Dots,
    Star,
    StarFull,
    Link,
    Undo,
    Redo,
    Search,
    Picture,
    Save,
    Compare,
    Sequence,
    Parallel,
    Flag,
    Dice,
    Filter,
    Check,
    Trash,
    Copy,
    Up,
    Grid,
    Wires,
    Sun,
    Moon,
    /// NeoAgent's four-pointed star.
    Spark,
    Send,
    Stop,
    Cog,
    /// The subject of the picture.
    Subject,
    Brush,
    Play,
    Pause,
    /// Back to the first step.
    First,
    Previous,
    Next,
    /// Two things change places.
    Swap,
}

/// Draws `icon` in `r` (its shorter side counts).
pub fn paint(p: &Painter, icon: Icon, r: Rect, color: Color32) {
    let s = r.width().min(r.height());
    let c = r.center();
    let u = s / 16.0;
    let at = |x: f32, y: f32| pos2(c.x + (x - 8.0) * u, c.y + (y - 8.0) * u);
    let st = Stroke::new((1.35 * u).max(1.0), color);
    let line = |pts: &[(f32, f32)]| p.add(Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), st));
    let fill = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|(x, y)| at(*x, *y)).collect(), color, Stroke::NONE));
    };
    let arc = |cx: f32, cy: f32, rad: f32, from: f32, to: f32| {
        let n = 20;
        let pts = (0..=n)
            .map(|i| {
                let a = from + (to - from) * i as f32 / n as f32;
                at(cx + rad * a.cos(), cy + rad * a.sin())
            })
            .collect();
        p.add(Shape::line(pts, st))
    };
    match icon {
        Icon::Eye | Icon::EyeOff => {
            let lid = |k: f32| (0..=14).map(|i| i as f32 / 14.0).map(|t| at(1.5 + 13.0 * t, 8.0 + k * (PI * t).sin())).collect::<Vec<_>>();
            p.add(Shape::line(lid(-4.4), st));
            p.add(Shape::line(lid(4.4), st));
            if icon == Icon::Eye {
                p.circle_filled(at(8.0, 8.0), 2.1 * u, color);
            } else {
                line(&[(3.0, 13.2), (13.0, 2.8)]);
            }
        }
        Icon::Light => {
            // A light bulb.
            arc(8.0, 6.4, 4.3, PI * 0.76, PI * 2.24);
            line(&[(4.95, 9.4), (6.1, 10.9), (9.9, 10.9), (11.05, 9.4)]);
            line(&[(6.3, 12.6), (9.7, 12.6)]);
            line(&[(7.1, 14.2), (8.9, 14.2)]);
        }
        Icon::Diamond | Icon::DiamondFull => {
            let pts = vec![at(8.0, 3.2), at(12.8, 8.0), at(8.0, 12.8), at(3.2, 8.0)];
            let fill = if icon == Icon::DiamondFull { color } else { Color32::TRANSPARENT };
            p.add(Shape::convex_polygon(pts, fill, st));
        }
        Icon::Reset => {
            arc(8.0, 8.4, 4.9, -PI * 0.86, PI * 0.72);
            line(&[(3.0, 2.8), (3.4, 6.4), (7.0, 6.0)]);
        }
        Icon::Undo => {
            line(&[(6.0, 3.0), (2.8, 6.2), (6.0, 9.4)]);
            line(&[(2.8, 6.2), (9.6, 6.2)]);
            arc(9.6, 9.6, 3.4, -PI * 0.5, PI * 0.5);
        }
        Icon::Redo => {
            line(&[(10.0, 3.0), (13.2, 6.2), (10.0, 9.4)]);
            line(&[(13.2, 6.2), (6.4, 6.2)]);
            arc(6.4, 9.6, 3.4, -PI * 0.5, -PI * 1.5);
        }
        Icon::Grip => {
            for x in [6.0, 10.0] {
                for y in [4.0, 8.0, 12.0] {
                    p.circle_filled(at(x, y), 1.05 * u, color);
                }
            }
        }
        Icon::Right => {
            line(&[(6.2, 4.0), (10.2, 8.0), (6.2, 12.0)]);
        }
        Icon::Down => {
            line(&[(4.0, 6.2), (8.0, 10.2), (12.0, 6.2)]);
        }
        Icon::Up => {
            line(&[(4.0, 9.8), (8.0, 5.8), (12.0, 9.8)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.2), (8.0, 12.8)]);
            line(&[(3.2, 8.0), (12.8, 8.0)]);
        }
        Icon::Minus => {
            line(&[(3.2, 8.0), (12.8, 8.0)]);
        }
        Icon::Close => {
            line(&[(4.2, 4.2), (11.8, 11.8)]);
            line(&[(11.8, 4.2), (4.2, 11.8)]);
        }
        Icon::Check => {
            line(&[(3.2, 8.4), (6.6, 11.8), (12.8, 4.6)]);
        }
        Icon::Dots => {
            for x in [3.6, 8.0, 12.4] {
                p.circle_filled(at(x, 8.0), 1.2 * u, color);
            }
        }
        Icon::Star | Icon::StarFull => {
            let pts: Vec<Pos2> = (0..10)
                .map(|i| {
                    let a = -PI / 2.0 + i as f32 * PI / 5.0;
                    let rad = if i % 2 == 0 { 6.2 } else { 2.7 };
                    at(8.0 + rad * a.cos(), 8.5 + rad * a.sin())
                })
                .collect();
            if icon == Icon::StarFull {
                // A star is not convex: fill it as triangles around its middle.
                for i in 0..10 {
                    p.add(Shape::convex_polygon(vec![at(8.0, 8.5), pts[i], pts[(i + 1) % 10]], color, Stroke::new(0.5, color)));
                }
            }
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Link => {
            p.rect_stroke(Rect::from_min_max(at(1.8, 5.6), at(8.6, 10.4)), 2.4 * u, st, StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(at(7.4, 5.6), at(14.2, 10.4)), 2.4 * u, st, StrokeKind::Middle);
        }
        Icon::Search => {
            p.circle_stroke(at(7.0, 7.0), 4.0 * u, st);
            line(&[(10.0, 10.0), (13.6, 13.6)]);
        }
        Icon::Picture => {
            p.rect_stroke(Rect::from_min_max(at(2.0, 3.2), at(14.0, 12.8)), 1.4 * u, st, StrokeKind::Middle);
            line(&[(2.6, 11.6), (6.2, 7.6), (8.6, 10.2), (10.4, 8.4), (13.4, 11.4)]);
            p.circle_filled(at(10.8, 5.9), 1.1 * u, color);
        }
        Icon::Save => {
            line(&[(8.0, 2.4), (8.0, 9.6)]);
            line(&[(5.0, 6.8), (8.0, 9.8), (11.0, 6.8)]);
            line(&[(2.8, 9.8), (2.8, 13.2), (13.2, 13.2), (13.2, 9.8)]);
        }
        Icon::Compare => {
            p.rect_stroke(Rect::from_min_max(at(2.0, 3.6), at(14.0, 12.4)), 1.2 * u, st, StrokeKind::Middle);
            p.rect_filled(Rect::from_min_max(at(8.0, 3.6), at(14.0, 12.4)), 0.0, theme::fade(color, 0.55));
            line(&[(8.0, 1.8), (8.0, 14.2)]);
        }
        Icon::Sequence => {
            line(&[(1.6, 8.0), (4.0, 8.0)]);
            p.rect_stroke(Rect::from_min_max(at(4.0, 6.0), at(7.2, 10.0)), 0.8 * u, st, StrokeKind::Middle);
            line(&[(7.2, 8.0), (9.2, 8.0)]);
            p.rect_stroke(Rect::from_min_max(at(9.2, 6.0), at(12.4, 10.0)), 0.8 * u, st, StrokeKind::Middle);
            line(&[(12.4, 8.0), (14.6, 8.0)]);
        }
        Icon::Parallel => {
            p.rect_stroke(Rect::from_min_max(at(6.0, 2.4), at(10.4, 6.4)), 0.8 * u, st, StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(at(6.0, 9.6), at(10.4, 13.6)), 0.8 * u, st, StrokeKind::Middle);
            line(&[(6.0, 4.4), (3.4, 4.4), (3.4, 11.6), (6.0, 11.6)]);
            line(&[(10.4, 4.4), (12.8, 4.4), (12.8, 11.6), (10.4, 11.6)]);
            line(&[(1.4, 8.0), (3.4, 8.0)]);
            line(&[(12.8, 8.0), (14.8, 8.0)]);
        }
        Icon::Flag => {
            line(&[(4.0, 14.0), (4.0, 2.6), (12.4, 2.6), (10.0, 5.8), (12.4, 9.0), (4.0, 9.0)]);
        }
        Icon::Dice => {
            p.rect_stroke(Rect::from_min_max(at(2.8, 2.8), at(13.2, 13.2)), 2.0 * u, st, StrokeKind::Middle);
            for (x, y) in [(5.6, 5.6), (10.4, 5.6), (8.0, 8.0), (5.6, 10.4), (10.4, 10.4)] {
                p.circle_filled(at(x, y), 1.05 * u, color);
            }
        }
        Icon::Filter => {
            line(&[(2.6, 4.6), (13.4, 4.6)]);
            line(&[(4.8, 8.2), (11.2, 8.2)]);
            line(&[(6.8, 11.8), (9.2, 11.8)]);
        }
        Icon::Trash => {
            line(&[(2.8, 4.4), (13.2, 4.4)]);
            line(&[(6.0, 4.2), (6.4, 2.4), (9.6, 2.4), (10.0, 4.2)]);
            line(&[(4.2, 4.6), (4.9, 13.6), (11.1, 13.6), (11.8, 4.6)]);
        }
        Icon::Copy => {
            p.rect_stroke(Rect::from_min_max(at(2.6, 2.6), at(10.0, 10.0)), 1.2 * u, st, StrokeKind::Middle);
            line(&[(12.2, 6.0), (13.4, 6.0), (13.4, 13.4), (6.0, 13.4), (6.0, 12.2)]);
        }
        Icon::Grid => {
            for (x, y) in [(2.6, 2.6), (9.0, 2.6), (2.6, 9.0), (9.0, 9.0)] {
                p.rect_stroke(Rect::from_min_size(at(x, y), Vec2::splat(4.6 * u)), 0.8 * u, st, StrokeKind::Middle);
            }
        }
        Icon::Wires => {
            for (x, y) in [(3.6, 4.0), (3.6, 12.0), (12.4, 8.0)] {
                p.circle_stroke(at(x, y), 1.9 * u, st);
            }
            line(&[(5.4, 4.6), (8.0, 5.0), (9.0, 7.4), (10.5, 7.9)]);
            line(&[(5.4, 11.4), (8.0, 11.0), (9.0, 8.6), (10.5, 8.1)]);
        }
        Icon::Sun => {
            p.circle_stroke(at(8.0, 8.0), 3.0 * u, st);
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                let (x, y) = (a.cos(), a.sin());
                line(&[(8.0 + x * 5.0, 8.0 + y * 5.0), (8.0 + x * 6.6, 8.0 + y * 6.6)]);
            }
        }
        Icon::Play => fill(&[(5.0, 3.0), (13.0, 8.0), (5.0, 13.0)]),
        Icon::Pause => {
            fill(&[(4.2, 3.2), (6.8, 3.2), (6.8, 12.8), (4.2, 12.8)]);
            fill(&[(9.2, 3.2), (11.8, 3.2), (11.8, 12.8), (9.2, 12.8)]);
        }
        Icon::First => {
            fill(&[(12.4, 3.4), (12.4, 12.6), (5.4, 8.0)]);
            line(&[(3.8, 3.6), (3.8, 12.4)]);
        }
        Icon::Previous => {
            line(&[(9.8, 3.6), (5.4, 8.0), (9.8, 12.4)]);
        }
        Icon::Next => {
            line(&[(6.2, 3.6), (10.6, 8.0), (6.2, 12.4)]);
        }
        Icon::Swap => {
            line(&[(2.6, 5.4), (13.0, 5.4)]);
            line(&[(10.2, 2.8), (13.0, 5.4), (10.2, 8.0)]);
            line(&[(13.4, 10.6), (3.0, 10.6)]);
            line(&[(5.8, 8.0), (3.0, 10.6), (5.8, 13.2)]);
        }
        Icon::Subject => {
            // Someone in a frame of which only the corners are drawn.
            p.circle_stroke(at(8.0, 6.3), 2.2 * u, st);
            arc(8.0, 13.6, 4.2, -PI * 0.97, -PI * 0.03);
            for (x, y, dx, dy) in [(1.8, 1.8, 1.0, 1.0), (14.2, 1.8, -1.0, 1.0), (1.8, 14.2, 1.0, -1.0), (14.2, 14.2, -1.0, -1.0)] {
                line(&[(x + dx * 2.6, y), (x, y), (x, y + dy * 2.6)]);
            }
        }
        Icon::Brush => {
            line(&[(13.6, 2.4), (7.6, 8.4)]);
            line(&[(12.0, 1.8), (6.4, 7.6), (8.4, 9.6), (14.2, 4.0)]);
            line(&[(6.4, 7.6), (4.2, 8.6), (3.6, 11.4), (2.0, 13.4), (5.6, 13.0), (7.8, 11.8), (8.4, 9.6)]);
        }
        Icon::Moon => {
            arc(8.0, 8.0, 5.4, PI * 0.5 - 0.7, PI * 1.5 + 0.35);
            arc(10.8, 6.6, 4.8, PI * 0.68, PI * 1.30);
        }
        Icon::Spark => {
            star(p, at(7.2, 8.8), 6.2 * u, color, color);
            star(p, at(12.9, 3.4), 2.6 * u, color, color);
        }
        Icon::Send => {
            line(&[(8.0, 13.2), (8.0, 3.2)]);
            line(&[(3.8, 7.2), (8.0, 3.0), (12.2, 7.2)]);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(at(4.2, 4.2), at(11.8, 11.8)), 1.5 * u, color);
        }
        Icon::Cog => {
            for (y, x) in [(4.2, 10.4), (8.0, 5.4), (11.8, 9.2)] {
                line(&[(2.4, y), (x - 1.8, y)]);
                line(&[(x + 1.8, y), (13.6, y)]);
                p.circle_stroke(at(x, y), 1.7 * u, st);
            }
        }
    }
}

/// A star with four points and hollow sides, from one colour at its left to another at its right.
pub fn star(p: &Painter, c: Pos2, r: f32, left: Color32, right: Color32) {
    let n = 48;
    let edge: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = i as f32 * TAU / n as f32;
            let (x, y) = (a.cos(), a.sin());
            // An astroid, a little fuller so it reads at small sizes.
            c + vec2(x.abs().powf(2.5).copysign(x), y.abs().powf(2.5).copysign(y)) * r
        })
        .collect();
    let mix = |x: f32| left.lerp_to_gamma(right, ((x - c.x) / (2.0 * r) + 0.5).clamp(0.0, 1.0));
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, mix(c.x));
    for q in &edge {
        m.colored_vertex(*q, mix(q.x));
    }
    for i in 0..n as u32 {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32);
    }
    p.add(m);
    // Smooth edges.
    p.add(Shape::closed_line(edge, Stroke::new(0.6, mix(c.x))));
}

/// How an icon button looks when nothing points at it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weight {
    #[default]
    Normal,
    /// Barely there until pointed at.
    Faint,
    /// On: in the accent colour.
    On,
}

/// A frameless button showing an icon. `name` is what it does: its tooltip and its accessible
/// name.
pub fn button(ui: &mut Ui, icon: Icon, side: f32, name: &str, weight: Weight) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    in_place(ui, icon, rect, &resp, name, weight);
    resp.on_hover_text(name)
}

/// A button with an icon and a word beside it.
pub fn worded(ui: &mut Ui, icon: Icon, word: &str, tip: &str, on: bool) -> Response {
    let t = tokens();
    let ink = if on { t.accent_text } else { t.text_dim };
    let g = ui.painter().layout_no_wrap(word.to_owned(), egui::FontId::proportional(12.0), ink);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 34.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, word));
    let hot = resp.hovered() || resp.has_focus();
    let fill = if on { t.accent } else { theme::fade(Color32::WHITE, if hot { 0.10 } else { 0.0 }) };
    ui.painter().rect_filled(rect, CornerRadius::same(t.radius), fill);
    let ink = if hot && !on { t.text } else { ink };
    paint(ui.painter(), icon, Rect::from_center_size(pos2(rect.left() + 15.0, rect.center().y), Vec2::splat(15.0)), ink);
    ui.painter().galley_with_override_text_color(pos2(rect.left() + 26.0, rect.center().y - g.size().y / 2.0), g, ink);
    resp.on_hover_text(tip)
}

/// [`button`] at a given place, taking no room in the layout.
pub fn button_at(ui: &Ui, id: egui::Id, icon: Icon, rect: Rect, name: &str, weight: Weight) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    in_place(ui, icon, rect, &resp, name, weight);
    resp.on_hover_text(name)
}

fn in_place(ui: &Ui, icon: Icon, rect: Rect, resp: &Response, name: &str, weight: Weight) {
    let t = tokens();
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if !ui.is_rect_visible(rect) {
        return;
    }
    if enabled && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(rect, CornerRadius::same(t.radius_sm), theme::fade(Color32::WHITE, 0.10));
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(t.radius_sm), Stroke::new(1.0, t.accent), StrokeKind::Inside);
    }
    let color = match (enabled, resp.hovered(), weight) {
        (false, _, _) => theme::fade(t.text_faint, 0.5),
        (_, _, Weight::On) => t.accent,
        (_, true, _) => t.text,
        (_, _, Weight::Normal) => t.icon,
        (_, _, Weight::Faint) => theme::fade(t.text_faint, 0.75),
    };
    let side = (rect.width().min(rect.height()) * 0.72).min(18.0);
    paint(ui.painter(), icon, Rect::from_center_size(rect.center(), vec2(side, side)), color);
}
