//! The graph view: the NeoDAG as columns of levels, genesis nodes on the left and the biggest
//! looks on the right, with every path drawn. Drag a node to arrange it, drag from a node's
//! right-hand port onto another node to use it there, and zoom or pan freely.

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui::epaint::CubicBezierShape;
use neodag::{Category, Command, Graph, Node, NodeId};

use super::library::node_menu;
use super::{Intent, View};
use crate::i18n::tr;
use crate::theme::{self, tokens};

const NODE: Vec2 = Vec2::new(184.0, 44.0);
const COLUMN: f32 = 250.0;
const ROW: f32 = 56.0;
/// Rows in one column before a level spills into another.
const MAX_ROWS: usize = 28;

/// The graph view's own state.
#[derive(Debug)]
pub struct GraphState {
    pub scene_rect: Rect,
    /// Shows only the selected node, what it is built from, and what uses it.
    pub focus: bool,
    /// Fits the view to the graph on the next frame.
    pub fit: bool,
    connect_from: Option<NodeId>,
    layout_key: Option<(u64, Option<NodeId>, bool)>,
    layout: BTreeMap<NodeId, Pos2>,
}

impl Default for GraphState {
    fn default() -> Self {
        Self { scene_rect: Rect::ZERO, focus: true, fit: true, connect_from: None, layout_key: None, layout: BTreeMap::new() }
    }
}

impl GraphState {
    /// `focus`: start around the selection (else the whole NeoDAG).
    pub fn with_focus(focus: bool) -> Self {
        Self { focus, ..Self::default() }
    }
}

/// Columns by level; inside a level, by family colour then name.
fn auto_layout(g: &Graph, view: &View<'_>, only: Option<&BTreeSet<NodeId>>) -> BTreeMap<NodeId, Pos2> {
    let mut by_level: BTreeMap<u32, Vec<&Node>> = BTreeMap::new();
    for n in g.nodes() {
        if only.is_none_or(|s| s.contains(&n.id)) {
            by_level.entry(view.facts.level(&n.id)).or_default().push(n);
        }
    }
    let tallest = by_level.values().map(|v| v.len().min(MAX_ROWS)).max().unwrap_or(1) as f32;
    let mut out = BTreeMap::new();
    let mut x = 0.0;
    for nodes in by_level.values_mut() {
        nodes.sort_by_key(|n| {
            (view.facts.category.get(&n.id).copied().flatten().map_or(9, category_rank), n.family.clone(), n.name.clone())
        });
        for chunk in nodes.chunks(MAX_ROWS) {
            let top = (tallest - chunk.len() as f32) * ROW / 2.0;
            for (i, n) in chunk.iter().enumerate() {
                out.insert(n.id.clone(), Pos2::new(x, top + i as f32 * ROW));
            }
            x += COLUMN;
        }
        x += 30.0;
    }
    out
}

fn category_rank(c: Category) -> u8 {
    Category::ALL.iter().position(|k| *k == c).map_or(9, |i| i as u8)
}

/// The nodes shown around `id`: what it is built from, and what uses it directly.
fn neighbourhood(view: &View<'_>, id: &str) -> BTreeSet<NodeId> {
    let mut set = view.graph.descendants(id);
    set.insert(id.to_owned());
    set.extend(view.facts.users_of(id).iter().map(|(p, _)| p.clone()));
    set
}

pub fn show(ui: &mut Ui, st: &mut GraphState, view: &View<'_>, rev: u64, out: &mut Vec<Intent>) {
    ui.horizontal(|ui| {
        let before = st.focus;
        ui.selectable_value(&mut st.focus, true, tr("Around selection"))
            .on_hover_text(tr("The selected node, everything it is built from, and the nodes that use it"));
        ui.selectable_value(&mut st.focus, false, tr("Whole NeoDAG"));
        if st.focus != before {
            st.fit = true;
        }
        if crate::widgets::pill(ui, tr("Fit")).on_hover_text(tr("Fit the graph in view")).clicked() {
            st.fit = true;
        }
        ui.separator();
        for c in Category::ALL {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, theme::category_color(Some(c)));
            ui.label(RichText::new(tr(c.label())).small().color(tokens().text_dim));
        }
        // The hint goes only where it fits; on a narrow panel the legend comes first.
        let hint = tr("Drag a node's ● onto another node to use it there");
        let small = egui::TextStyle::Small.resolve(ui.style());
        let width = ui.painter().layout_no_wrap(hint.to_string(), small, tokens().text_dim).size().x;
        if ui.available_width() > width + 2.0 * ui.spacing().item_spacing.x {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(hint).small().color(tokens().text_dim));
            });
        }
    });

    let focus_root = if st.focus { view.selected.map(str::to_owned) } else { None };
    let key = (rev, focus_root.clone(), st.focus);
    if st.layout_key.as_ref() != Some(&key) {
        if st.layout_key.as_ref().is_none_or(|k| k.1 != key.1 || k.2 != key.2) {
            st.fit = true;
        }
        let layout = match &focus_root {
            Some(root) => auto_layout(view.graph, view, Some(&neighbourhood(view, root))),
            None if st.focus => BTreeMap::new(),
            None => {
                let auto = auto_layout(view.graph, view, None);
                view.graph
                    .nodes()
                    .map(|n| {
                        (n.id.clone(), n.ui.pos.map_or_else(|| auto.get(&n.id).copied().unwrap_or(Pos2::ZERO), |p| Pos2::new(p[0], p[1])))
                    })
                    .collect()
            }
        };
        // Around the selection, nodes come and go as paths change: keep them all in view.
        if st.focus && !layout.keys().eq(st.layout.keys()) {
            st.fit = true;
        }
        st.layout = layout;
        st.layout_key = Some(key);
    }
    if st.layout.is_empty() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| ui.label(RichText::new(tr("Select a node to see how it is built")).color(tokens().text_dim)));
        return;
    }
    if std::mem::take(&mut st.fit) {
        let mut bounds = Rect::NOTHING;
        for p in st.layout.values() {
            bounds = bounds.union(Rect::from_min_size(*p, NODE));
        }
        st.scene_rect = bounds.expand(40.0);
    }

    let movable = !st.focus;
    let layout = &mut st.layout;
    let connect_from = &mut st.connect_from;
    let scene = egui::Scene::new().zoom_range(0.08..=2.5);
    let resp = egui::Frame::new().fill(tokens().canvas).show(ui, |ui| {
        scene.show(ui, &mut st.scene_rect, |ui| {
            draw_edges(ui, view, layout);
            let mut moves = Vec::new();
            let mut drop_at = None;
            for (id, pos) in layout.iter() {
                let Some(n) = view.graph.node(id) else { continue };
                let rect = Rect::from_min_size(*pos, NODE);
                let r = ui.interact(
                    rect,
                    ui.scope_id().with(("graph-node", id)),
                    if movable { Sense::click_and_drag() } else { Sense::click() },
                );
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, view.selected == Some(id.as_str()), &n.name));
                draw_node(ui, view, n, rect, r.hovered());
                // A node dragged from the library (or a stack) onto this one becomes its path.
                if !n.is_genesis() && r.dnd_hover_payload::<super::DragNode>().is_some() {
                    ui.painter().rect_stroke(rect.expand(3.0), 6.0, Stroke::new(2.0, tokens().accent), egui::StrokeKind::Outside);
                }
                if let Some(d) = r.dnd_release_payload::<super::DragNode>() {
                    out.push(super::connect(view, id, &d.0, None).unwrap_or_else(Intent::Explain));
                }
                if r.clicked() {
                    if ui.input(|i| i.modifiers.command) {
                        out.push(Intent::Mark(id.clone()));
                    } else {
                        out.push(Intent::Select(id.clone()));
                    }
                }
                if r.double_clicked() {
                    out.push(Intent::Pin(Some(id.clone())));
                }
                if movable && r.dragged() && r.drag_delta() != Vec2::ZERO {
                    moves.push((id.clone(), *pos + r.drag_delta()));
                }
                let r = r.on_hover_text(if n.description.is_empty() { n.name.clone() } else { n.description.clone() });
                r.context_menu(|ui| node_menu(ui, view, id, out));
                // The output port: drag it onto a node to use this node there.
                let port = Rect::from_center_size(Pos2::new(rect.max.x, rect.center().y), Vec2::splat(14.0));
                let pr = ui.interact(port, ui.scope_id().with(("graph-port", id)), Sense::drag());
                let pc = if pr.hovered() || pr.dragged() { tokens().accent } else { view.facts.color(id) };
                ui.painter().circle(port.center(), 5.0, tokens().canvas, Stroke::new(2.0, pc));
                if pr.drag_started() {
                    *connect_from = Some(id.clone());
                }
                if pr.dragged()
                    && let Some(p) = pr.interact_pointer_pos()
                {
                    let a = port.center();
                    let bez = CubicBezierShape::from_points_stroke(
                        [a, a + Vec2::new(60.0, 0.0), p - Vec2::new(60.0, 0.0), p],
                        false,
                        Color32::TRANSPARENT,
                        Stroke::new(2.0, tokens().accent),
                    );
                    ui.painter().add(bez);
                }
                if pr.drag_stopped() {
                    drop_at = pr.interact_pointer_pos();
                }
            }
            if let (Some(p), Some(from)) = (drop_at, connect_from.take()) {
                let target = layout.iter().find(|(_, pos)| Rect::from_min_size(**pos, NODE).contains(p)).map(|(id, _)| id.clone());
                if let Some(parent) = target.filter(|t| *t != from) {
                    out.push(super::connect(view, &parent, &from, None).unwrap_or_else(Intent::Explain));
                }
            }
            for (id, p) in moves {
                layout.insert(id.clone(), p);
                out.push(Intent::Run { cmd: Command::NodeMove { id: id.clone(), pos: [p.x, p.y] }, merge: Some(format!("move:{id}")) });
            }
        })
    });
    let _ = resp;
}

fn draw_edges(ui: &Ui, view: &View<'_>, layout: &BTreeMap<NodeId, Pos2>) {
    let painter = ui.painter();
    let sel = view.selected;
    for (id, pos) in layout {
        let Some(n) = view.graph.node(id) else { continue };
        let to = Pos2::new(pos.x, pos.y + NODE.y / 2.0);
        for e in n.inputs() {
            let Some(src) = layout.get(&e.source) else { continue };
            let from = Pos2::new(src.x + NODE.x, src.y + NODE.y / 2.0);
            let touches = sel == Some(id.as_str()) || sel == Some(e.source.as_str());
            let chosen = view.selected_path == Some(e.id) && sel == Some(id.as_str());
            let base = view.facts.color(&e.source);
            let (width, color) = if chosen {
                (3.0, tokens().accent)
            } else if touches {
                (2.0, theme::fade(base, 0.95))
            } else if sel.is_some() {
                (1.0, theme::fade(base, 0.22))
            } else {
                (1.2, theme::fade(base, 0.5))
            };
            let color = if e.enabled { color } else { theme::fade(tokens().text_dim, 0.3) };
            let dx = ((to.x - from.x).abs() * 0.5).max(40.0);
            painter.add(CubicBezierShape::from_points_stroke(
                [from, from + Vec2::new(dx, 0.0), to - Vec2::new(dx, 0.0), to],
                false,
                Color32::TRANSPARENT,
                Stroke::new(width, color),
            ));
        }
    }
}

fn draw_node(ui: &Ui, view: &View<'_>, n: &Node, rect: Rect, hovered: bool) {
    let p = ui.painter();
    let color = view.facts.color(&n.id);
    let selected = view.selected == Some(n.id.as_str());
    let fill = if hovered { tokens().hover } else { tokens().card };
    p.rect_filled(rect, 6.0, fill);
    p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(4.0, rect.height())), egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, color);
    let stroke = if selected { Stroke::new(2.0, tokens().accent) } else { Stroke::new(1.0, tokens().field_border) };
    p.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
    let name: String = if n.name.chars().count() > 24 { n.name.chars().take(23).collect::<String>() + "…" } else { n.name.clone() };
    p.text(rect.min + Vec2::new(12.0, 13.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), tokens().text);
    let sub = if n.is_genesis() {
        n.spec().map(|s| tr(s.category.label()).to_owned()).unwrap_or_default()
    } else {
        let k = n.inputs().len();
        format!("{} · {k} {}", theme::level_name(view.facts.level(&n.id)), if k == 1 { tr("path") } else { tr("paths") })
    };
    p.text(rect.min + Vec2::new(12.0, 31.0), Align2::LEFT_CENTER, sub, FontId::proportional(10.5), tokens().text_dim);
    if view.marked.contains(&n.id) {
        p.circle_filled(rect.right_top() + Vec2::new(-10.0, 10.0), 4.0, tokens().agent);
    }
    if view.pinned == Some(n.id.as_str()) {
        p.text(rect.right_top() + Vec2::new(-22.0, 11.0), Align2::CENTER_CENTER, "📌", FontId::proportional(10.0), tokens().accent);
    }
}
