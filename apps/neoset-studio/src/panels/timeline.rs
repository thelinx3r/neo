//! The timeline: every version of the look, newest first, with a picture of each. Going back and
//! changing something starts a branch; nothing is ever lost.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::{Against, Ask, Intent, Peek, ThumbKey, View, want_thumb};
use crate::history::{History, Kind, Version, VersionId};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};
use crate::widgets;

#[derive(Debug, Default)]
pub struct TimelineState {
    /// Only named, starred and saved versions, and the current one.
    pub milestones: bool,
    /// The version last scrolled to.
    seen: Option<VersionId>,
}

const LANES: [Color32; 6] = [
    Color32::from_rgb(55, 142, 240),
    Color32::from_rgb(240, 160, 60),
    Color32::from_rgb(120, 200, 110),
    Color32::from_rgb(220, 100, 160),
    Color32::from_rgb(160, 130, 240),
    Color32::from_rgb(90, 200, 200),
];

fn lane_color(l: usize) -> Color32 {
    LANES[l % LANES.len()]
}

/// The branch each version is drawn on: the first is the one that leads to the current version;
/// each other branch takes the first lane free where it runs.
fn lanes(h: &History) -> BTreeMap<VersionId, usize> {
    let order: BTreeMap<VersionId, usize> = h.iter().enumerate().map(|(i, v)| (v.id, i)).collect();
    let mut lane: BTreeMap<VersionId, usize> = BTreeMap::new();
    // Every branch as the run of versions it adds, with where it starts and ends.
    let mut runs: Vec<Vec<VersionId>> = Vec::new();
    let mut main: Vec<VersionId> = h.ancestry();
    main.reverse();
    // The current version's own continuation (what Redo follows) is on the main lane too.
    while let Some(next) = main.last().and_then(|id| h.get(*id)).and_then(|v| v.next.or_else(|| h.children(v.id).last().copied())) {
        if h.get(next).is_none() || main.contains(&next) {
            break;
        }
        main.push(next);
    }
    for id in &main {
        lane.insert(*id, 0);
    }
    runs.push(main);
    for v in h.iter() {
        if lane.contains_key(&v.id) || runs.iter().any(|r| r.contains(&v.id)) {
            continue;
        }
        let mut run = vec![v.id];
        while let Some(n) = run.last().and_then(|id| h.children(*id).into_iter().find(|c| !runs.iter().any(|r| r.contains(c)))) {
            run.push(n);
        }
        runs.push(run);
    }
    let mut taken: Vec<Vec<(usize, usize)>> = vec![vec![(0, usize::MAX)]];
    for run in runs.iter().skip(1) {
        let at = |id: &VersionId| order.get(id).copied().unwrap_or(0);
        let from = run.first().and_then(|id| h.get(*id)).and_then(|v| v.parent).map_or(0, |p| at(&p));
        let to = run.last().map_or(from, at);
        let free = |used: &Vec<(usize, usize)>| used.iter().all(|(a, b)| to < *a || from > *b);
        let l = taken.iter().position(free).unwrap_or(taken.len());
        if l == taken.len() {
            taken.push(Vec::new());
        }
        taken[l].push((from, to));
        for id in run {
            lane.insert(*id, l);
        }
    }
    lane
}

fn ago(at: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(at, |d| d.as_secs());
    match now.saturating_sub(at) {
        0..45 => tr("just now").to_owned(),
        s @ 45..3600 => trf("{n} min ago", &[("n", &(s / 60).max(1).to_string())]),
        s @ 3600..86400 => trf("{n} h ago", &[("n", &(s / 3600).to_string())]),
        s => trf("{n} days ago", &[("n", &(s / 86400).to_string())]),
    }
}

fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::Start => Icon::Picture,
        Kind::Value => Icon::Filter,
        Kind::Shape => Icon::Grid,
        Kind::Control => Icon::DiamondFull,
    }
}

pub fn show(ui: &mut Ui, st: &mut TimelineState, view: &View<'_>, out: &mut Vec<Intent>) {
    let h = &view.doc.history;
    let current = h.current().map(|v| v.id);
    ui.horizontal(|ui| {
        let items = [(false, tr("Every step"), ""), (true, tr("Milestones"), tr("Only versions with a name or a star, and saved presets"))];
        ui.scope(|ui| {
            // The rest is for the flag.
            ui.set_max_width((ui.available_width() - 30.0).min(180.0));
            widgets::segmented(ui, &items, &mut st.milestones);
        });
        if let Some(v) = h.current()
            && icons::button(ui, Icon::Flag, 22.0, tr("Name this version, to find it again"), Weight::Normal).clicked()
        {
            out.push(Intent::Ask(Ask::Version(v.id)));
        }
    });
    ui.add_space(3.0);
    let lane = lanes(h);
    let shown: Vec<&Version> = h.iter().filter(|v| !st.milestones || v.is_milestone() || Some(v.id) == current).collect();
    let wide = ui.available_width() > 1.7 * ui.available_height().max(1.0);
    let scroll = st.seen != current;
    st.seen = current;
    let count = lane.values().max().map_or(1, |m| m + 1);
    if wide {
        across(ui, view, &shown, &lane, count, scroll, out);
    } else {
        down(ui, view, &shown, &lane, count, scroll, out);
    }
}

/// What can be done with a version, and what pointing at it does.
fn handle(view: &View<'_>, v: &Version, resp: &egui::Response, out: &mut Vec<Intent>) {
    let current = view.doc.history.current().map(|c| c.id) == Some(v.id);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, trf("Version: {name}", &[("name", &v.title())])));
    if resp.clicked() && !current {
        out.push(Intent::Go(v.id));
    }
    if resp.hovered() && !current {
        out.push(Intent::Peek(Peek::Version(v.id)));
    }
    resp.context_menu(|ui| {
        let mut line = |ui: &mut Ui, icon: Icon, text: &str, on: bool, i: Intent| {
            if widgets::menu_line(ui, Some(icon), tr(text), "", on).clicked() {
                out.push(i);
                ui.close();
            }
        };
        line(ui, Icon::Undo, "Go back to this version", !current, Intent::Go(v.id));
        line(ui, Icon::Compare, "Compare with it", !current, Intent::Against(Against::Version(v.id)));
        ui.separator();
        line(ui, Icon::Flag, "Name it…", true, Intent::Ask(Ask::Version(v.id)));
        line(
            ui,
            if v.starred { Icon::StarFull } else { Icon::Star },
            if v.starred { "Take the star off" } else { "Mark it with a star" },
            true,
            Intent::Star(v.id),
        );
        // What the open version grew from cannot go.
        let needed = view.doc.history.ancestry().contains(&v.id);
        ui.separator();
        line(ui, Icon::Trash, "Forget it and what came after", !needed, Intent::ForgetVersion(v.id));
    });
}

fn marks(ui: &Ui, v: &Version, at: Pos2, hot: bool, out: &mut Vec<Intent>) {
    if hot || v.starred {
        let r = Rect::from_center_size(at, Vec2::splat(20.0));
        let (icon, tip) = if v.starred { (Icon::StarFull, tr("Take the star off")) } else { (Icon::Star, tr("Mark it with a star")) };
        if icons::button_at(ui, ui.scope_id().with(("star", v.id)), icon, r, tip, if v.starred { Weight::On } else { Weight::Normal })
            .clicked()
        {
            out.push(Intent::Star(v.id));
        }
    }
}

/// What happened, and more about it: the name given to it goes first.
fn words(view: &View<'_>, v: &Version) -> (String, String) {
    let mut more = Vec::new();
    if v.name.is_some() {
        more.push(v.change.text());
    }
    if let Some(p) = v.saved_as.as_deref().and_then(|p| view.node(p)) {
        more.push(trf("saved as {name}", &[("name", tr(&p.name))]));
    }
    if !v.change.why.is_empty() {
        more.push(v.change.why.clone());
    }
    more.push(ago(v.at));
    (v.title(), more.join(" · "))
}

fn down(
    ui: &mut Ui,
    view: &View<'_>,
    shown: &[&Version],
    lane: &BTreeMap<VersionId, usize>,
    lanes: usize,
    scroll: bool,
    out: &mut Vec<Intent>,
) {
    const ROW: f32 = 44.0;
    const LANE: f32 = 14.0;
    let t = tokens();
    let current = view.doc.history.current().map(|v| v.id);
    egui::ScrollArea::vertical().id_salt("timeline").auto_shrink([false; 2]).show(ui, |ui| {
        let n = shown.len();
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), n as f32 * ROW + 8.0), Sense::hover());
        // Newest on top.
        let y_of = |i: usize| area.top() + (n - 1 - i) as f32 * ROW + ROW / 2.0;
        let x_of = |l: usize| area.left() + 10.0 + l.min(5) as f32 * LANE;
        let row_of: BTreeMap<VersionId, usize> = shown.iter().enumerate().map(|(i, v)| (v.id, i)).collect();
        let left = x_of(lanes.min(6) - 1) + 14.0;
        links(ui, view, shown, &row_of, lane, |i, l| pos2(x_of(l), y_of(i)), true);
        for (i, v) in shown.iter().enumerate() {
            let r = Rect::from_min_size(pos2(left - 6.0, y_of(i) - ROW / 2.0 + 1.0), vec2(area.right() - left + 6.0, ROW - 2.0));
            let resp = ui.interact(r, ui.scope_id().with(("version", v.id)), Sense::click());
            let is_current = current == Some(v.id);
            let hot = ui.rect_contains_pointer(r);
            if is_current || hot {
                ui.painter().rect_filled(r, t.radius, if is_current { theme::fade(t.accent, 0.28) } else { t.hover });
            }
            let l = lane.get(&v.id).copied().unwrap_or(0);
            knot(ui, v, pos2(x_of(l), y_of(i)), lane_color(l), is_current);
            let pic = Rect::from_min_size(r.min + vec2(6.0, 4.0), vec2(48.0, ROW - 10.0));
            if ui.is_rect_visible(r) {
                widgets::thumb(ui, want_thumb(view, ThumbKey::Version(v.id), out), pic, 4, false);
            }
            let x = pic.right() + 8.0;
            let (title, more) = words(view, v);
            let w = r.right() - x - if hot || v.starred { 24.0 } else { 4.0 };
            widgets::text_at(ui, pos2(x, r.top() + 14.0), &title, theme::semibold(11.5), t.text, w);
            let icon = Rect::from_center_size(pos2(x + 5.0, r.top() + 29.0), Vec2::splat(10.0));
            icons::paint(ui.painter(), kind_icon(v.change.kind), icon, t.text_faint);
            widgets::text_at(ui, pos2(x + 14.0, r.top() + 29.0), &more, FontId::proportional(10.0), t.text_faint, w - 14.0);
            handle(view, v, &resp, out);
            marks(ui, v, pos2(r.right() - 13.0, r.center().y), hot, out);
            if scroll && is_current {
                ui.scroll_to_rect(r.expand(ROW), None);
            }
        }
    });
}

fn across(
    ui: &mut Ui,
    view: &View<'_>,
    shown: &[&Version],
    lane: &BTreeMap<VersionId, usize>,
    lanes: usize,
    scroll: bool,
    out: &mut Vec<Intent>,
) {
    let t = tokens();
    let card = vec2(118.0, 104.0);
    let (step, row) = (card.x + 12.0, card.y + 26.0);
    let current = view.doc.history.current().map(|v| v.id);
    egui::ScrollArea::both().id_salt("timeline-across").auto_shrink([false; 2]).show(ui, |ui| {
        let size = vec2(shown.len() as f32 * step + 12.0, lanes as f32 * row + 4.0).max(ui.available_size());
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let row_of: BTreeMap<VersionId, usize> = shown.iter().enumerate().map(|(i, v)| (v.id, i)).collect();
        let at = |i: usize, l: usize| area.min + vec2(i as f32 * step + card.x / 2.0 + 4.0, l as f32 * row + 10.0);
        links(ui, view, shown, &row_of, lane, at, false);
        for (i, v) in shown.iter().enumerate() {
            let l = lane.get(&v.id).copied().unwrap_or(0);
            let c = at(i, l);
            let r = Rect::from_min_size(pos2(c.x - card.x / 2.0, c.y + 10.0), card);
            let resp = ui.interact(r, ui.scope_id().with(("version", v.id)), Sense::click());
            let is_current = current == Some(v.id);
            let hot = ui.rect_contains_pointer(r);
            ui.painter().rect_filled(r, 7.0, if hot { t.hover } else { t.card });
            knot(ui, v, c, lane_color(l), is_current);
            let pic = Rect::from_min_size(r.min, vec2(card.x, 66.0));
            if ui.is_rect_visible(r) {
                widgets::thumb(ui, want_thumb(view, ThumbKey::Version(v.id), out), pic, 6, false);
            }
            let (title, more) = words(view, v);
            widgets::text_at(ui, pos2(r.left() + 6.0, pic.bottom() + 12.0), &title, theme::semibold(11.0), t.text, card.x - 12.0);
            widgets::text_at(ui, pos2(r.left() + 6.0, pic.bottom() + 27.0), &more, FontId::proportional(9.5), t.text_faint, card.x - 12.0);
            if is_current {
                ui.painter().rect_stroke(r, 7.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
            }
            handle(view, v, &resp.on_hover_text(format!("{title}\n{more}")), out);
            marks(ui, v, pic.right_top() + vec2(-13.0, 13.0), hot, out);
            if scroll && is_current {
                ui.scroll_to_rect(r.expand(step), None);
            }
        }
    });
}

/// The lines from each version to the one it grew from (the nearest shown one).
fn links(
    ui: &Ui,
    view: &View<'_>,
    shown: &[&Version],
    row_of: &BTreeMap<VersionId, usize>,
    lane: &BTreeMap<VersionId, usize>,
    at: impl Fn(usize, usize) -> Pos2,
    vertical: bool,
) {
    let l_of = |id: VersionId| lane.get(&id).copied().unwrap_or(0);
    for (i, v) in shown.iter().enumerate() {
        let mut parent = v.parent;
        while let Some(p) = parent.filter(|p| !row_of.contains_key(p)) {
            parent = view.doc.history.get(p).and_then(|x| x.parent);
        }
        let Some((p, j)) = parent.and_then(|p| row_of.get(&p).map(|j| (p, *j))) else { continue };
        let (a, b) = (at(j, l_of(p)), at(i, l_of(v.id)));
        let stroke = Stroke::new(2.0, lane_color(l_of(v.id)));
        if a.x == b.x || a.y == b.y {
            ui.painter().line_segment([a, b], stroke);
        } else {
            // Out of the old branch at once, then along its own.
            let bend = if vertical { pos2(b.x, a.y - 18.0) } else { pos2(a.x + 26.0, b.y) };
            ui.painter().line_segment([a, bend], stroke);
            ui.painter().line_segment([bend, b], stroke);
        }
    }
}

fn knot(ui: &Ui, v: &Version, at: Pos2, color: Color32, current: bool) {
    let t = tokens();
    if v.is_milestone() {
        let r = 5.5;
        let pts = vec![at + vec2(0.0, -r), at + vec2(r, 0.0), at + vec2(0.0, r), at + vec2(-r, 0.0)];
        ui.painter().add(egui::Shape::convex_polygon(pts, color, Stroke::new(1.5, t.chrome)));
    } else {
        ui.painter().circle(at, 4.0, if current { color } else { t.chrome }, Stroke::new(2.0, color));
    }
    if current {
        ui.painter().circle_stroke(at, 7.5, Stroke::new(1.5, t.text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Change;

    #[test]
    fn branches_get_lanes_of_their_own_and_the_current_one_comes_first() {
        let mut h = History::default();
        let push = |h: &mut History, s: &str| h.push(Vec::new(), Change::new(Kind::Value, s), 0, 0);
        let a = push(&mut h, "a");
        let b = push(&mut h, "b");
        let c = push(&mut h, "c");
        assert!(h.go(a));
        let d = push(&mut h, "d");
        let e = push(&mut h, "e");
        let l = lanes(&h);
        assert_eq!([a, d, e].map(|i| l[&i]), [0, 0, 0]);
        assert_eq!(l[&b], l[&c]);
        assert_ne!(l[&b], 0);
    }
}
