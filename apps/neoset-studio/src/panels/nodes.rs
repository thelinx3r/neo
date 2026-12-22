//! The look as connected nodes: every block with a wire into the group (or the result) it feeds.
//! Drag from the dot at a block's right to a numbered input to connect it there; drop it on
//! nothing to put it aside. Drag things in from the library: onto nothing, onto a wire to put them
//! in between, or onto a group.

use std::collections::BTreeSet;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui::epaint::CubicBezierShape;
use neodag::project::{self, LOOK, LOOSE, OUT};
use neodag::{Command, EdgeId, Mode, NodeId};

use super::{Ask, Dragged, Intent, Path, ThumbKey, View, block_menu, block_tools, click_block, drop_into, want_thumb};
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};
use crate::widgets;

const W: f32 = 188.0;
const HEAD: f32 = 62.0;
const PORT: f32 = 20.0;
const COLUMN: f32 = 262.0;
const ROW_GAP: f32 = 16.0;

#[derive(Debug)]
pub struct NodesState {
    pub scene: Rect,
    pub fit: bool,
    /// Groups opened or closed against how they start.
    toggled: BTreeSet<EdgeId>,
    /// The block whose wire is being dragged.
    wiring: Option<Path>,
    size: Vec2,
}

impl Default for NodesState {
    fn default() -> Self {
        Self { scene: Rect::ZERO, fit: true, toggled: BTreeSet::new(), wiring: None, size: Vec2::ZERO }
    }
}

impl NodesState {
    fn is_open(&self, e: EdgeId, depth: usize) -> bool {
        (depth < 1) != self.toggled.contains(&e)
    }
}

/// A node on the canvas.
struct Item {
    path: Path,
    /// The node it is (the look for the result).
    node: NodeId,
    /// The box and input it feeds (`None`: the result, or put aside).
    feeds: Option<(usize, usize)>,
    rect: Rect,
    depth: usize,
    /// Its input dots, when it is an open group.
    ports: Vec<Pos2>,
}

impl Item {
    fn out(&self) -> Pos2 {
        pos2(self.rect.right(), self.rect.top() + HEAD / 2.0)
    }
}

fn height(view: &View<'_>, node: &str, open: bool) -> f32 {
    let ports = if open { view.node(node).map_or(0, |n| n.inputs().len()) + 1 } else { 0 };
    HEAD + if ports > 0 { ports as f32 * PORT + 8.0 } else { 0.0 }
}

/// Lays out the blocks feeding `parent` (an item already placed), each before the group it feeds.
fn feed(view: &View<'_>, st: &NodesState, items: &mut Vec<Item>, parent: usize) {
    let (node, path, depth, rect) = {
        let p = &items[parent];
        (p.node.clone(), p.path.clone(), p.depth, p.rect)
    };
    let Some(n) = view.node(&node) else { return };
    let mut heights = Vec::new();
    for e in n.inputs() {
        heights.push(span(view, st, &e.source, e.id, depth));
    }
    let total: f32 = heights.iter().sum::<f32>() + ROW_GAP * heights.len().saturating_sub(1) as f32;
    let mut y = rect.center().y - total / 2.0;
    for (i, e) in n.inputs().iter().enumerate() {
        let open = st.is_open(e.id, depth) && view.node(&e.source).is_some_and(|s| !view.is_single(s));
        let h = height(view, &e.source, open);
        let auto = pos2(rect.left() - COLUMN, y + (heights[i] - h) / 2.0);
        y += heights[i] + ROW_GAP;
        let at = e.pos.map_or(auto, |p| pos2(p[0], p[1]));
        let me = items.len();
        push(
            view,
            items,
            Item {
                path: [path.as_slice(), &[e.id]].concat(),
                node: e.source.clone(),
                feeds: Some((parent, i)),
                rect: Rect::from_min_size(at, vec2(W, h)),
                depth: depth + 1,
                ports: Vec::new(),
            },
            open,
        );
        if open && depth < 24 {
            feed(view, st, items, me);
        }
    }
}

fn push(view: &View<'_>, items: &mut Vec<Item>, mut it: Item, open: bool) {
    if open {
        let k = view.node(&it.node).map_or(0, |n| n.inputs().len());
        it.ports = (0..=k).map(|i| pos2(it.rect.left(), it.rect.top() + HEAD + PORT * (i as f32 + 0.5))).collect();
    }
    items.push(it);
}

/// How much height a block and everything that feeds it take.
fn span(view: &View<'_>, st: &NodesState, node: &str, e: EdgeId, depth: usize) -> f32 {
    let open = st.is_open(e, depth) && view.node(node).is_some_and(|s| !view.is_single(s)) && depth < 24;
    let own = height(view, node, open);
    if !open {
        return own;
    }
    let Some(n) = view.node(node) else { return own };
    let kids: f32 = n.inputs().iter().map(|k| span(view, st, &k.source, k.id, depth + 1)).sum();
    own.max(kids + ROW_GAP * n.inputs().len().saturating_sub(1) as f32)
}

fn lay_out(view: &View<'_>, st: &NodesState) -> Vec<Item> {
    let mut items = Vec::new();
    let h = height(view, LOOK, true) + 58.0;
    let result = Item {
        path: Path::new(),
        node: LOOK.into(),
        feeds: None,
        rect: Rect::from_min_size(pos2(0.0, -h / 2.0), vec2(W, h)),
        depth: 0,
        ports: Vec::new(),
    };
    push(view, &mut items, result, true);
    // The result's inputs sit under its picture.
    for p in &mut items[0].ports {
        p.y += 58.0;
    }
    feed(view, st, &mut items, 0);
    // Blocks put aside line up underneath, unless they were placed.
    let mut top = items.iter().map(|i| i.rect.bottom()).fold(f32::MIN, f32::max) + 60.0;
    if let Some(n) = view.node(LOOSE) {
        for e in n.inputs() {
            let open = view.node(&e.source).is_some_and(|s| !view.is_single(s)) && st.is_open(e.id, 1);
            let h = height(view, &e.source, open);
            let at = e.pos.map_or(pos2(-COLUMN, top), |p| pos2(p[0], p[1]));
            if e.pos.is_none() {
                top += h + ROW_GAP;
            }
            let me = items.len();
            push(
                view,
                &mut items,
                Item {
                    path: vec![e.id],
                    node: e.source.clone(),
                    feeds: None,
                    rect: Rect::from_min_size(at, vec2(W, h)),
                    depth: 1,
                    ports: Vec::new(),
                },
                open,
            );
            if open {
                feed(view, st, &mut items, me);
            }
        }
    }
    items
}

pub fn show(ui: &mut Ui, st: &mut NodesState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.horizontal(|ui| {
        if icons::button(ui, Icon::Compare, 22.0, tr("Fit all the nodes in view"), Weight::Normal).clicked() {
            st.fit = true;
        }
        if widgets::pill(ui, format!("+  {}", tr("Add a Block…"))).clicked() {
            out.push(Intent::Act(Action::AddBlock));
        }
        if widgets::pill(ui, tr("Tidy Up")).on_hover_text(tr(Action::TidyNodes.info().help)).clicked() {
            out.push(Intent::Act(Action::TidyNodes));
            st.fit = true;
        }
        let hint = tr("Drag a block's right dot to a numbered input to connect it. Double-click an empty spot to add something.");
        ui.add(egui::Label::new(RichText::new(hint).size(11.0).color(t.text_faint)).truncate());
    });
    let items = lay_out(view, st);
    let bounds = items.iter().fold(Rect::NOTHING, |b, i| b.union(i.rect));
    if std::mem::take(&mut st.fit) || st.scene.size() == Vec2::ZERO {
        st.scene = bounds.expand(30.0);
    } else if st.size != bounds.size() && !st.scene.contains_rect(bounds) && !ui.input(|i| i.pointer.any_down()) {
        st.scene = st.scene.union(bounds.expand(30.0));
    }
    st.size = bounds.size();
    let mut toggle = None;
    egui::Frame::new().fill(t.canvas).show(ui, |ui| {
        let mut scene = st.scene;
        let size = ui.available_size();
        let area = ui.available_rect_before_wrap();
        egui::Scene::new().zoom_range(0.08..=1.6).show(ui, &mut scene, |ui| {
            ui.set_clip_rect(ui.clip_rect());
            let empty = ui.interact(ui.clip_rect(), ui.scope_id().with("canvas"), Sense::click());
            if empty.double_clicked()
                && let Some(at) = empty.interact_pointer_pos()
            {
                out.push(Intent::Ask(Ask::Add { parent: LOOK.into(), index: None, pos: Some([at.x, at.y]) }));
            } else if empty.clicked() {
                out.push(Intent::Select(Path::new()));
            }
            for i in &items {
                wires(ui, view, &items, i);
            }
            for (i, it) in items.iter().enumerate() {
                if i == 0 {
                    result(ui, view, it, out);
                } else {
                    node(ui, st, view, it, &mut toggle, out);
                }
                ports(ui, view, it, out);
            }
            wiring(ui, st, view, &items, out);
            dropping(ui, view, &items, out);
        });
        st.scene = scene;
        if view.doc.is_blank() {
            let p = ui.painter_at(area);
            p.text(
                area.center_bottom() - vec2(0.0, size.y * 0.16),
                Align2::CENTER_CENTER,
                tr("Drag effects here from the Library, then connect them to the result"),
                FontId::proportional(13.0),
                t.text_dim,
            );
        }
    });
    if let Some(e) = toggle
        && !st.toggled.remove(&e)
    {
        st.toggled.insert(e);
    }
}

fn curve(a: Pos2, b: Pos2) -> [Pos2; 4] {
    let d = vec2(((b.x - a.x).abs() * 0.5).clamp(30.0, 160.0), 0.0);
    [a, a + d, b - d, b]
}

fn draw_curve(p: &egui::Painter, pts: [Pos2; 4], stroke: Stroke) {
    p.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, stroke));
}

fn wires(ui: &Ui, view: &View<'_>, items: &[Item], it: &Item) {
    let Some((parent, port)) = it.feeds else { return };
    let Some(to) = items[parent].ports.get(port) else { return };
    let t = tokens();
    let on = view.place(&it.path).is_some_and(|p| p.edge.enabled);
    let base = if on { view.color(&it.node) } else { t.text_faint };
    let stroke =
        if view.sel.has(&it.path) { Stroke::new(3.5, t.accent) } else { Stroke::new(2.2, theme::fade(base, if on { 0.8 } else { 0.35 })) };
    draw_curve(ui.painter(), curve(it.out(), *to), stroke);
}

fn result(ui: &mut Ui, view: &View<'_>, it: &Item, out: &mut Vec<Intent>) {
    let t = tokens();
    let r = it.rect;
    let resp = ui.interact(r, ui.scope_id().with("result"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Result")));
    ui.painter().rect_filled(r, 9.0, t.card);
    let pic = Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2(W - 12.0, 88.0));
    widgets::thumb(ui, want_thumb(view, ThumbKey::Block(Path::new()), out), pic, 6, false);
    let chosen = view.sel.path.is_empty() && view.sel.item.is_none();
    ui.painter().rect_stroke(r, 9.0, Stroke::new(2.0, if chosen { t.accent } else { theme::fade(t.accent, 0.5) }), StrokeKind::Inside);
    widgets::text_at(ui, pos2(r.left() + 10.0, r.top() + 106.0), tr("Result"), theme::semibold(12.5), t.text, 80.0);
    if resp.clicked() {
        out.push(Intent::Select(Path::new()));
    }
}

fn node(ui: &mut Ui, st: &mut NodesState, view: &View<'_>, it: &Item, toggle: &mut Option<EdgeId>, out: &mut Vec<Intent>) {
    let t = tokens();
    let Some(p) = view.place(&it.path) else { return };
    let r = it.rect;
    let id = ui.scope_id().with(("node", &it.path));
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let name = tr(p.name());
    let selected = view.sel.has(&it.path);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, trf("Node: {name}", &[("name", name)])));
    let hot = ui.rect_contains_pointer(r);
    let on = p.edge.enabled;
    let loose = project::root_of(view.graph(), &it.path) == LOOSE;
    ui.painter().rect_filled(r, 8.0, if hot { t.hover } else { t.card });
    let pic = Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2(58.0, HEAD - 12.0));
    widgets::thumb(ui, want_thumb(view, ThumbKey::Block(it.path.clone()), out), pic, 5, !on);
    ui.painter().circle_filled(pic.left_bottom() + vec2(6.0, -6.0), 3.2, view.color(&p.node.id));
    let x = pic.right() + 7.0;
    let ink = if on { t.text } else { t.text_faint };
    let group = !view.is_single(p.node);
    let room = r.right() - x - if group { 24.0 } else { 6.0 };
    widgets::text_at(ui, pos2(x, r.top() + 15.0), name, theme::semibold(12.0), ink, room);
    let mut sub = if on { format!("{:.0}%", p.strength * 100.0) } else { tr("off").to_owned() };
    if let Some(m) = &p.edge.mask {
        sub = format!("{sub} · {}", crate::masks::label(Some(m)));
    }
    if group {
        let b = Rect::from_center_size(pos2(r.right() - 14.0, r.top() + 15.0), Vec2::splat(18.0));
        let open = !it.ports.is_empty();
        let tip = if open { trf("Close {name}", &[("name", name)]) } else { trf("Open {name} to see its blocks", &[("name", name)]) };
        if icons::button_at(ui, id.with("open"), if open { Icon::Down } else { Icon::Right }, b, &tip, Weight::Normal).clicked()
            || resp.double_clicked()
        {
            *toggle = Some(p.edge.id);
        }
        if !open {
            sub = format!("{sub} · {}", trf("{n} inside", &[("n", &p.node.inputs().len().to_string())]));
        }
    }
    let tools = Rect::from_min_max(pos2(x, r.top() + 32.0), pos2(r.right() - 8.0, r.top() + 54.0));
    let end = block_tools(ui, view, &it.path, tools, hot || selected, 0.0, out);
    widgets::text_at(ui, pos2(x, tools.center().y - 3.0), &sub, FontId::proportional(10.5), t.text_faint, end - x);
    super::strength_bar(
        ui,
        view,
        &it.path,
        Rect::from_min_size(pos2(x, tools.bottom() - 4.0), vec2((end - x).max(20.0), 3.0)),
        id.with("bar"),
    );
    // Used more than once: a change inside shows everywhere it is used.
    if view.look.users_of(&p.node.id).len() > 1 && !p.node.is_genesis() {
        let b = Rect::from_center_size(pic.right_top() + vec2(-8.0, 9.0), Vec2::splat(13.0));
        ui.painter().circle_filled(b.center(), 8.5, theme::fade(Color32::BLACK, 0.6));
        icons::paint(ui.painter(), Icon::Link, b, t.warning);
    }
    let line = if selected {
        Stroke::new(2.5, t.accent)
    } else if view.pointed.contains(&it.path) {
        Stroke::new(2.0, t.warning)
    } else if loose {
        Stroke::new(1.0, theme::fade(t.warning, 0.5))
    } else {
        Stroke::new(1.0, if hot { t.text_faint } else { t.field_border })
    };
    ui.painter().rect_stroke(r, 8.0, line, StrokeKind::Inside);
    click_block(ui, &resp, &it.path, out);
    resp.context_menu(|ui| block_menu(ui, view, &it.path, out));
    if resp.dragged() && resp.drag_delta() != Vec2::ZERO {
        let at = r.min + resp.drag_delta();
        let cmd = Command::BlockPlace { parent: p.parent.id.clone(), edge: p.edge.id, pos: Some([at.x, at.y]) };
        out.push(Intent::Run { cmd, merge: Some(format!("place:{:?}", it.path)) });
    }
    // The dot its wire starts from.
    let port = Rect::from_center_size(it.out(), Vec2::splat(20.0));
    let pr = ui.interact(port, id.with("out"), Sense::drag());
    pr.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Connect {name}", &[("name", name)])));
    let busy = pr.hovered() || pr.dragged();
    let color = if busy { t.accent } else { view.color(&p.node.id) };
    ui.painter().circle(it.out(), if busy { 7.0 } else { 5.0 }, t.canvas, Stroke::new(2.4, color));
    if pr.drag_started() {
        st.wiring = Some(it.path.clone());
    }
    pr.on_hover_text(tr(
        "Drag to a numbered input to connect it there. Hold Ctrl to use it in both places. Drop on nothing to put it aside.",
    ));
}

/// The numbered inputs of a group: 1 runs first.
fn ports(ui: &mut Ui, view: &View<'_>, it: &Item, out: &mut Vec<Intent>) {
    let t = tokens();
    let Some(n) = view.node(&it.node).filter(|_| !it.ports.is_empty()) else { return };
    let chain = n.mode() == Mode::Chain;
    let last = it.ports.len() - 1;
    for (i, at) in it.ports.iter().enumerate() {
        let text_at = *at + vec2(12.0, 0.0);
        if i == last {
            let r = Rect::from_center_size(*at + vec2(16.0, 0.0), Vec2::splat(17.0));
            let name = if it.path.is_empty() { tr("the look").to_owned() } else { view.title(&it.path) };
            let tip = trf("Add a block to {name}", &[("name", &name)]);
            if icons::button_at(ui, ui.scope_id().with(("add-in", &it.path)), Icon::Plus, r, &tip, Weight::Faint).clicked() {
                out.push(Intent::Ask(Ask::Add { parent: it.node.clone(), index: None, pos: None }));
            }
            ui.painter().circle(*at, 4.0, t.canvas, Stroke::new(1.5, t.field_border));
            continue;
        }
        let Some(e) = n.inputs().get(i) else { continue };
        ui.painter().circle(*at, 4.5, t.canvas, Stroke::new(2.0, view.color(&e.source)));
        let name = view.node(&e.source).map_or("", |s| tr(project::block_name(e, s)));
        let label = if chain { format!("{}  {name}", i + 1) } else { name.to_owned() };
        widgets::text_at(ui, text_at, &label, FontId::proportional(10.5), t.text_dim, W - 24.0);
    }
}

fn pointer(ui: &Ui) -> Option<Pos2> {
    let to = ui.ctx().layer_transform_from_global(ui.layer_id()).unwrap_or_default();
    ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos())).map(|p| to * p)
}

/// The group and input at `at`: `(item, position)`.
fn port_at(items: &[Item], at: Pos2) -> Option<(usize, usize)> {
    items.iter().enumerate().rev().filter(|(_, it)| !it.ports.is_empty()).find_map(|(i, it)| {
        let near = it.rect.expand2(vec2(26.0, 8.0)).contains(at);
        let k = it.ports.iter().enumerate().min_by(|a, b| (a.1.y - at.y).abs().total_cmp(&(b.1.y - at.y).abs())).map(|(k, _)| k)?;
        near.then_some((i, k))
    })
}

/// The wire being pulled from a block, and where it goes.
fn wiring(ui: &Ui, st: &mut NodesState, view: &View<'_>, items: &[Item], out: &mut Vec<Intent>) {
    let Some(path) = st.wiring.clone() else { return };
    let (Some(at), Some(from)) = (pointer(ui), items.iter().find(|i| i.path == path)) else {
        st.wiring = None;
        return;
    };
    let t = tokens();
    let target = port_at(items, at).filter(|(i, _)| items[*i].path != path && !items[*i].path.starts_with(&path));
    let end = target.map_or(at, |(i, k)| items[i].ports[k]);
    draw_curve(ui.painter(), curve(from.out(), end), Stroke::new(3.0, t.accent));
    if let Some((i, k)) = target {
        ui.painter().rect_stroke(items[i].rect.expand(3.0), 10.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
        ui.painter().circle_filled(items[i].ports[k], 6.0, t.accent);
    }
    if !ui.input(|i| i.pointer.any_released()) {
        return;
    }
    st.wiring = None;
    let both = ui.input(|i| i.modifiers.command);
    match target {
        Some((i, k)) if both => {
            let Some((parent, edge)) = project::edge_at(view.graph(), &path) else { return };
            let to = items[i].node.clone();
            out.push(Intent::Run { cmd: Command::BlockLink { parent, edge, to, index: Some(k) }, merge: None });
        }
        Some((i, k)) => out.extend(drop_into(view, &Dragged::Block(path), &items[i].node, k, None)),
        // Let go over nothing (not a short slip of the hand): put aside, where it is.
        None if from.feeds.is_some() && at.distance(from.out()) > 40.0 => {
            out.extend(drop_into(view, &Dragged::Block(path), LOOSE, usize::MAX, None));
        }
        None => {}
    }
}

/// Something dragged in from the library or another view.
fn dropping(ui: &Ui, view: &View<'_>, items: &[Item], out: &mut Vec<Intent>) {
    if !super::is_dragging(ui) {
        return;
    }
    let Some(at) = pointer(ui).filter(|p| ui.clip_rect().contains(*p)) else { return };
    let t = tokens();
    let port = port_at(items, at);
    // A wire under the pointer: in between.
    let wire = items.iter().find_map(|it| {
        let (parent, k) = it.feeds?;
        let to = *items[parent].ports.get(k)?;
        let c = CubicBezierShape::from_points_stroke(curve(it.out(), to), false, Color32::TRANSPARENT, Stroke::NONE);
        (1..20).any(|i| c.sample(i as f32 / 20.0).distance(at) < 14.0).then_some((it, parent, k))
    });
    let (parent, gap, pos) = if let Some((i, k)) = port {
        ui.painter().rect_stroke(items[i].rect.expand(3.0), 10.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
        ui.painter().circle_filled(items[i].ports[k], 6.0, t.accent);
        (items[i].node.clone(), k, None)
    } else if let Some((it, parent, k)) = wire {
        draw_curve(ui.painter(), curve(it.out(), items[parent].ports[k]), Stroke::new(4.0, t.accent));
        // After the block the wire comes from.
        (items[parent].node.clone(), k + 1, None)
    } else {
        ui.painter().rect_stroke(Rect::from_min_size(at, vec2(W, HEAD)), 8.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
        (LOOSE.to_owned(), usize::MAX, Some([at.x, at.y]))
    };
    if ui.input(|i| i.pointer.any_released())
        && let Some(what) = egui::DragAndDrop::take_payload::<Dragged>(ui.ctx())
    {
        out.extend(drop_into(view, &what, &parent, gap, pos));
    }
}

/// Commands that let every block find its own place again.
pub fn tidy(view: &View<'_>) -> Vec<Command> {
    [LOOK, LOOSE]
        .into_iter()
        .flat_map(|root| project::places(view.graph(), root))
        .filter_map(|path| project::locate(view.graph(), &path).map(|p| (p.parent.id.clone(), p.edge)))
        .filter(|(parent, e)| e.pos.is_some() && parent != OUT)
        .map(|(parent, e)| Command::BlockPlace { parent, edge: e.id, pos: None })
        .collect()
}
