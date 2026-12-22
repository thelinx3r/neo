//! What one item is made of, step by step down to the basics, and where it is used. Everything
//! else is put away.

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use neodag::{Graph, Mode, Node, NodeId};

use super::groups::way;
use super::{MapState, View, kind_line, touch};
use crate::glyphs;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::face::Face;
use crate::panels::{Intent, Peek, ThumbKey, item_menu, sort_of, want_thumb};
use crate::shelves::Sort;
use crate::theme::{self, tokens};
use crate::widgets;

/// The card of the item itself.
const SIDE: f32 = 272.0;
/// Between the steps: room for the lines.
const GAP: f32 = 46.0;

/// One part at one place: something used twice is there twice, so no lines cross.
struct Twig {
    id: NodeId,
    parent: Option<usize>,
    /// How many things it is inside of.
    depth: usize,
    /// Its row; a thing with parts stands in the middle of theirs.
    row: f32,
    /// Its number among the parts of the item itself.
    number: Option<usize>,
    off: bool,
}

/// Everything below `n`, in order.
fn grow(g: &Graph, n: &Node, parent: Option<usize>, depth: usize, off: bool, all: &mut Vec<Twig>, rows: &mut f32) {
    for (i, e) in n.inputs().iter().enumerate() {
        let Some(part) = g.node(&e.source) else { continue };
        let (me, first) = (all.len(), *rows);
        let off = off || !e.enabled;
        all.push(Twig { id: part.id.clone(), parent, depth, row: first, number: parent.is_none().then_some(i + 1), off });
        grow(g, part, Some(me), depth + 1, off, all, rows);
        if *rows == first {
            *rows += 1.0;
        }
        if let Some(t) = all.get_mut(me) {
            t.row = (first + *rows - 1.0) / 2.0;
        }
    }
}

pub(super) fn show(ui: &mut Ui, st: &mut MapState, view: &View<'_>, id: &NodeId, out: &mut Vec<Intent>) {
    let Some(n) = view.node(id) else { return };
    crumbs(ui, st, view, id);
    let mut go = None;
    ui.add_space(6.0);
    // It comes in softly, from the side.
    let age = (ui.input(|i| i.time) - st.since) as f32 / 0.22;
    if age < 1.0 {
        ui.ctx().request_repaint();
    }
    let k = widgets::ease(age.clamp(0.0, 1.0));
    ui.multiply_opacity(k);
    let room = ui.available_rect_before_wrap();
    if room.width() < 560.0 {
        egui::ScrollArea::vertical().id_salt(("parts", id)).auto_shrink([false; 2]).show(ui, |ui| {
            ui.set_max_width(room.width() - 8.0);
            itself(ui, view, n, out);
            ui.add_space(12.0);
            go = tree(ui, view, n, 0.0, k, out).or(go.take());
            go = users(ui, view, n, out).or(go.take());
        });
    } else {
        let left = Rect::from_min_size(room.min + vec2(2.0, 0.0), vec2(SIDE, room.height()));
        let right = Rect::from_min_max(pos2(left.right(), room.top()), room.max);
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(left));
        egui::ScrollArea::vertical().id_salt(("itself", id)).auto_shrink([false; 2]).show(&mut side, |ui| itself(ui, view, n, out));
        let mut rest = ui.new_child(egui::UiBuilder::new().max_rect(right));
        egui::ScrollArea::vertical().id_salt(("parts", id)).auto_shrink([false; 2]).show(&mut rest, |ui| {
            ui.set_max_width(right.width() - 8.0);
            go = tree(ui, view, n, GAP, k, out).or(go.take());
            go = users(ui, view, n, out).or(go.take());
        });
        ui.advance_cursor_after_rect(room);
    }
    if let Some(id) = go {
        st.go(id, ui.input(|i| i.time));
    }
}

/// The way back: to the whole map, and to each item looked at before.
fn crumbs(ui: &mut Ui, st: &mut MapState, view: &View<'_>, id: &NodeId) {
    let t = tokens();
    let mut back_to = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let whole = icons::worded(ui, Icon::Grid, tr("Whole map"), tr("Back to everything (Esc goes one step back)"), false);
        if whole.clicked() {
            back_to = Some(0);
        }
        let from = st.trail.len().saturating_sub(3);
        let arrow = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(9.0, 24.0), Sense::hover());
            icons::paint(ui.painter(), Icon::Right, Rect::from_center_size(r.center(), Vec2::splat(9.0)), t.text_faint);
        };
        for (i, id) in st.trail.iter().enumerate().skip(from) {
            arrow(ui);
            let name = view.node(id).map_or(id.as_str(), |n| tr(&n.name));
            let r = ui.add(egui::Button::new(RichText::new(name).size(12.5).color(t.text_dim)).frame(false));
            if r.on_hover_text(trf("Back to {name}", &[("name", name)])).clicked() {
                back_to = Some(i + 1);
            }
        }
        arrow(ui);
        let name = view.node(id).map_or(id.as_str(), |n| tr(&n.name));
        ui.label(RichText::new(name).font(theme::semibold(12.5)).color(t.text));
    });
    if let Some(n) = back_to {
        // The one gone back to is not on the way any more.
        st.trail.truncate(n);
        st.back();
    }
}

/// The item: what it makes of the picture, its name, what it is and what to do with it.
fn itself(ui: &mut Ui, view: &View<'_>, n: &Node, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.spacing_mut().item_spacing.y = 6.0;
    let w = ui.available_width().min(420.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.68), Sense::hover());
    let big = want_thumb(view, ThumbKey::Big(n.id.clone()), out);
    let tex = big.or_else(|| want_thumb(view, ThumbKey::Item(n.id.clone()), out));
    widgets::thumb(ui, tex, r, 9, false);
    if resp.hovered() {
        out.push(Intent::Peek(Peek::Item(n.id.clone())));
    }
    let face = Face::item(view, &n.id);
    let tile = Rect::from_min_size(r.left_bottom() + vec2(10.0, -30.0), Vec2::splat(44.0));
    ui.painter().rect_filled(tile.expand(3.0), CornerRadius::same(12), t.chrome);
    glyphs::tile(ui.painter(), &face.sign, tile, CornerRadius::same(9), t.chrome, 0.0);
    ui.add_space(14.0);
    ui.add(egui::Label::new(RichText::new(tr(&n.name)).font(theme::semibold(18.0)).color(t.text)).wrap());
    ui.add(egui::Label::new(RichText::new(kind_line(view, n)).size(11.5).color(t.text_dim)).wrap());
    if !n.description.is_empty() {
        ui.add(egui::Label::new(RichText::new(tr(&n.description)).size(12.5).color(t.text)).wrap());
    }
    let how = match (n.is_genesis(), n.inputs().len(), n.mode()) {
        (true, ..) => trf("A raw tool with {n} settings. It is not made of anything else.", &[("n", &n.settings().len().to_string())]),
        (_, 1, _) => tr("One tool, already tuned.").to_owned(),
        (_, k, Mode::Mix) => trf("{n} parts laid over each other, each made from the picture itself.", &[("n", &k.to_string())]),
        (_, k, _) => trf("{n} parts, one after the other from top to bottom.", &[("n", &k.to_string())]),
    };
    ui.add(egui::Label::new(RichText::new(how).size(11.5).color(t.text_dim)).wrap());
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let preset = sort_of(view, &n.id) == Sort::Preset;
        if preset
            && widgets::pill_primary(ui, tr("Open as my look")).on_hover_text(tr("Start from this: you work on your own copy")).clicked()
        {
            out.push(Intent::Open(n.id.clone()));
        }
        let add = if preset { widgets::pill(ui, tr("Add to my look")) } else { widgets::pill_primary(ui, tr("Add to my look")) };
        if add.on_hover_text(tr("Use it as a block of the look you are working on")).clicked() {
            out.push(Intent::Use(n.id.clone()));
        }
        let more = icons::button(ui, Icon::Dots, 24.0, tr("More to do with it"), Weight::Normal);
        egui::Popup::menu(&more).show(|ui| item_menu(ui, view, &n.id, out));
    });
}

/// The parts, their parts, and so on, down to the basics on the right. `gap` is the room for the
/// lines from the item itself. Returns the part that was clicked.
fn tree(ui: &mut Ui, view: &View<'_>, n: &Node, gap: f32, k: f32, out: &mut Vec<Intent>) -> Option<NodeId> {
    let t = tokens();
    let (mut twigs, mut rows) = (Vec::new(), 0.0);
    grow(view.graph(), n, None, 0, false, &mut twigs, &mut rows);
    if twigs.is_empty() {
        return None;
    }
    // Its own parts stand below each other in the order they work in; theirs are to their right.
    let columns = twigs.iter().map(|w| w.depth + 1).max().unwrap_or(1);
    let width = ui.available_width() - gap;
    let wide = |between: f32| (width - between * (columns - 1) as f32) / columns as f32;
    // Columns too narrow for a name are no help.
    let Some((between, _)) = [(GAP, 160.0), (24.0, 118.0)].into_iter().find(|(b, least)| wide(*b) >= *least) else {
        return list(ui, view, &twigs, out);
    };
    let w = wide(between).min(230.0);
    let pitch = ((ui.available_height() - 60.0) / rows.max(1.0)).clamp(42.0, 62.0);
    let high = pitch - 8.0;
    let head = 28.0;
    // One row faces the middle of the picture, not its top edge.
    let pad = (70.0 - rows * pitch / 2.0).max(0.0);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), head + pad + rows * pitch + 8.0), Sense::hover());
    let x = |c: usize| area.left() + gap + c as f32 * (w + between) + (1.0 - k) * 14.0 * (c + 1) as f32;
    let place = |i: &Twig| Rect::from_min_size(pos2(x(i.depth), area.top() + head + pad + i.row * pitch), vec2(w, high));
    for c in 0..columns {
        let name = if c == 0 { tr("Its parts, in order") } else { tr("Made of") };
        widgets::text_at(ui, pos2(x(c) + 2.0, area.top() + 12.0), name, theme::semibold(11.5), t.text_dim, w);
    }
    let lines = ui.painter().add(Shape::Noop);

    let (mut go, mut hot) = (None, None);
    for (i, twig) in twigs.iter().enumerate() {
        let r = place(twig);
        let salt = ui.scope_id().with(("part", i));
        let resp = ui.interact(r, salt, Sense::click_and_drag());
        if resp.hovered() {
            hot = Some(i);
        }
        node(ui, view, twig, r, &resp, out);
        if touch(ui, view, &twig.id, resp, out) {
            go = Some(twig.id.clone());
        }
    }
    // The line of the part pointed at, up to the item and down to its basics, stands out.
    let line: BTreeSet<usize> = hot
        .map(|h| {
            let up = std::iter::successors(Some(h), |i| twigs.get(*i).and_then(|t| t.parent));
            let below = |i: usize| std::iter::successors(Some(i), |i| twigs.get(*i).and_then(|t| t.parent)).any(|j| j == h);
            up.chain((0..twigs.len()).filter(|i| below(*i))).collect()
        })
        .unwrap_or_default();
    let mut shapes = Vec::new();
    let start = pos2(area.left(), area.top() + 78.0);
    for (i, twig) in twigs.iter().enumerate() {
        let r = place(twig);
        let from = match twig.parent.and_then(|p| twigs.get(p)) {
            Some(p) => place(p).right_center(),
            None if gap > 0.0 => start,
            None => continue,
        };
        let color = theme::mix(glyphs::ground(Face::item(view, &twig.id).sign.color), Color32::WHITE, 0.22);
        let bold = line.contains(&i);
        let dim = if twig.off {
            0.25
        } else if hot.is_some() && !bold {
            0.3
        } else {
            0.95
        };
        shapes.push(way(from, r.left_center(), Stroke::new(if bold { 3.0 } else { 2.0 }, theme::fade(color, dim * k))));
    }
    if gap > 0.0 {
        shapes.push(Shape::circle_filled(start, 3.5, theme::fade(t.text_dim, k)));
    }
    ui.painter().set(lines, Shape::Vec(shapes));
    go
}

/// The same as a list, each part below what it is part of: for where there is little room.
fn list(ui: &mut Ui, view: &View<'_>, twigs: &[Twig], out: &mut Vec<Intent>) -> Option<NodeId> {
    let t = tokens();
    let mut go = None;
    ui.label(RichText::new(tr("Its parts, in order")).font(theme::semibold(12.5)).color(t.text));
    ui.spacing_mut().item_spacing.y = 5.0;
    for (i, twig) in twigs.iter().enumerate() {
        let (full, _) = ui.allocate_exact_size(vec2(ui.available_width().min(460.0), 38.0), Sense::hover());
        let inset = twig.depth as f32 * 18.0;
        for d in 0..twig.depth {
            let x = full.left() + d as f32 * 18.0 + 9.0;
            ui.painter().line_segment([pos2(x, full.top() - 5.0), pos2(x, full.bottom())], Stroke::new(1.0, t.field_border));
        }
        let r = Rect::from_min_max(full.min + vec2(inset + 4.0, 0.0), full.max);
        let resp = ui.interact(r, ui.scope_id().with(("part", i)), Sense::click_and_drag());
        node(ui, view, twig, r, &resp, out);
        if touch(ui, view, &twig.id, resp, out) {
            go = Some(twig.id.clone());
        }
    }
    go
}

/// One part: its face, its name, and what is in it.
fn node(ui: &Ui, view: &View<'_>, twig: &Twig, r: Rect, resp: &Response, out: &mut Vec<Intent>) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let t = tokens();
    let Some(n) = view.node(&twig.id) else { return };
    let face = Face::item(view, &twig.id);
    let hot = resp.hovered() || resp.has_focus();
    let faint = if twig.off { 0.6 } else { 0.0 };
    let color = glyphs::ground(face.sign.color);
    let fill = theme::mix(t.card, color, if hot { 0.30 } else { 0.14 });
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(8), fill);
    let line = if hot { Color32::WHITE } else { theme::mix(t.chrome, color, 0.7) };
    p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, theme::fade(line, 1.0 - faint)), StrokeKind::Inside);
    let side = r.height() - 8.0;
    let wide = if face.picture.is_some() { (side * 1.45).min((r.width() * 0.28).max(39.0)) } else { side };
    let pic = Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(wide, side));
    face.paint(ui, view, pic, 5, faint, out);
    if let Some(i) = twig.number {
        // In the order they work in.
        let c = r.left_top() + vec2(1.0, 1.0);
        p.circle(c, 8.5, theme::mix(color, Color32::WHITE, 0.1), Stroke::new(1.5, t.chrome));
        p.text(c, Align2::CENTER_CENTER, i.to_string(), theme::semibold(10.0), Color32::WHITE);
    }
    let x = pic.right() + 8.0;
    let room = r.right() - x - 5.0;
    let ink = theme::mix(t.text, t.chrome, faint);
    let kind = tr(sort_of(view, &n.id).label());
    let more = match (twig.off, n.inputs().len()) {
        (true, _) => tr("switched off").to_owned(),
        (_, k) if k > 1 => format!("{kind} · {}", trf("{n} parts", &[("n", &k.to_string())])),
        _ => {
            let c = view.library.category.get(&n.id).copied().flatten().map_or("", |c| tr(c.label()));
            format!("{kind} · {c}")
        }
    };
    widgets::text_at(ui, pos2(x, r.center().y - 7.0), tr(&n.name), theme::semibold(12.0), ink, room);
    widgets::text_at(ui, pos2(x, r.center().y + 8.0), &more, FontId::proportional(10.5), t.text_faint, room);
}

/// Everything that uses it, directly or inside something else. Returns what was clicked.
fn users(ui: &mut Ui, view: &View<'_>, n: &Node, out: &mut Vec<Intent>) -> Option<NodeId> {
    let t = tokens();
    let lib = view.doc.library();
    let mut found: Vec<&Node> = lib.ancestors(&n.id).iter().filter_map(|id| lib.node(id)).collect();
    if found.is_empty() {
        return None;
    }
    found.sort_by_cached_key(|n| (sort_of(view, &n.id), n.name.to_lowercase()));
    let mut go = None;
    ui.add_space(12.0);
    let inset = if ui.available_width() < 420.0 { 0.0 } else { GAP };
    ui.horizontal(|ui| {
        ui.add_space(inset);
        ui.vertical(|ui| {
            ui.label(RichText::new(tr("Where it is used")).font(theme::semibold(14.0)).color(t.text));
            for sort in Sort::ALL {
                let mine: Vec<&&Node> = found.iter().filter(|n| sort_of(view, &n.id) == sort).collect();
                if mine.is_empty() || !widgets::section(ui, tr(sort.plural()), &mine.len().to_string(), mine.len() <= 60) {
                    continue;
                }
                let (gap, width) = (6.0, ui.available_width());
                let columns = (((width + gap) / (166.0 + gap)).floor() as usize).max(1);
                let size = vec2((width - gap * (columns - 1) as f32) / columns as f32, 38.0);
                let (area, _) = ui.allocate_exact_size(vec2(width, mine.len().div_ceil(columns) as f32 * (size.y + gap)), Sense::hover());
                for (i, n) in mine.into_iter().enumerate() {
                    let at = vec2((i % columns) as f32 * (size.x + gap), (i / columns) as f32 * (size.y + gap));
                    let r = Rect::from_min_size(area.min + at, size);
                    let resp = ui.interact(r, ui.scope_id().with(("user", &n.id)), Sense::click_and_drag());
                    let twig = Twig { id: n.id.clone(), parent: None, depth: 0, row: 0.0, number: None, off: false };
                    node(ui, view, &twig, r, &resp, out);
                    if touch(ui, view, &n.id, resp, out) {
                        go = Some(n.id.clone());
                    }
                }
                ui.add_space(4.0);
            }
        });
    });
    go
}
