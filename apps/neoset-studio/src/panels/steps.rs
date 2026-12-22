//! The look as a list of steps, first to last: the plainest way to see and change what happens to
//! the picture. Groups open to show the steps inside. Drag a step to move it, into a group too.

use std::collections::BTreeSet;

use eframe::egui::{self, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use neodag::project::{LOOK, LOOSE};
use neodag::{EdgeId, Mode, NodeId};

use super::{Ask, Dragged, Intent, Path, ThumbKey, View, block_menu, block_tools, click_block, drop_into, want_thumb};
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};
use crate::widgets;

#[derive(Debug, Default)]
pub struct StepsState {
    /// The groups shown open.
    pub open: BTreeSet<EdgeId>,
    /// Scroll to the selected step.
    pub reveal: bool,
}

const ROW: f32 = 40.0;
const INDENT: f32 = 18.0;

/// Where a dragged step would land.
struct Landing {
    parent: NodeId,
    gap: usize,
    /// The line between two steps, or the group it goes into.
    line: Option<Rect>,
    group: Option<Rect>,
}

pub fn show(ui: &mut Ui, st: &mut StepsState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    // A selected step inside a closed group opens the group.
    if st.reveal {
        st.open.extend(view.sel.path.iter().rev().skip(1));
    }
    egui::ScrollArea::vertical().id_salt("steps").auto_shrink([false; 2]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut landing = None;
        end_row(ui, Icon::Picture, tr("Your picture"));
        list(ui, st, view, LOOK, &mut Vec::new(), 0, &mut landing, out);
        let empty = view.node(LOOK).is_none_or(|n| n.inputs().is_empty());
        add_row(ui, view, empty, &mut landing, out);
        let aside = view.node(LOOSE).map_or(0, |n| n.inputs().len());
        if aside > 0 {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Put aside")).font(theme::semibold(11.5)).color(t.text_dim))
                .on_hover_text(tr("Not part of the look yet. Drag a block up to use it."));
            list(ui, st, view, LOOSE, &mut Vec::new(), 0, &mut landing, out);
        }
        ui.add_space(16.0);
        if let Some(l) = landing {
            if let Some(r) = l.line {
                ui.painter().rect_filled(r, 2.0, t.accent);
            }
            if let Some(r) = l.group {
                ui.painter().rect_stroke(r, t.radius, Stroke::new(2.0, t.accent), StrokeKind::Inside);
            }
            if ui.input(|i| i.pointer.any_released())
                && let Some(what) = egui::DragAndDrop::take_payload::<Dragged>(ui.ctx())
            {
                out.extend(drop_into(view, &what, &l.parent, l.gap, None));
            }
        }
    });
    st.reveal = false;
}

/// The unmoving first line: where the look begins.
fn end_row(ui: &mut Ui, icon: Icon, text: &str) {
    let t = tokens();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    icons::paint(ui.painter(), icon, Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), Vec2::splat(13.0)), t.text_dim);
    widgets::text_at(ui, pos2(r.left() + 28.0, r.center().y), text, FontId::proportional(11.0), t.text_dim, r.width() - 30.0);
}

fn add_row(ui: &mut Ui, view: &View<'_>, empty: bool, landing: &mut Option<Landing>, out: &mut Vec<Intent>) {
    let t = tokens();
    let h = if empty { 64.0 } else { 30.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Add a step")));
    let r = r.shrink2(vec2(2.0, 1.0));
    let ink = if resp.hovered() { t.text } else { t.text_dim };
    ui.painter().rect_stroke(r, t.radius, Stroke::new(1.0, if resp.hovered() { t.text_faint } else { t.field_border }), StrokeKind::Inside);
    let text = if empty { tr("Add the first step, or drag one here") } else { tr("Add a step") };
    let g = widgets::fit_text(ui, &format!("+  {text}"), FontId::proportional(12.0), ink, r.width() - 12.0);
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
    if resp.clicked() {
        out.push(Intent::Act(Action::AddBlock));
    }
    if super::is_dragging(ui) && resp.contains_pointer() {
        let gap = view.node(LOOK).map_or(0, |n| n.inputs().len());
        *landing = Some(Landing { parent: LOOK.into(), gap, line: None, group: Some(r) });
    }
}

fn list(
    ui: &mut Ui,
    st: &mut StepsState,
    view: &View<'_>,
    parent: &str,
    path: &mut Path,
    depth: usize,
    landing: &mut Option<Landing>,
    out: &mut Vec<Intent>,
) {
    let Some(n) = view.node(parent) else { return };
    let chain = n.mode() == Mode::Chain && parent != LOOSE;
    let count = n.inputs().len();
    for (i, e) in n.inputs().iter().enumerate() {
        path.push(e.id);
        step(ui, st, view, parent, path, (i, count, chain), depth, landing, out);
        path.pop();
    }
}

fn step(
    ui: &mut Ui,
    st: &mut StepsState,
    view: &View<'_>,
    parent: &str,
    path: &mut Path,
    (i, count, chain): (usize, usize, bool),
    depth: usize,
    landing: &mut Option<Landing>,
    out: &mut Vec<Intent>,
) {
    let t = tokens();
    let Some(p) = view.place(path) else { return };
    let group = !view.is_single(p.node);
    let open = group && st.open.contains(&p.edge.id);
    let on = p.edge.enabled;
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let rect = Rect::from_min_max(pos2(full.left() + depth as f32 * INDENT, full.top()), full.max);
    let id = ui.scope_id().with(("step", &*path));
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let name = tr(p.name());
    let selected = view.sel.has(path);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, trf("Step: {name}", &[("name", name)])));
    let hot = ui.rect_contains_pointer(rect);
    let painter = ui.painter();
    let fill = if selected {
        theme::fade(t.accent, 0.30)
    } else if hot {
        t.hover
    } else {
        t.card
    };
    painter.rect_filled(rect, t.radius, fill);
    if selected {
        painter.rect_stroke(rect, t.radius, Stroke::new(1.0, t.accent), StrokeKind::Inside);
    }
    if view.pointed.contains(path.as_slice()) {
        painter.rect_stroke(rect, t.radius, Stroke::new(1.5, t.warning), StrokeKind::Inside);
    }
    for d in 0..depth {
        let x = full.left() + d as f32 * INDENT + 8.0;
        painter.line_segment([pos2(x, full.top() - 2.0), pos2(x, full.bottom())], Stroke::new(1.0, t.field_border));
    }
    // Its number, or the mark of blocks that run side by side.
    let c = pos2(rect.left() + 12.0, rect.center().y);
    if hot {
        icons::paint(painter, Icon::Grip, Rect::from_center_size(c, Vec2::splat(14.0)), t.text_dim);
    } else if chain {
        painter.text(c, egui::Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(11.0), t.text_faint);
    } else {
        painter.circle_filled(c, 2.5, t.text_faint);
    }
    let pic = Rect::from_min_size(pos2(rect.left() + 24.0, rect.top() + 4.0), vec2(46.0, ROW - 8.0));
    widgets::thumb(ui, want_thumb(view, ThumbKey::Block(path.clone()), out), pic, 4, !on);
    ui.painter().circle_filled(pic.left_bottom() + vec2(5.0, -5.0), 3.0, view.color(&p.node.id));
    let mut x = pic.right() + 7.0;
    if group {
        let r = Rect::from_center_size(pos2(x + 6.0, rect.center().y), Vec2::splat(18.0));
        let tip = if open {
            trf("Close {name}", &[("name", name)])
        } else {
            match p.node.inputs().len() {
                1 => trf("Open {name}: 1 step inside", &[("name", name)]),
                n => trf("Open {name}: {n} steps inside", &[("name", name), ("n", &n.to_string())]),
            }
        };
        if icons::button_at(ui, id.with("open"), if open { Icon::Down } else { Icon::Right }, r, &tip, Weight::Normal).clicked()
            && !st.open.remove(&p.edge.id)
        {
            st.open.insert(p.edge.id);
        }
        x += 18.0;
    }
    // Where there is little room, the strength bar goes below the icons and leaves it to the name.
    let narrow = rect.width() < 290.0;
    let bar = if narrow { 0.0 } else { (rect.width() * 0.16).clamp(22.0, 52.0) };
    let end = block_tools(ui, view, path, rect, hot || selected, bar, out);
    if narrow {
        let r = Rect::from_min_size(pos2(rect.right() - 38.0, rect.bottom() - 6.0), vec2(34.0, 3.0));
        super::strength_bar(ui, view, path, r, id.with("bar"));
    }
    let ink = if on { t.text } else { t.text_faint };
    widgets::text_at(ui, pos2(x, rect.top() + 13.0), name, theme::semibold(12.0), ink, end - x);
    let mut sub = Vec::new();
    if !on {
        sub.push(tr("off").to_owned());
    } else if p.strength < 0.995 {
        sub.push(format!("{:.0}%", p.strength * 100.0));
    }
    if let Some(m) = &p.edge.mask {
        sub.push(crate::masks::label(Some(m)));
    }
    if group {
        let how = if p.node.mode() == Mode::Mix { tr("side by side") } else { tr("in a row") };
        sub.push(match p.node.inputs().len() {
            0 => tr("empty").to_owned(),
            1 => tr("1 step").to_owned(),
            n => trf("{n} steps {how}", &[("n", &n.to_string()), ("how", how)]),
        });
    } else {
        sub.push(super::block_kind(view, p.node));
    }
    widgets::text_at(ui, pos2(x, rect.top() + 27.0), &sub.join(" · "), FontId::proportional(10.5), t.text_faint, end - x);

    click_block(ui, &resp, path, out);
    if resp.double_clicked() && group && !st.open.remove(&p.edge.id) {
        st.open.insert(p.edge.id);
    }
    if st.reveal && view.sel.path == *path {
        ui.scroll_to_rect(rect, None);
    }
    resp.context_menu(|ui| block_menu(ui, view, path, out));
    resp.dnd_set_drag_payload(Dragged::Block(path.clone()));
    if resp.dragged() {
        super::library::ghost(ui, view, &ThumbKey::Block(path.clone()), name);
        ui.painter().rect_filled(rect, t.radius, theme::fade(Color32::BLACK, 0.45));
    }
    if super::is_dragging(ui)
        && let Some(at) =
            ui.input(|i| i.pointer.hover_pos()).filter(|a| full.expand2(vec2(0.0, 1.0)).contains(*a) && ui.clip_rect().contains(*a))
    {
        let k = (at.y - full.top()) / ROW;
        let line = |y: f32| Some(Rect::from_min_size(pos2(rect.left(), y - 1.5), vec2(rect.width(), 3.0)));
        *landing = Some(if group && (0.28..0.72).contains(&k) {
            Landing { parent: p.node.id.clone(), gap: p.node.inputs().len(), line: None, group: Some(rect) }
        } else if k < 0.5 {
            Landing { parent: parent.to_owned(), gap: i, line: line(full.top() - 1.0), group: None }
        } else if open && !p.node.inputs().is_empty() {
            // Just under an open group is its first place.
            Landing { parent: p.node.id.clone(), gap: 0, line: line(full.bottom() + 1.0), group: None }
        } else {
            Landing { parent: parent.to_owned(), gap: (i + 1).min(count), line: line(full.bottom() + 1.0), group: None }
        });
    }
    if open {
        let node = p.node.id.clone();
        list(ui, st, view, &node, path, depth + 1, landing, out);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
        let at = pos2(r.left() + (depth + 1) as f32 * INDENT + 12.0, r.center().y);
        let ink = if resp.hovered() { t.text } else { t.text_faint };
        let text = trf("+  Add inside {name}", &[("name", name)]);
        widgets::text_at(ui, at, &text, FontId::proportional(11.0), ink, r.right() - at.x);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
        if resp.clicked() {
            out.push(Intent::Ask(Ask::Add { parent: node, index: None, pos: None }));
        }
    }
}
