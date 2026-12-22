//! The look as building blocks. Read it like a page: blocks that follow one another stand side by
//! side, left to right; blocks that work on the same picture together are stacked in one box.
//! Groups are boxes around their blocks. Drag a block, or anything from the library, to any gap.

use std::collections::BTreeSet;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use neodag::project::{LOOK, LOOSE};
use neodag::{EdgeId, Mode, NodeId};

use super::{
    Ask, BlockEdit, Dragged, Intent, Path, ThumbKey, View, block_menu, block_tools, click_block, drop_into, set_block, want_thumb,
};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};
use crate::widgets;

const CARD: Vec2 = vec2(148.0, 132.0);
/// Between blocks in a row (an arrow's room), and in a stack.
const GAP_X: f32 = 30.0;
const GAP_Y: f32 = 14.0;
const PAD: f32 = 14.0;
const HEAD: f32 = 30.0;

#[derive(Debug)]
pub struct BlocksState {
    pub scene: Rect,
    pub fit: bool,
    /// Groups shown as one card.
    pub closed: BTreeSet<EdgeId>,
    /// Groups the person opened.
    pub opened: BTreeSet<EdgeId>,
    size: Vec2,
}

impl Default for BlocksState {
    fn default() -> Self {
        Self { scene: Rect::ZERO, fit: true, closed: BTreeSet::new(), opened: BTreeSet::new(), size: Vec2::ZERO }
    }
}

impl BlocksState {
    /// Groups are open near the top of the look and closed further down, until the person says
    /// otherwise.
    fn is_open(&self, e: EdgeId, depth: usize) -> bool {
        if depth < 2 { !self.closed.contains(&e) } else { self.opened.contains(&e) }
    }

    fn toggle(&mut self, e: EdgeId, depth: usize) {
        let set = if depth < 2 { &mut self.closed } else { &mut self.opened };
        if !set.remove(&e) {
            set.insert(e);
        }
    }
}

/// A laid-out block: its box and, for an open group, the blocks inside.
struct Item {
    path: Path,
    rect: Rect,
    open: bool,
    inside: Vec<Item>,
}

/// Lays out the blocks of `node`: the size they take, with everything placed from (0, 0).
fn lay_out(view: &View<'_>, st: &BlocksState, node: &str, path: &Path, depth: usize) -> (Vec2, Vec<Item>) {
    let Some(n) = view.node(node) else { return (Vec2::ZERO, Vec::new()) };
    let row = n.mode() == Mode::Chain || node == LOOSE;
    let mut items = Vec::new();
    let mut size = Vec2::ZERO;
    for e in n.inputs() {
        let inner: Path = [path.as_slice(), &[e.id]].concat();
        let open = view.node(&e.source).is_some_and(|s| !view.is_single(s)) && st.is_open(e.id, depth) && depth < 24;
        let (mut box_size, mut inside) = (CARD, Vec::new());
        if open {
            let (s, kids) = lay_out(view, st, &e.source, &inner, depth + 1);
            box_size = vec2((s.x + 2.0 * PAD).max(CARD.x + 40.0), s.y.max(56.0) + HEAD + PAD);
            inside = kids;
        }
        let at = if row {
            pos2(if size.x > 0.0 { size.x + GAP_X } else { 0.0 }, 0.0)
        } else {
            pos2(0.0, if size.y > 0.0 { size.y + GAP_Y } else { 0.0 })
        };
        let rect = Rect::from_min_size(at, box_size);
        for k in &mut inside {
            shift(k, at.to_vec2() + vec2(PAD, HEAD));
        }
        size = size.max(rect.max.to_vec2());
        items.push(Item { path: inner, rect, open, inside });
    }
    // Blocks in a row stand on a common middle line; stacked ones on a common left edge.
    if row {
        for it in &mut items {
            let d = vec2(0.0, (size.y - it.rect.height()) / 2.0);
            shift(it, d);
        }
    }
    (size, items)
}

fn shift(it: &mut Item, d: Vec2) {
    it.rect = it.rect.translate(d);
    for k in &mut it.inside {
        shift(k, d);
    }
}

/// A place a dragged block can go.
struct Gap {
    parent: NodeId,
    index: usize,
    mark: Rect,
    /// Where the pointer has to be, and how big that is: the smallest that holds it wins.
    area: Rect,
}

pub fn show(ui: &mut Ui, st: &mut BlocksState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.horizontal(|ui| {
        let hint = tr("Side by side: one after another. Stacked in a box: at the same time.");
        if icons::button(ui, Icon::Compare, 22.0, tr("Fit all the blocks in view"), Weight::Normal).clicked() {
            st.fit = true;
        }
        if widgets::pill(ui, format!("+  {}", tr("Add a Block…"))).clicked() {
            out.push(Intent::Act(crate::actions::Action::AddBlock));
        }
        let any = !st.closed.is_empty() || !st.opened.is_empty();
        if any && widgets::pill(ui, tr("Open and close as at first")).clicked() {
            st.closed.clear();
            st.opened.clear();
            st.fit = true;
        }
        ui.add(egui::Label::new(RichText::new(hint).size(11.0).color(t.text_faint)).truncate());
    });
    let (size, items) = lay_out(view, st, LOOK, &Vec::new(), 0);
    let (loose_size, mut loose) = lay_out(view, st, LOOSE, &Vec::new(), 0);
    let blank = items.is_empty() && loose.is_empty();
    // Your picture, then the blocks, then the result.
    let start = Rect::from_center_size(pos2(-GAP_X - 38.0, (size.y / 2.0).max(CARD.y / 2.0)), vec2(76.0, 74.0));
    let end_x = if items.is_empty() { CARD.x } else { size.x };
    let result = Rect::from_center_size(pos2(end_x + GAP_X + 58.0, start.center().y), vec2(116.0, 96.0));
    let loose_top = size.y.max(CARD.y) + 70.0;
    for it in &mut loose {
        shift(it, vec2(0.0, loose_top));
    }
    let mut bounds = start.union(result).union(Rect::from_min_size(Pos2::ZERO, size.max(CARD)));
    if !loose.is_empty() {
        bounds = bounds.union(Rect::from_min_size(pos2(0.0, loose_top - 30.0), loose_size + vec2(0.0, 30.0)));
    }
    // Keep everything in view while the look grows, until the person zooms or pans.
    if std::mem::take(&mut st.fit) || (st.size != bounds.size() && st.scene.size() == Vec2::ZERO) {
        st.scene = bounds.expand(26.0);
    } else if st.size != bounds.size() && !st.scene.contains_rect(bounds) && st.size != Vec2::ZERO {
        st.scene = st.scene.union(bounds.expand(26.0));
    }
    st.size = bounds.size();

    let mut toggles = Vec::new();
    egui::Frame::new().fill(t.canvas).show(ui, |ui| {
        let mut scene = st.scene;
        egui::Scene::new().zoom_range(0.1..=1.6).show(ui, &mut scene, |ui| {
            let mut gaps = Vec::new();
            ends(ui, view, start, result, &items, &size, out);
            if items.is_empty() {
                first(ui, blank, out);
                let r = Rect::from_min_size(Pos2::ZERO, CARD);
                gaps.push(Gap { parent: LOOK.into(), index: 0, mark: r, area: r.expand(60.0) });
            }
            draw(ui, view, LOOK, &items, 0, &mut gaps, &mut toggles, out);
            if !loose.is_empty() {
                ui.painter().text(
                    pos2(0.0, loose_top - 16.0),
                    Align2::LEFT_CENTER,
                    tr("Put aside: not part of the look yet"),
                    FontId::proportional(12.0),
                    t.text_faint,
                );
                draw(ui, view, LOOSE, &loose, 0, &mut gaps, &mut toggles, out);
            }
            land(ui, view, &gaps, out);
        });
        st.scene = scene;
    });
    for (e, depth) in toggles {
        st.toggle(e, depth);
    }
}

fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, color: Color32) {
    p.line_segment([a, b], Stroke::new(1.6, color));
    p.add(egui::Shape::convex_polygon(vec![b, b + vec2(-7.0, -4.5), b + vec2(-7.0, 4.5)], color, Stroke::NONE));
}

fn ends(ui: &Ui, view: &View<'_>, start: Rect, result: Rect, items: &[Item], size: &Vec2, out: &mut Vec<Intent>) {
    let t = tokens();
    let p = ui.painter();
    p.rect_filled(start, 10.0, t.card);
    icons::paint(p, Icon::Picture, Rect::from_center_size(start.center() - vec2(0.0, 9.0), Vec2::splat(22.0)), t.text_dim);
    p.text(start.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, tr("Your picture"), FontId::proportional(10.5), t.text_dim);
    let line = theme::fade(t.text_faint, 0.8);
    let y = start.center().y;
    if let Some(n) = view.node(LOOK) {
        // Blocks side by side in the look itself: the lines fan out and back in.
        if n.mode() == Mode::Mix && items.len() > 1 {
            for it in items {
                let c = it.rect.center().y;
                wire(p, start.right_center(), pos2(it.rect.left() - 4.0, c), line);
                wire(p, pos2(it.rect.right(), c), result.left_center(), line);
            }
        } else {
            arrow(p, start.right_center() + vec2(3.0, 0.0), pos2(-4.0, y), line);
            arrow(p, pos2(size.x.max(if items.is_empty() { CARD.x } else { 0.0 }) + 4.0, y), pos2(result.left() - 4.0, y), line);
        }
    }
    let pic = Rect::from_min_size(result.min, vec2(result.width(), 74.0));
    let last = items.last().map(|i| i.path.clone()).unwrap_or_default();
    let whole =
        want_thumb(view, ThumbKey::Block(if view.node(LOOK).is_some_and(|n| n.mode() == Mode::Mix) { Path::new() } else { last }), out);
    widgets::thumb(ui, whole, pic, 8, false);
    p.rect_stroke(pic, 8.0, Stroke::new(1.5, t.accent), StrokeKind::Outside);
    p.text(result.center_bottom() - vec2(0.0, 7.0), Align2::CENTER_CENTER, tr("Result"), theme::semibold(12.0), t.text);
}

fn wire(p: &egui::Painter, a: Pos2, b: Pos2, color: Color32) {
    let d = vec2(((b.x - a.x).abs() * 0.5).max(16.0), 0.0);
    p.add(egui::epaint::CubicBezierShape::from_points_stroke([a, a + d, b - d, b], false, Color32::TRANSPARENT, Stroke::new(1.6, color)));
}

/// The empty first place of a look started from scratch.
fn first(ui: &mut Ui, blank: bool, out: &mut Vec<Intent>) {
    let t = tokens();
    let r = Rect::from_min_size(Pos2::ZERO, CARD);
    let resp = ui.interact(r, ui.scope_id().with("first-block"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Add the first block")));
    let ink = if resp.hovered() { t.text } else { t.text_dim };
    ui.painter().rect_stroke(r, 10.0, Stroke::new(1.5, if resp.hovered() { t.accent } else { t.field_border }), StrokeKind::Inside);
    ui.painter().text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "+", FontId::proportional(30.0), ink);
    let text = if blank { tr("Add the first block") } else { tr("Add a block") };
    ui.painter().text(r.center() + vec2(0.0, 24.0), Align2::CENTER_CENTER, text, FontId::proportional(12.0), ink);
    if resp.clicked() {
        out.push(Intent::Act(crate::actions::Action::AddBlock));
    }
}

fn draw(
    ui: &mut Ui,
    view: &View<'_>,
    parent: &str,
    items: &[Item],
    depth: usize,
    gaps: &mut Vec<Gap>,
    toggles: &mut Vec<(EdgeId, usize)>,
    out: &mut Vec<Intent>,
) {
    let t = tokens();
    let Some(n) = view.node(parent) else { return };
    let row = n.mode() == Mode::Chain || parent == LOOSE;
    for (i, it) in items.iter().enumerate() {
        // The gaps before and after it.
        let (r, last) = (it.rect, i + 1 == items.len());
        let mut gap = |index: usize, before: bool| {
            let (mark, area) = if row {
                let x = if before { r.left() - GAP_X / 2.0 } else { r.right() + GAP_X / 2.0 };
                let area = if before {
                    Rect::from_min_max(
                        pos2(r.left() - GAP_X, r.top() - 20.0),
                        pos2(r.left() + r.width().min(CARD.x) * 0.3, r.bottom() + 20.0),
                    )
                } else {
                    Rect::from_min_max(
                        pos2(r.right() - r.width().min(CARD.x) * 0.3, r.top() - 20.0),
                        pos2(r.right() + GAP_X, r.bottom() + 20.0),
                    )
                };
                (Rect::from_center_size(pos2(x, r.center().y), vec2(4.0, r.height().min(CARD.y))), area)
            } else {
                let y = if before { r.top() - GAP_Y / 2.0 } else { r.bottom() + GAP_Y / 2.0 };
                let area = if before {
                    Rect::from_min_max(pos2(r.left(), r.top() - GAP_Y), pos2(r.right(), r.top() + 40.0))
                } else {
                    Rect::from_min_max(pos2(r.left(), r.bottom() - 40.0), pos2(r.right(), r.bottom() + GAP_Y))
                };
                (Rect::from_center_size(pos2(r.center().x, y), vec2(r.width(), 4.0)), area)
            };
            gaps.push(Gap { parent: parent.to_owned(), index, mark, area });
        };
        gap(i, true);
        gap(i + 1, false);
        if row && !last && parent != LOOSE {
            let next = items[i + 1].rect;
            let y = r.center().y;
            arrow(ui.painter(), pos2(r.right() + 5.0, y), pos2(next.left() - 5.0, y), theme::fade(t.text_faint, 0.8));
            // A plus between two blocks, when the pointer is there.
            let c = Rect::from_center_size(pos2(r.right() + GAP_X / 2.0, y), Vec2::splat(20.0));
            if ui.rect_contains_pointer(c.expand(5.0)) && !super::is_dragging(ui) {
                ui.painter().circle_filled(c.center(), 10.0, t.accent);
                if icons::button_at(ui, ui.scope_id().with(("between", &it.path)), Icon::Plus, c, tr("Add a block here"), Weight::Normal)
                    .clicked()
                {
                    out.push(Intent::Ask(Ask::Add { parent: parent.to_owned(), index: Some(i + 1), pos: None }));
                }
            }
        }
        if it.open {
            group(ui, view, it, depth, gaps, toggles, out);
            let Some(p) = view.place(&it.path) else { continue };
            draw(ui, view, &p.node.id, &it.inside, depth + 1, gaps, toggles, out);
        } else {
            card(ui, view, it, depth, gaps, toggles, out);
        }
    }
}

/// Selecting, dragging and the menu, the same for cards and groups.
fn handle(ui: &Ui, view: &View<'_>, it: &Item, resp: &egui::Response, name: &str, out: &mut Vec<Intent>) {
    click_block(ui, resp, &it.path, out);
    resp.context_menu(|ui| block_menu(ui, view, &it.path, out));
    resp.dnd_set_drag_payload(Dragged::Block(it.path.clone()));
    if resp.dragged() {
        super::library::ghost(ui, view, &ThumbKey::Block(it.path.clone()), name);
    }
}

fn outline(ui: &Ui, view: &View<'_>, path: &Path, r: Rect, hot: bool, radius: f32) {
    let t = tokens();
    let line = if view.sel.has(path) {
        Stroke::new(2.5, t.accent)
    } else if view.pointed.contains(path) {
        Stroke::new(2.0, t.warning)
    } else if hot {
        Stroke::new(1.5, t.text_faint)
    } else {
        Stroke::new(1.0, t.field_border)
    };
    ui.painter().rect_stroke(r, radius, line, StrokeKind::Inside);
}

fn card(
    ui: &mut Ui,
    view: &View<'_>,
    it: &Item,
    depth: usize,
    gaps: &mut Vec<Gap>,
    toggles: &mut Vec<(EdgeId, usize)>,
    out: &mut Vec<Intent>,
) {
    let t = tokens();
    let Some(p) = view.place(&it.path) else { return };
    let r = it.rect;
    let id = ui.scope_id().with(("block", &it.path));
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let name = tr(p.name());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, view.sel.has(&it.path), trf("Block: {name}", &[("name", name)]))
    });
    let hot = ui.rect_contains_pointer(r);
    let on = p.edge.enabled;
    ui.painter().rect_filled(r, 9.0, if hot { t.hover } else { t.card });
    let pic = Rect::from_min_size(r.min, vec2(r.width(), 76.0));
    let tex = want_thumb(view, ThumbKey::Block(it.path.clone()), out);
    match tex {
        Some(tex) => {
            let k = if on { Color32::WHITE } else { Color32::from_white_alpha(70) };
            let s = tex.size_vec2();
            let k2 = (pic.width() / s.x).max(pic.height() / s.y);
            let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(pic.width() / (s.x * k2), pic.height() / (s.y * k2)));
            let corner = CornerRadius { nw: 9, ne: 9, sw: 0, se: 0 };
            ui.painter().add(egui::epaint::RectShape::filled(pic, corner, k).with_texture(tex.id(), uv));
        }
        None => {
            ui.painter().rect_filled(pic, CornerRadius { nw: 9, ne: 9, sw: 0, se: 0 }, t.field);
        }
    }
    let x = r.left() + 9.0;
    ui.painter().circle_filled(pos2(x + 3.0, r.top() + 89.0), 3.2, view.color(&p.node.id));
    let ink = if on { t.text } else { t.text_faint };
    widgets::text_at(ui, pos2(x + 11.0, r.top() + 89.0), name, theme::semibold(12.0), ink, r.width() - 26.0);
    let group = !view.is_single(p.node);
    let mut sub = if on { format!("{:.0}%", p.strength * 100.0) } else { tr("off").to_owned() };
    if let Some(m) = &p.edge.mask {
        sub = format!("{sub} · {}", crate::masks::label(Some(m)));
    } else if group {
        sub = format!("{sub} · {}", trf("{n} inside", &[("n", &p.node.inputs().len().to_string())]));
    }
    let tools = Rect::from_min_max(pos2(x, r.bottom() - 28.0), pos2(r.right() - 5.0, r.bottom() - 6.0));
    let end = block_tools(ui, view, &it.path, tools, hot || view.sel.has(&it.path), 0.0, out);
    widgets::text_at(ui, pos2(x, tools.center().y), &sub, FontId::proportional(10.5), t.text_faint, end - x);
    super::strength_bar(ui, view, &it.path, Rect::from_min_size(pos2(r.left(), pic.bottom() - 1.0), vec2(r.width(), 3.0)), id.with("bar"));
    outline(ui, view, &it.path, r, hot, 9.0);
    if group {
        let b = Rect::from_min_size(pos2(r.right() - 27.0, r.top() + 4.0), Vec2::splat(22.0));
        ui.painter().circle_filled(b.center(), 11.0, theme::fade(Color32::BLACK, 0.55));
        if icons::button_at(ui, id.with("open"), Icon::Plus, b, &trf("Open {name} to see its blocks", &[("name", name)]), Weight::Normal)
            .clicked()
            || resp.double_clicked()
        {
            toggles.push((p.edge.id, depth));
        }
        gaps.push(Gap { parent: p.node.id.clone(), index: p.node.inputs().len(), mark: r, area: r.shrink2(vec2(r.width() * 0.3, 0.0)) });
    }
    handle(ui, view, it, &resp, name, out);
}

fn group(
    ui: &mut Ui,
    view: &View<'_>,
    it: &Item,
    depth: usize,
    gaps: &mut Vec<Gap>,
    toggles: &mut Vec<(EdgeId, usize)>,
    out: &mut Vec<Intent>,
) {
    let t = tokens();
    let Some(p) = view.place(&it.path) else { return };
    let r = it.rect;
    let id = ui.scope_id().with(("group", &it.path));
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let name = tr(p.name());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, view.sel.has(&it.path), trf("Group: {name}", &[("name", name)]))
    });
    let head = Rect::from_min_size(r.min, vec2(r.width(), HEAD));
    let hot = resp.hovered();
    let on = p.edge.enabled;
    let color = view.color(&p.node.id);
    ui.painter().rect_filled(r, 12.0, theme::fade(Color32::WHITE, if depth.is_multiple_of(2) { 0.035 } else { 0.05 }));
    outline(ui, view, &it.path, r, hot, 12.0);
    ui.painter().circle_filled(pos2(r.left() + 15.0, head.center().y), 3.6, color);
    let close = Rect::from_center_size(pos2(r.right() - 16.0, head.center().y), Vec2::splat(20.0));
    if icons::button_at(ui, id.with("close"), Icon::Minus, close, &trf("Show {name} as one block", &[("name", name)]), Weight::Faint)
        .clicked()
    {
        toggles.push((p.edge.id, depth));
    }
    let tools = Rect::from_min_max(pos2(r.left() + 24.0, head.top()), pos2(close.left() - 2.0, head.bottom()));
    let bar = (r.width() * 0.12).clamp(0.0, 60.0);
    let end = block_tools(ui, view, &it.path, tools, hot || view.sel.has(&it.path), if bar > 24.0 { bar } else { 0.0 }, out);
    // How its blocks run, a click away from the other way.
    let mix = p.node.mode() == Mode::Mix;
    let m = Rect::from_center_size(pos2(end - 11.0, head.center().y), Vec2::splat(20.0));
    let tip = if mix {
        trf("{name} runs its blocks at the same time. Click: one after another", &[("name", name)])
    } else {
        trf("{name} runs its blocks one after another. Click: at the same time", &[("name", name)])
    };
    if icons::button_at(ui, id.with("mode"), if mix { Icon::Parallel } else { Icon::Sequence }, m, &tip, Weight::Normal).clicked() {
        let mode = if mix { Mode::Chain } else { Mode::Mix };
        out.push(set_block(&it.path, BlockEdit { mode: Some(mode), ..BlockEdit::default() }));
    }
    let ink = if on { t.text } else { t.text_faint };
    let x = r.left() + 25.0;
    let label = if p.strength < 0.995 { format!("{name}  {:.0}%", p.strength * 100.0) } else { name.to_owned() };
    widgets::text_at(ui, pos2(x, head.center().y), &label, theme::semibold(12.5), ink, m.left() - x - 4.0);
    if it.inside.is_empty() {
        let r = Rect::from_min_max(pos2(r.left() + PAD, head.bottom()), r.max - vec2(PAD, PAD));
        ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("Drop blocks here"), FontId::proportional(12.0), t.text_faint);
    }
    gaps.push(Gap { parent: p.node.id.clone(), index: p.node.inputs().len(), mark: r, area: r });
    handle(ui, view, it, &resp, name, out);
}

/// Shows where a dragged block would go, and puts it there.
fn land(ui: &Ui, view: &View<'_>, gaps: &[Gap], out: &mut Vec<Intent>) {
    if !super::is_dragging(ui) {
        return;
    }
    let from_global = ui.ctx().layer_transform_from_global(ui.layer_id()).unwrap_or_default();
    let Some(global) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())) else { return };
    let at = from_global * global;
    if !ui.clip_rect().contains(at) {
        return;
    }
    let hit = gaps.iter().filter(|g| g.area.contains(at)).min_by(|a, b| a.area.area().total_cmp(&b.area.area()));
    let (parent, index) = match hit {
        Some(g) => {
            let t = tokens();
            if g.mark.width() <= 4.5 || g.mark.height() <= 4.5 {
                ui.painter().rect_filled(g.mark, 2.0, t.accent);
            } else {
                ui.painter().rect_stroke(g.mark, 10.0, Stroke::new(2.5, t.accent), StrokeKind::Outside);
            }
            (g.parent.clone(), g.index)
        }
        // Anywhere else: at the end of the look, or aside.
        None => (LOOSE.to_owned(), usize::MAX),
    };
    if ui.input(|i| i.pointer.any_released())
        && let Some(what) = egui::DragAndDrop::take_payload::<Dragged>(ui.ctx())
    {
        out.extend(drop_into(view, &what, &parent, index, None));
    }
}
