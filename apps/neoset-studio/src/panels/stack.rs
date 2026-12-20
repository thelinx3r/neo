//! The stack view: one node as a tower of stacked blocks. Genesis bricks lie on the ground;
//! every block rests on the blocks it is built from, one row per level, so a path that skips
//! levels shows as a pillar reaching up to the block that uses it.

use eframe::egui::{self, Align2, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use neodag::stack::{self, Block};
use neodag::{BlendMode, NodeId};

use super::{Intent, View};
use crate::i18n::{tr, trf};
use crate::theme::{self, tokens};

const UNIT: f32 = 106.0;
const BRICK_H: f32 = 40.0;
const ROW_H: f32 = 58.0;
const STUD: Vec2 = Vec2::new(22.0, 6.0);

/// The stack view's own state.
#[derive(Debug)]
pub struct StackState {
    pub scene_rect: Rect,
    pub fit: bool,
    pub depth: u32,
    /// The node the stack shows, and the ones above it that were opened on the way.
    trail: Vec<NodeId>,
    last_selected: Option<NodeId>,
    own_click: bool,
    /// A block of this stack is being dragged.
    own_drag: bool,
    /// The shape of what the stack showed last (its node, width and number of blocks).
    shape: Option<(NodeId, u64, u32)>,
}

impl Default for StackState {
    fn default() -> Self {
        Self {
            scene_rect: Rect::ZERO,
            fit: true,
            depth: 8,
            trail: Vec::new(),
            last_selected: None,
            own_click: false,
            own_drag: false,
            shape: None,
        }
    }
}

impl StackState {
    fn root(&self) -> Option<&NodeId> {
        self.trail.last()
    }
}

struct Placed<'a> {
    block: &'a Block,
    rect: Rect,
    /// Top of the pillar up to the block that uses it.
    reach: f32,
}

/// Places blocks: x from the genesis bricks below each block, y from its level.
fn place<'a>(b: &'a Block, x0: f32, top_level: u32, parent_bottom: Option<f32>, out: &mut Vec<Placed<'a>>) {
    let y = (top_level - b.level.min(top_level)) as f32 * ROW_H;
    let rect = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(b.width as f32 * UNIT - 6.0, BRICK_H));
    out.push(Placed { block: b, rect, reach: parent_bottom.unwrap_or(y) });
    let mut x = x0;
    for c in &b.children {
        place(c, x, top_level, Some(rect.max.y + 2.0), out);
        x += c.width as f32 * UNIT;
    }
}

/// Shows the stack of the selection (or of `only`, a node the person cannot select, such as a
/// NeoAgent proposal being previewed).
pub fn show(ui: &mut Ui, st: &mut StackState, view: &View<'_>, only: Option<&NodeId>, out: &mut Vec<Intent>) {
    if let Some(root) = only {
        return preview_stack(ui, st, view, root);
    }
    // Follow the selection made elsewhere; a click inside the stack keeps the stack in place.
    let selected = view.selected.map(str::to_owned);
    if selected != st.last_selected {
        if !st.own_click
            && let Some(s) = &selected
        {
            st.trail = vec![s.clone()];
            st.fit = true;
        }
        st.last_selected = selected;
    }
    st.own_click = false;
    st.trail.retain(|id| view.graph.node(id).is_some());

    ui.horizontal(|ui| {
        if st.trail.is_empty() {
            ui.label(RichText::new(tr("Select a node to see its stack")).color(tokens().text_dim));
        }
        let mut cut = None;
        for (i, id) in st.trail.iter().enumerate() {
            if i > 0 {
                ui.label(RichText::new("›").color(tokens().text_dim));
            }
            let last = i + 1 == st.trail.len();
            let text = RichText::new(view.name_of(id));
            if ui.selectable_label(last, if last { text.strong() } else { text }).clicked() && !last {
                cut = Some(i + 1);
            }
        }
        if let Some(c) = cut {
            st.trail.truncate(c);
            st.fit = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::widgets::pill(ui, tr("Fit")).on_hover_text(tr("Fit the stack in view")).clicked() {
                st.fit = true;
            }
            let mut depth = f64::from(st.depth);
            let spec = crate::widgets::NumberSpec {
                lo: 1.0,
                hi: 12.0,
                default: Some(8.0),
                log: false,
                decimals: 0,
                suffix: "",
                label: tr("Depth"),
            };
            if crate::widgets::number(ui, &mut depth, spec) {
                st.depth = depth.round() as _;
            }
            ui.label(tr("Depth")).on_hover_text(tr("How many levels of blocks the stack shows below the top"));
            ui.label(RichText::new(tr("Double-click a block to open it")).small().color(tokens().text_dim));
        });
    });
    let Some(root) = st.root().cloned() else { return };
    let Some(top) = stack::build(view.graph, &root, st.depth) else { return };
    let mut placed = Vec::new();
    place(&top, 0.0, top.level, None, &mut placed);
    // Fit again when the stack changes shape (another node, a path added or removed), not
    // when a value changes.
    let shape = (root.clone(), top.width as u64, placed.len() as u32);
    if st.shape.as_ref() != Some(&shape) {
        st.fit = true;
        st.shape = Some(shape);
    }
    if std::mem::take(&mut st.fit) {
        let mut bounds = Rect::NOTHING;
        for p in &placed {
            bounds = bounds.union(p.rect);
        }
        st.scene_rect = bounds.expand2(Vec2::new(30.0, 40.0));
    }
    let mut clicked: Option<(&Block, bool)> = None;
    let mut dropped: Option<(NodeId, NodeId)> = None;
    // A block dragged out of this stack and let go over it again is not a request to add it.
    if !egui::DragAndDrop::has_any_payload(ui.ctx()) {
        st.own_drag = false;
    }
    let mut own_drag = st.own_drag;
    let frame = egui::Frame::new().fill(tokens().canvas).show(ui, |ui| {
        egui::Scene::new().zoom_range(0.1..=2.0).show(ui, &mut st.scene_rect, |ui| {
            // Ground line under the genesis row.
            if let Some(ground) = placed.iter().map(|p| p.rect.max.y).reduce(f32::max) {
                let w = top.width as f32 * UNIT;
                ui.painter().line_segment(
                    [Pos2::new(-12.0, ground + 6.0), Pos2::new(w + 6.0, ground + 6.0)],
                    Stroke::new(2.0, tokens().field_border),
                );
            }
            for (i, p) in placed.iter().enumerate() {
                let b = p.block;
                // A block shared by two parents shows its whole subtree twice, so the place in
                // the stack (not only node, path and parent) tells its bricks apart.
                let id = ui.scope_id().with(("brick", i, &b.node, b.edge, &b.parent));
                let r = ui.interact(p.rect, id, Sense::click_and_drag());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &b.name));
                brick(ui, view, p, r.hovered());
                // Blocks can be dragged out (onto the paths, the graph, the picture), and a node
                // dropped on a block that has paths becomes one of them.
                r.dnd_set_drag_payload(super::DragNode(b.node.clone()));
                if r.drag_started() {
                    own_drag = true;
                }
                if !b.genesis && r.dnd_hover_payload::<super::DragNode>().is_some() {
                    ui.painter().rect_stroke(p.rect.expand(2.0), 4.0, Stroke::new(2.0, tokens().accent), egui::StrokeKind::Outside);
                }
                if !b.genesis
                    && let Some(d) = r.dnd_release_payload::<super::DragNode>()
                {
                    dropped = Some((b.node.clone(), d.0.clone()));
                }
                if r.clicked() {
                    clicked = Some((b, false));
                }
                if r.double_clicked() {
                    clicked = Some((b, true));
                }
                r.on_hover_text(tooltip(view, b));
            }
        });
    });
    st.own_drag = own_drag;
    if own_drag {
        dropped = None;
    }
    // Dropped on the stack but not on a block: a new path of the node the stack shows.
    if dropped.is_none()
        && !own_drag
        && let Some(d) = frame.response.dnd_release_payload::<super::DragNode>()
    {
        dropped = Some((root.clone(), d.0.clone()));
    }
    if frame.response.dnd_hover_payload::<super::DragNode>().is_some() {
        ui.painter().rect_stroke(frame.response.rect, 0.0, Stroke::new(1.5, theme::fade(tokens().accent, 0.6)), egui::StrokeKind::Inside);
    }
    if let Some((parent, source)) = dropped {
        out.push(super::connect(view, &parent, &source, None).unwrap_or_else(Intent::Explain));
    }
    if let Some((b, open)) = clicked {
        st.own_click = true;
        if open && !b.genesis {
            st.trail.push(b.node.clone());
            st.fit = true;
            out.push(Intent::Select(b.node.clone()));
        } else if let (Some(parent), Some(edge)) = (&b.parent, b.edge) {
            out.push(Intent::SelectPath(parent.clone(), edge));
        } else {
            out.push(Intent::Select(b.node.clone()));
        }
    }
}

/// A stack that can be looked at but not clicked into (its nodes are not in the NeoDAG yet).
fn preview_stack(ui: &mut Ui, st: &mut StackState, view: &View<'_>, root: &NodeId) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(trf("Stack of the proposal “{name}”", &[("name", view.name_of(root))])).strong().color(tokens().agent));
        ui.label(RichText::new(tr("Add it to your NeoDAG to edit it")).small().color(tokens().text_dim));
    });
    let Some(top) = stack::build(view.graph, root, st.depth) else { return };
    let mut placed = Vec::new();
    place(&top, 0.0, top.level, None, &mut placed);
    let mut bounds = Rect::NOTHING;
    for p in &placed {
        bounds = bounds.union(p.rect);
    }
    let mut rect = bounds.expand2(Vec2::new(30.0, 40.0));
    egui::Frame::new().fill(tokens().canvas).show(ui, |ui| {
        egui::Scene::new().zoom_range(0.1..=2.0).show(ui, &mut rect, |ui| {
            for (i, p) in placed.iter().enumerate() {
                let r = ui.interact(p.rect, ui.scope_id().with(("proposal-brick", i, &p.block.node, p.block.edge)), Sense::hover());
                brick(ui, view, p, r.hovered());
                r.on_hover_text(tooltip(view, p.block));
            }
        });
    });
    st.fit = true;
}

fn brick(ui: &Ui, view: &View<'_>, p: &Placed<'_>, hovered: bool) {
    let b = p.block;
    let painter = ui.painter();
    let base = view.facts.color(&b.node);
    let alpha = if b.enabled { 1.0 } else { 0.35 };
    let body = theme::fade(theme::shade(base, if hovered { 0.75 } else { 0.58 }), alpha);
    // Pillar to the block above, when the path skips levels.
    if p.reach < p.rect.min.y - 4.0 {
        let w = (p.rect.width() * 0.16).clamp(6.0, 18.0);
        let pillar =
            Rect::from_min_max(Pos2::new(p.rect.center().x - w / 2.0, p.reach), Pos2::new(p.rect.center().x + w / 2.0, p.rect.min.y));
        painter.rect_filled(pillar, 2.0, theme::fade(base, 0.25 * alpha));
    }
    // Studs on top, one per genesis brick underneath.
    let n = b.width.max(1);
    for i in 0..n {
        let cx = p.rect.min.x + (i as f32 + 0.5) * (p.rect.width() / n as f32);
        let stud = Rect::from_center_size(Pos2::new(cx, p.rect.min.y - STUD.y / 2.0 + 1.0), STUD);
        painter.rect_filled(stud, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, theme::fade(theme::shade(base, 0.7), alpha));
    }
    painter.rect_filled(p.rect, 5.0, body);
    painter.rect_filled(
        Rect::from_min_size(p.rect.min, Vec2::new(p.rect.width(), 3.0)),
        CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 },
        theme::fade(base, alpha),
    );
    let selected = view.selected == Some(b.node.as_str())
        || (b.edge.is_some() && b.edge == view.selected_path && b.parent.as_deref() == view.selected);
    if selected {
        painter.rect_stroke(p.rect.expand(1.5), 6.0, Stroke::new(2.0, tokens().accent), egui::StrokeKind::Outside);
    }
    let text = if b.enabled { tokens().text } else { tokens().text_dim };
    let max_chars = ((p.rect.width() - 12.0) / 6.9).max(3.0) as usize;
    let name: String = if b.name.chars().count() > max_chars {
        b.name.chars().take(max_chars.saturating_sub(1)).collect::<String>() + "…"
    } else {
        b.name.clone()
    };
    painter.text(p.rect.min + Vec2::new(8.0, 14.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), text);
    let mut facts = Vec::new();
    if b.parent.is_some() && b.opacity < 0.995 {
        facts.push(format!("{:.0}%", b.opacity * 100.0));
    }
    if b.blend != BlendMode::Normal {
        facts.push(tr(b.blend.label()).to_owned());
    }
    if !b.enabled {
        facts.push(tr("off").to_owned());
    }
    if b.shared {
        facts.push("🔗".to_owned());
    }
    if b.truncated {
        facts.push("…".to_owned());
    }
    painter.text(
        p.rect.min + Vec2::new(8.0, 30.0),
        Align2::LEFT_CENTER,
        facts.join(" · "),
        FontId::proportional(10.5),
        theme::fade(text, 0.75),
    );
    if b.mode == neodag::Mode::Mix && !b.genesis {
        painter.text(
            p.rect.right_top() + Vec2::new(-8.0, 12.0),
            Align2::RIGHT_CENTER,
            tr("mix"),
            FontId::proportional(10.0),
            theme::fade(text, 0.7),
        );
    }
}

fn tooltip(view: &View<'_>, b: &Block) -> String {
    let mut s = format!("{}  ·  {}", b.name, theme::level_name(b.level));
    if let Some(parent) = &b.parent {
        s += &format!(
            "\n{}",
            trf(
                "Used in {name} at {pct}% ({blend})",
                &[("name", view.name_of(parent)), ("pct", &format!("{:.0}", b.opacity * 100.0)), ("blend", tr(b.blend.label()))]
            )
        );
    }
    if b.shared {
        s += &format!("\n{}", tr("Shared: other nodes use it too, so changing it changes them as well"));
    }
    if b.truncated {
        s += &format!("\n{}", tr("Deeper blocks are hidden: raise the depth to see them"));
    }
    if let Some(n) = view.graph.node(&b.node)
        && !n.description.is_empty()
    {
        s += &format!("\n\n{}", n.description);
    }
    s
}
