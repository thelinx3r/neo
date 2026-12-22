//! Every single item at once, on a canvas to zoom into: its groups as fields of colour, each with
//! its name above it. From afar there are only signs; names and pictures come as there is room
//! for them. What is dragged stays where it is put.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use neodag::{Command, NodeId};

use super::groups::way;
use super::{Group, Intent, MapState, Order, View, touch};
use crate::glyphs;
use crate::i18n::tr;
use crate::panels::face::Face;
use crate::shelves::Sort;
use crate::theme::{self, tokens};
use crate::widgets;

/// An item's tile, and the room it has with its name.
const TILE: Vec2 = vec2(98.0, 62.0);
const CELL: Vec2 = vec2(108.0, 90.0);
/// How many stand side by side in a group.
const ACROSS: usize = 5;
/// Above a group, for its name.
const HEAD: f32 = 58.0;
/// Between groups, and between kinds.
const APART: f32 = 34.0;
const FAR: f32 = 130.0;

fn size_of(g: &Group) -> Vec2 {
    vec2(ACROSS as f32 * CELL.x, HEAD + g.ids.len().div_ceil(ACROSS) as f32 * CELL.y)
}

/// The groups in columns, each as high as `high` allows: where each one goes, and how large it
/// all is.
fn stack(groups: &[Group], high: f32) -> (Vec<Rect>, Vec2) {
    let (mut at, mut size) = (Vec::new(), Vec2::ZERO);
    let mut x = 0.0;
    let mut y = 0.0;
    let mut last: Option<Sort> = None;
    for g in groups {
        let s = size_of(g);
        let anew = last.is_some_and(|l| l != g.sort);
        if anew || (y > 0.0 && y + s.y > high) {
            x += s.x + if anew { FAR } else { APART };
            y = 0.0;
        }
        last = Some(g.sort);
        at.push(Rect::from_min_size(pos2(x, y), s));
        size = size.max(vec2(x + s.x, y + s.y));
        y += s.y + APART;
    }
    (at, size)
}

/// As high as makes it all fit a view of this shape best.
fn fields(groups: &[Group], view: Vec2) -> Vec<Rect> {
    let odd = |high: f32| {
        let s = stack(groups, high).1;
        ((s.x / s.y.max(1.0)) / (view.x / view.y.max(1.0))).ln().abs()
    };
    let high = (3..80).map(|i| i as f32 * 180.0).min_by(|a, b| f32::total_cmp(&odd(*a), &odd(*b))).unwrap_or(2000.0);
    stack(groups, high).0
}

pub(super) fn arrange(st: &mut MapState, view: &View<'_>, room: Vec2) {
    st.at.clear();
    for (g, field) in st.groups.iter().zip(fields(&st.groups, room)) {
        for (i, id) in g.ids.iter().enumerate() {
            let auto = field.min + vec2((i % ACROSS) as f32 * CELL.x, HEAD + (i / ACROSS) as f32 * CELL.y);
            let own = view.node(id).and_then(|n| n.ui.pos).filter(|_| st.order == Order::Mine);
            st.at.insert(id.clone(), own.map_or(auto, |p| pos2(p[0], p[1])));
        }
    }
}

/// Around an item with its name.
fn cell(p: egui::Pos2) -> Rect {
    Rect::from_min_size(p, vec2(TILE.x, CELL.y - 6.0))
}

pub(super) fn show(ui: &mut Ui, st: &mut MapState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    if std::mem::take(&mut st.fit) || st.scene.size() == Vec2::ZERO {
        let b = st.at.values().fold(Rect::NOTHING, |b, p| b.union(cell(*p)));
        st.scene = Rect::from_min_max(b.min - vec2(40.0, 150.0), b.max + Vec2::splat(40.0));
    }
    let (mut rest, mut go, mut moved) = (None, None, None);
    let mut scene = st.scene;
    egui::Frame::new().fill(t.canvas).show(ui, |ui| {
        egui::Scene::new().zoom_range(0.04..=1.8).show(ui, &mut scene, |ui| {
            let zoom = ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(1.0, |x| x.scaling);
            let faded = widgets::ease(ui.ctx().animate_bool_with_time(ui.scope_id().with("canvas-faded"), st.lit.is_some(), 0.15));
            if st.order != Order::Mine {
                titles(ui, st, zoom, faded);
            }
            let wires = ui.painter().add(Shape::Noop);
            for (id, p) in &st.at {
                let faint = if st.lit.as_ref().is_some_and(|l| !l.all.contains(id)) { 0.82 * faded } else { 0.0 };
                let resp = ui.interact(cell(*p), ui.scope_id().with(("map", id)), Sense::click_and_drag());
                item(ui, view, id, *p, &resp, zoom, faint, out);
                if resp.hovered() && !resp.dragged() {
                    rest = Some(id.clone());
                }
                // Held with Shift it goes along to other views, like a card of the library.
                let d = resp.drag_delta();
                if resp.dragged() && !ui.input(|i| i.modifiers.shift) && !crate::panels::is_dragging(ui) {
                    if d != Vec2::ZERO {
                        moved = Some((id.clone(), *p + d));
                    }
                } else if touch(ui, view, id, resp, out) {
                    go = Some(id.clone());
                }
            }
            if let Some(l) = &st.lit {
                // Lines stay visible from afar.
                let mut lines = Vec::new();
                let direct = |w: &(NodeId, NodeId)| w.0 == l.of || w.1 == l.of;
                let whole = l.wires.len() <= super::MANY;
                let thin = l.wires.iter().filter(|w| direct(w)).count() > 12;
                // What is lit says enough where the lines would be a tangle.
                for (user, part) in l.wires.iter().filter(|w| whole || direct(w)) {
                    let (Some(a), Some(b)) = (st.at.get(user), st.at.get(part)) else { continue };
                    let (a, b) = (Rect::from_min_size(*a, TILE), Rect::from_min_size(*b, TILE));
                    let near = !thin && (*user == l.of || *part == l.of);
                    let color = theme::mix(glyphs::ground(view.library.color(part)), Color32::WHITE, 0.3);
                    let line = Stroke::new(if near { 2.4 } else { 1.4 } / zoom, theme::fade(color, faded * if near { 1.0 } else { 0.55 }));
                    lines.push(if a.right() < b.left() {
                        way(a.right_center(), b.left_center(), line)
                    } else {
                        way(b.right_center(), a.left_center(), line)
                    });
                }
                ui.painter().set(wires, Shape::Vec(lines));
            }
        });
    });
    st.scene = scene;
    st.rest(ui, view, rest);
    if let Some((id, p)) = moved {
        if st.order != Order::Mine {
            // From here on things stay where they are put: all of them, as they stand now.
            let cmds: Vec<Command> = st.at.iter().map(|(id, p)| Command::NodeMove { id: id.clone(), pos: [p.x, p.y] }).collect();
            out.push(Intent::Group { label: tr("Arranged the map").to_owned(), cmds, merge: None });
            st.order = Order::Mine;
            if let Some(k) = &mut st.key {
                k.order = Order::Mine;
            }
        }
        st.at.insert(id.clone(), p);
        out.push(Intent::Run { cmd: Command::NodeMove { id: id.clone(), pos: [p.x, p.y] }, merge: Some(format!("move:{id}")) });
    }
    if let Some(id) = go {
        st.go(id, ui.input(|i| i.time));
    }
}

/// The fields behind the groups with their names, and the kinds above them: readable from afar.
fn titles(ui: &Ui, st: &MapState, zoom: f32, faded: f32) {
    let t = tokens();
    // As large on the screen as words are, as far as there is room.
    let size = |px: f32, most: f32| (px / zoom / 4.0).round().clamp(4.0, most / 4.0) * 4.0;
    let mut tops: Vec<(Sort, Rect)> = Vec::new();
    for g in &st.groups {
        let field = g.ids.iter().filter_map(|id| st.at.get(id)).fold(Rect::NOTHING, |b, p| b.union(cell(*p)));
        if !field.is_finite() {
            continue;
        }
        let color = glyphs::ground(g.sign.color);
        let r = Rect::from_min_max(field.min - vec2(12.0, HEAD - 4.0), field.max + vec2(12.0, 6.0));
        ui.painter().rect_filled(r, CornerRadius::same(16), theme::mix(t.canvas, color, 0.16 * (1.0 - 0.5 * faded)));
        let s = size(13.0, 40.0);
        let ink = theme::mix(theme::mix(color, Color32::WHITE, 0.55), t.canvas, 0.5 * faded);
        let clipped = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
        clipped.text(pos2(r.left() + 14.0, r.top() + 28.0), Align2::LEFT_CENTER, tr(&g.name), theme::semibold(s), ink);
        match tops.iter_mut().find(|(sort, _)| *sort == g.sort) {
            Some((_, all)) => *all = all.union(r),
            None => tops.push((g.sort, r)),
        }
    }
    for (sort, r) in tops {
        ui.painter().text(
            r.left_top() + vec2(4.0, -14.0),
            Align2::LEFT_BOTTOM,
            tr(sort.plural()),
            theme::semibold(size(19.0, 84.0)),
            t.text,
        );
    }
}

#[allow(clippy::too_many_arguments, reason = "all of it is about one tile")]
fn item(ui: &Ui, view: &View<'_>, id: &NodeId, p: egui::Pos2, resp: &egui::Response, zoom: f32, faint: f32, out: &mut Vec<Intent>) {
    let r = Rect::from_min_size(p, TILE);
    if !ui.clip_rect().intersects(cell(p)) {
        return;
    }
    let t = tokens();
    Face::item(view, id).paint(ui, view, r, 8, faint, out);
    let line = if view.sel.item.as_deref() == Some(id.as_str()) {
        Some(Stroke::new(3.0, t.accent))
    } else {
        resp.hovered().then_some(Stroke::new(2.0 / zoom.min(1.0), Color32::WHITE))
    };
    if let Some(line) = line {
        ui.painter().rect_stroke(r, CornerRadius::same(8), line, StrokeKind::Outside);
    }
    if zoom > 0.62 {
        let name = view.node(id).map_or(id.as_str(), |n| tr(&n.name));
        let ink = theme::mix(t.text, t.canvas, faint);
        widgets::text_at(ui, pos2(r.left() + 1.0, r.bottom() + 11.0), name, FontId::proportional(12.0), ink, r.width());
    }
}
