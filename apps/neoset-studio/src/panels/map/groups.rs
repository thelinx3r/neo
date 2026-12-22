//! The whole library as a few dozen named groups: presets, blocks, effects and basics side by
//! side, each made of what is to its right. A group opens in place. Pointing at an item draws the
//! ways from it to its parts and to what uses it, and takes everything else back.

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use egui::epaint::CubicBezierShape;
use neodag::NodeId;

use super::{Group, Intent, MapState, Order, View, touch};
use crate::glyphs;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::panels::face::Face;
use crate::panels::sort_of;
use crate::shelves::Sort;
use crate::theme::{self, tokens};
use crate::widgets;

/// A group that is closed, and the top of one that is open.
const HEAD: f32 = 54.0;
/// Between the cards of a column.
const APART: f32 = 7.0;
/// Between columns: room for the ways between them.
const GAP: f32 = 30.0;
/// The titles above the columns.
const TITLE: f32 = 52.0;
const ROW: f32 = 28.0;

/// Whether a kind shows as pictures (or as signs with a name beside them).
fn as_cards(sort: Sort) -> bool {
    matches!(sort, Sort::Preset | Sort::Block)
}

/// Where a group and what is in it go.
struct Card {
    group: usize,
    rect: Rect,
    /// How far it has opened (0 to 1).
    open: f32,
    cells: Vec<Rect>,
}

/// The cells of an open group as wide as `w`, from its top left corner, and how high they are.
fn cells(sort: Sort, n: usize, w: f32) -> (Vec<Rect>, f32) {
    let inner = w - 16.0;
    let (min, gap) = if as_cards(sort) { (104.0, 8.0) } else { (132.0, 4.0) };
    let columns = (((inner + gap) / (min + gap)).floor() as usize).max(1);
    let cw = (inner - gap * (columns - 1) as f32) / columns as f32;
    let ch = if as_cards(sort) { cw * 0.66 + 20.0 } else { ROW };
    let place = |i: usize| {
        let at = pos2(8.0 + (i % columns) as f32 * (cw + gap), HEAD + (i / columns) as f32 * (ch + gap));
        Rect::from_min_size(at, vec2(cw, ch))
    };
    ((0..n).map(place).collect(), n.div_ceil(columns) as f32 * (ch + gap) + 6.0)
}

pub(super) fn show(ui: &mut Ui, st: &mut MapState, view: &View<'_>, out: &mut Vec<Intent>) {
    let mut go = None;
    egui::ScrollArea::vertical().id_salt("groups").auto_shrink([false; 2]).show(ui, |ui| go = body(ui, st, view, out));
    if let Some(id) = go {
        st.go(id, ui.input(|i| i.time));
    }
}

/// Draws it all; returns the item that was clicked.
fn body(ui: &mut Ui, st: &mut MapState, view: &View<'_>, out: &mut Vec<Intent>) -> Option<NodeId> {
    let sorts: Vec<Sort> = Sort::ALL.into_iter().filter(|s| st.groups.iter().any(|g| g.sort == *s)).collect();
    let width = ui.available_width() - 6.0;
    let side_by_side = (((width + GAP) / (190.0 + GAP)).floor() as usize).clamp(1, sorts.len());
    let origin = ui.cursor().min + vec2(2.0, 0.0);
    let is_open = |g: &Group| st.open.contains(&(g.sort, g.name.clone()));
    let ctx = ui.ctx().clone();
    let slide =
        |g: &Group, id: &'static str, on: bool| widgets::ease(ctx.animate_bool_with_time(egui::Id::unique((id, g.sort, &g.name)), on, 0.2));

    // Columns with something open take more of the room.
    let mut cards: Vec<Card> = Vec::new();
    let mut heads: Vec<(Rect, Sort)> = Vec::new();
    let mut top = 0.0;
    for row in sorts.chunks(side_by_side) {
        let room = width - GAP * (row.len() - 1) as f32;
        let part = |share: &dyn Fn(&Group) -> f32| -> Vec<f32> {
            let wide = |s: &Sort| {
                1.0 + st.groups.iter().filter(|g| g.sort == *s).map(share).fold(0.0, f32::max) * if as_cards(*s) { 1.0 } else { 0.75 }
            };
            let all: f32 = row.iter().map(wide).sum();
            row.iter().map(|s| room * wide(s) / all).collect()
        };
        let now = part(&|g| slide(g, "map-group", is_open(g)));
        let then = part(&|g| f32::from(u8::from(is_open(g))));
        let (mut x, mut low) = (0.0, 0.0f32);
        for ((sort, w), aim) in row.iter().zip(now).zip(then) {
            heads.push((Rect::from_min_size(origin + vec2(x, top), vec2(w, TITLE)), *sort));
            let mut y = top + TITLE;
            for (i, g) in st.groups.iter().enumerate().filter(|(_, g)| g.sort == *sort) {
                let open = slide(g, "map-group", is_open(g));
                // Things stand where they will end up from the start: only the card grows.
                let (cells, high) = if open > 0.0 { cells(g.sort, g.ids.len(), aim) } else { (Vec::new(), 0.0) };
                let rect = Rect::from_min_size(origin + vec2(x, y), vec2(w, HEAD + high * open));
                let cells = cells.into_iter().map(|c| c.translate(rect.min.to_vec2())).collect();
                y += rect.height() + APART;
                cards.push(Card { group: i, rect, open, cells });
            }
            low = low.max(y);
            x += w + GAP;
        }
        top = low + 14.0;
    }
    let (area, _) = ui.allocate_exact_size(vec2(width, top), Sense::hover());
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    let ui = &mut ui;
    let mut act = None;
    for (i, (r, sort)) in heads.iter().enumerate() {
        let next = heads.get(i + 1).filter(|(n, _)| n.top() == r.top()).map(|(n, _)| n.left());
        if let Some(open) = title(ui, st, *r, *sort, next) {
            act = Some((*sort, open));
        }
    }
    let lit = st.lit.as_ref();
    let faded = widgets::ease(ui.ctx().animate_bool_with_time(ui.scope_id().with("map-faded"), lit.is_some(), 0.15));
    let (mut rest, mut go, mut toggle) = (None, None, None);
    // The ways run over what has nothing to do with them, and behind what they join.
    let beside = |c: &Card| lit.is_some_and(|l| st.groups.get(c.group).is_some_and(|g| !g.ids.iter().any(|id| l.all.contains(id))));
    let (others, joined): (Vec<&Card>, Vec<&Card>) = cards.iter().partition(|c| beside(c));
    let mut ways = None;
    for (i, card) in others.iter().chain(&joined).enumerate() {
        if i == others.len() {
            ways = Some(ui.painter().add(Shape::Noop));
        }
        let Some(g) = st.groups.get(card.group) else { continue };
        let related = lit.map(|l| g.ids.iter().filter(|id| l.all.contains(*id)).collect::<Vec<_>>());
        let faint = if i < others.len() { 0.72 * faded } else { 0.0 };
        if group(ui, view, g, card, related.as_deref(), faint).clicked() {
            toggle = Some(card.group);
        }
        if card.open <= 0.0 {
            continue;
        }
        let clip = ui.clip_rect();
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(card.rect));
        inside.set_clip_rect(clip.intersect(card.rect));
        for (id, r) in g.ids.iter().zip(&card.cells) {
            let faint = if lit.is_some_and(|l| !l.all.contains(id)) { 0.8 * faded } else { 0.0 };
            let face = Face::item(view, id);
            let resp = if as_cards(g.sort) {
                self::card(&mut inside, view, id, &face, *r, faint, out)
            } else {
                row(&inside, view, id, &face, *r, faint, count(st.order, view, id), out)
            };
            if resp.hovered() {
                rest = Some(id.clone());
            }
            if touch(&inside, view, id, resp, out) {
                go = Some(id.clone());
            }
        }
    }
    if side_by_side == sorts.len()
        && let Some((l, ways)) = lit.zip(ways)
    {
        ui.painter().set(ways, wires(st, view, l, &cards, faded));
    }
    // What was opened comes into view once it has all its room.
    let opened = |c: &&Card| c.open >= 1.0 && st.groups.get(c.group).is_some_and(|g| st.reveal.as_ref() == Some(&(g.sort, g.name.clone())));
    if let Some(c) = cards.iter().find(opened) {
        let low = c.rect.bottom().min(c.rect.top() + ui.clip_rect().height() - 8.0);
        ui.scroll_to_rect(Rect::from_min_max(c.rect.min, pos2(c.rect.right(), low)), None);
        st.reveal = None;
    }
    if let Some(g) = toggle.and_then(|i| st.groups.get(i)) {
        let key = (g.sort, g.name.clone());
        if !st.open.remove(&key) {
            // One open group per kind keeps the whole in view; "Open all" is there for more.
            st.open.retain(|(s, _)| *s != g.sort);
            st.reveal = Some(key.clone());
            st.open.insert(key);
        }
    }
    if let Some((sort, open)) = act {
        st.open.retain(|(s, _)| *s != sort);
        if open {
            st.open.extend(st.groups.iter().filter(|g| g.sort == sort).map(|g| (g.sort, g.name.clone())));
        }
    }
    st.rest(ui, view, rest);
    go
}

/// The number that decides the order, where it is not the name.
fn count(order: Order, view: &View<'_>, id: &str) -> Option<usize> {
    match order {
        Order::Name | Order::Mine => None,
        Order::Used => Some(view.library.users_of(id).len()),
        Order::Parts => Some(view.doc.library().descendants(id).len()),
    }
}

/// The title of a column. Returns whether to open (or close) all of its groups, when asked to.
fn title(ui: &Ui, st: &MapState, r: Rect, sort: Sort, next: Option<f32>) -> Option<bool> {
    let t = tokens();
    let n: usize = st.groups.iter().filter(|g| g.sort == sort).map(|g| g.ids.len()).sum();
    let y = r.top() + 13.0;
    let name = widgets::text_at(ui, pos2(r.left() + 2.0, y), tr(sort.plural()), theme::semibold(16.0), t.text, r.width() * 0.6);
    ui.painter().text(pos2(name.right() + 7.0, y + 1.5), Align2::LEFT_CENTER, n.to_string(), FontId::proportional(12.0), t.text_faint);
    let what = match sort {
        Sort::Preset => tr("Finished looks"),
        Sort::Block => tr("Ready-made parts of looks"),
        Sort::Effect => tr("Single effects, already tuned"),
        Sort::Basic => tr("The raw tools behind it all"),
    };
    widgets::text_at(ui, pos2(r.left() + 2.0, y + 20.0), what, FontId::proportional(11.0), t.text_dim, r.width());
    if let Some(x) = next {
        // "Made of": towards the next column.
        let (a, b) = (pos2(r.right() + 5.0, y), pos2(x - 5.0, y));
        let line = Stroke::new(1.5, t.text_faint);
        ui.painter().line_segment([a, b], line);
        for up in [-4.0, 4.0] {
            ui.painter().line_segment([b, b + vec2(-4.0, up)], line);
        }
        let over = Rect::from_two_pos(a, b).expand2(vec2(6.0, 10.0));
        let resp = ui.interact(over, ui.scope_id().with(("made-of", sort)), Sense::hover());
        resp.on_hover_text(trf("{kind} are made of what is to their right", &[("kind", tr(sort.plural()))]));
    }
    let groups = st.groups.iter().filter(|g| g.sort == sort);
    let closed = groups.filter(|g| !st.open.contains(&(g.sort, g.name.clone()))).count();
    let word = if closed > 0 { tr("Open all") } else { tr("Close all") };
    let g = ui.painter().layout_no_wrap(word.to_owned(), FontId::proportional(11.0), t.text_dim);
    let at = Rect::from_min_size(pos2(r.right() - g.size().x - 2.0, y - g.size().y / 2.0 + 1.0), g.size());
    if at.left() < name.right() + 40.0 {
        return None;
    }
    let resp = ui.interact(at.expand(4.0), ui.scope_id().with(("open-all", sort)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{word}: {}", tr(sort.plural()))));
    let ink = if resp.hovered() || resp.has_focus() { t.text } else { t.text_dim };
    ui.painter().galley_with_override_text_color(at.min, g, ink);
    resp.clicked().then_some(closed > 0)
}

/// The card of a group: its sign, its name, how much is in it, and a taste of that.
fn group(ui: &Ui, view: &View<'_>, g: &Group, card: &Card, related: Option<&[&NodeId]>, faint: f32) -> Response {
    let t = tokens();
    let r = card.rect;
    let head = Rect::from_min_size(r.min, vec2(r.width(), HEAD));
    let resp = ui.interact(head, ui.scope_id().with(("group", g.sort, &g.name)), Sense::click());
    let name = tr(&g.name);
    let label = trf("{kind}: {name}, {n}", &[("kind", tr(g.sort.plural())), ("name", name), ("n", &g.ids.len().to_string())]);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, card.open > 0.5, &label));
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let f = |c: Color32| theme::mix(c, t.chrome, faint);
    let hot = resp.hovered() || resp.has_focus();
    let color = glyphs::ground(g.sign.color);
    let base = theme::mix(t.card, color, 0.10 + 0.05 * card.open);
    let fill = if hot && card.open < 0.5 { theme::mix(base, Color32::WHITE, 0.07) } else { base };
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(9), f(fill));
    let line = if hot { theme::mix(color, Color32::WHITE, 0.25) } else { theme::mix(t.chrome, color, 0.45 + 0.35 * card.open) };
    p.rect_stroke(r, CornerRadius::same(9), Stroke::new(1.0, f(line)), StrokeKind::Inside);
    let tile = Rect::from_min_size(r.min + vec2(8.0, 8.0), Vec2::splat(HEAD - 16.0));
    glyphs::tile(p, &g.sign, tile, CornerRadius::same(8), t.chrome, faint);

    if g.sort == Sort::Preset && open_preset(view).is_some_and(|id| g.ids.iter().any(|i| i == id)) {
        check(ui, tile.right_bottom() - vec2(3.0, 3.0), faint);
    }

    let arrow = Rect::from_center_size(pos2(r.right() - 14.0, head.center().y), Vec2::splat(11.0));
    icons::paint(p, if card.open > 0.5 { Icon::Down } else { Icon::Right }, arrow, f(if hot { t.text } else { t.text_faint }));
    let n = p.text(
        pos2(arrow.left() - 6.0, head.center().y),
        Align2::RIGHT_CENTER,
        g.ids.len().to_string(),
        theme::semibold(12.0),
        f(t.text_dim),
    );
    let x = tile.right() + 10.0;
    let room = n.left() - x - 8.0;
    // With everything in sight below, the name stands alone.
    let up = 8.0 * (1.0 - card.open);
    widgets::text_at(ui, pos2(x, head.center().y - up), name, theme::semibold(13.0), f(t.text), room);
    let below = head.top() + 36.0;
    match related {
        // What belongs to the item pointed at.
        Some(ids) if !ids.is_empty() && card.open < 0.5 => {
            let side = 17.0;
            let fit = ((room - 22.0) / (side + 3.0)).floor().max(1.0) as usize;
            for (i, id) in ids.iter().take(fit).enumerate() {
                let r = Rect::from_center_size(pos2(x + side / 2.0 + i as f32 * (side + 3.0), below), Vec2::splat(side));
                glyphs::tile(p, &Face::item(view, id).sign, r, CornerRadius::same(4), t.chrome, 0.0);
            }
            if ids.len() > fit {
                let at = pos2(x + fit as f32 * (side + 3.0) + 2.0, below);
                p.text(at, Align2::LEFT_CENTER, format!("+{}", ids.len() - fit), FontId::proportional(10.5), t.text_dim);
            }
        }
        _ if card.open > 0.0 => {}
        _ => {
            let names: Vec<&str> = g.ids.iter().take(6).filter_map(|id| view.node(id)).map(|n| tr(&n.name)).collect();
            widgets::text_at(ui, pos2(x, below), &names.join(", "), FontId::proportional(10.5), f(t.text_faint), room);
        }
    }
    let tip = if card.open > 0.5 { tr("Click to close it") } else { tr("Click to see what is in it") };
    resp.on_hover_text(tip)
}

/// The preset the look came from.
fn open_preset<'a>(view: &View<'a>) -> Option<&'a str> {
    view.doc.preset().or_else(|| view.doc.origin()).map(|n| n.id.as_str())
}

/// The mark of what is in use.
fn check(ui: &Ui, at: Pos2, faint: f32) {
    let t = tokens();
    ui.painter().circle(at, 8.0, theme::mix(t.accent, t.chrome, faint), Stroke::new(1.5, t.chrome));
    icons::paint(ui.painter(), Icon::Check, Rect::from_center_size(at, Vec2::splat(10.0)), theme::mix(Color32::WHITE, t.chrome, faint));
}

/// An item as a picture with its name below.
pub(super) fn card(ui: &mut Ui, view: &View<'_>, id: &NodeId, face: &Face, r: Rect, faint: f32, out: &mut Vec<Intent>) -> Response {
    let t = tokens();
    let resp = ui.interact(r, ui.scope_id().with(("map", id)), Sense::click_and_drag());
    if ui.is_rect_visible(r) {
        let pic = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - 20.0));
        face.paint(ui, view, pic, 6, faint, out);
        outline(ui, view, id, pic, &resp, faint);
        if open_preset(view) == Some(id.as_str()) {
            check(ui, pic.left_top() + vec2(13.0, 13.0), faint);
        }
        let ink = theme::mix(if resp.hovered() { Color32::WHITE } else { t.text }, t.chrome, faint);
        let name = view.node(id).map_or(id.as_str(), |n| tr(&n.name));
        widgets::text_at(ui, pos2(pic.left() + 1.0, pic.bottom() + 10.0), name, theme::semibold(11.5), ink, r.width() - 2.0);
    }
    resp
}

/// The line around an item: what it was picked as.
fn outline(ui: &Ui, view: &View<'_>, id: &str, r: Rect, resp: &Response, faint: f32) {
    let t = tokens();
    let line = if view.sel.item.as_deref() == Some(id) {
        Stroke::new(2.0, t.accent)
    } else if resp.hovered() || resp.has_focus() {
        Stroke::new(1.5, theme::fade(Color32::WHITE, 0.85))
    } else {
        Stroke::new(1.0, theme::fade(Color32::WHITE, 0.10 * (1.0 - faint)))
    };
    ui.painter().rect_stroke(r, CornerRadius::same(6), line, StrokeKind::Inside);
}

/// An item as its sign with its name beside it.
fn row(ui: &Ui, view: &View<'_>, id: &NodeId, face: &Face, r: Rect, faint: f32, n: Option<usize>, out: &mut Vec<Intent>) -> Response {
    let t = tokens();
    let resp = ui.interact(r, ui.scope_id().with(("map", id)), Sense::click_and_drag());
    if ui.is_rect_visible(r) {
        let hot = resp.hovered() || resp.has_focus();
        let chosen = view.sel.item.as_deref() == Some(id.as_str());
        if hot || chosen {
            ui.painter().rect_filled(r, CornerRadius::same(6), if hot { t.hover } else { t.row_selected });
        }
        let tile = Rect::from_min_size(r.min + vec2(2.0, 2.0), Vec2::splat(r.height() - 4.0));
        face.paint(ui, view, tile, 5, faint, out);
        let mut right = r.right() - 4.0;
        if let Some(n) = n {
            let at = pos2(right, r.center().y);
            let font = FontId::proportional(10.5);
            right =
                ui.painter().text(at, Align2::RIGHT_CENTER, n.to_string(), font, theme::mix(t.text_faint, t.chrome, faint)).left() - 4.0;
        }
        let x = tile.right() + 7.0;
        let name = view.node(id).map_or(id.as_str(), |n| tr(&n.name));
        let ink = theme::mix(t.text, t.chrome, faint);
        widgets::text_at(ui, pos2(x, r.center().y), name, FontId::proportional(12.0), ink, right - x);
    }
    resp
}

/// The ways from the item pointed at, between the things that stand for them: the item itself
/// where its group is open, else the group.
fn wires(st: &MapState, view: &View<'_>, lit: &super::Lit, cards: &[Card], k: f32) -> Shape {
    let rep = |id: &NodeId| -> Option<(usize, Option<usize>, f32, Rect)> {
        let (g, i) = *st.seats.get(id)?;
        let card = cards.iter().find(|c| c.group == g)?;
        let item = card.cells.get(i).filter(|_| card.open > 0.5);
        let y = item.map_or(card.rect.top() + HEAD / 2.0, |r| r.center().y);
        Some((g, item.map(|_| i), y, card.rect))
    };
    let mut seen: BTreeSet<[(usize, Option<usize>); 2]> = BTreeSet::new();
    let (mut close, mut far) = (Vec::new(), Vec::new());
    for (user, part) in &lit.wires {
        let (Some(a), Some(b)) = (rep(user), rep(part)) else { continue };
        let ends = |a: Rect, b: Rect| -> Option<[f32; 2]> { (a.right() < b.left()).then_some([a.right(), b.left()]) };
        let Some([x0, x1]) = ends(a.3, b.3) else { continue };
        if !seen.insert([(a.0, a.1), (b.0, b.1)]) {
            continue;
        }
        let near = *user == lit.of || *part == lit.of;
        let color = theme::mix(glyphs::ground(sort_color(view, part)), Color32::WHITE, 0.3);
        let line = Stroke::new(if near { 2.4 } else { 1.4 }, theme::fade(color, k * if near { 1.0 } else { 0.6 }));
        if near { &mut close } else { &mut far }.push(way(pos2(x0, a.2), pos2(x1, b.2), line));
    }
    // The steps further on help only while they can be told apart.
    if far.len() > super::MANY {
        far.clear();
    }
    far.extend(close);
    Shape::Vec(far)
}

fn sort_color(view: &View<'_>, id: &str) -> Color32 {
    if sort_of(view, id) == Sort::Preset { Face::item(view, id).sign.color } else { view.library.color(id) }
}

/// A line that leaves and arrives level.
pub(super) fn way(a: Pos2, b: Pos2, line: Stroke) -> Shape {
    let d = vec2(((b.x - a.x).abs() * 0.5).max(14.0), 0.0);
    CubicBezierShape::from_points_stroke([a, a + d, b - d, b], false, Color32::TRANSPARENT, line).into()
}
