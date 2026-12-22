//! The cards: one for each result, in the view and in the window at a block.

use std::rc::Rc;

use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use neoagent::cards::Kind;
use neoagent::cost;
use neoagent::model::Failure;
use neoagent::panel::{Dial, Panel};
use neodag::diff::{Difference, What};
use neodag::project::LOOK;
use neodag::{Command, EdgeId, Value};

use super::{Act, AgentState, Body, Choosing, Entry, Made, Pic, Want, art};
use crate::doc::mode_label;
use crate::glyphs;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::masks;
use crate::panels::face::{self, Face};
use crate::panels::{Intent, Peek, View, set_value};
use crate::theme::{self, tokens};
use crate::widgets;

/// Most changes listed on a card.
const ROWS: usize = 6;

/// A difference in words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    pub path: Vec<EdgeId>,
    pub block: String,
    pub what: String,
    pub from: String,
    pub to: String,
    /// Where on its range a number was and is.
    pub range: Option<(f32, f32)>,
}

impl Moved {
    /// All of it but the block, in one line.
    pub fn plain(&self) -> String {
        match (self.from.as_str(), self.to.as_str()) {
            ("", "") => self.what.clone(),
            ("", to) => format!("{} {to}", self.what),
            (from, to) => format!("{} {from} → {to}", self.what),
        }
    }
}

/// Says what a difference is.
pub fn moved(d: &Difference) -> Moved {
    let mut m = Moved { path: d.path.clone(), block: tr(&d.block).to_owned(), ..Moved::default() };
    let on = |b: bool| tr(if b { "on" } else { "off" }).to_owned();
    match &d.what {
        What::Added => tr("Added").clone_into(&mut m.what),
        What::Removed => tr("Taken out").clone_into(&mut m.what),
        What::Moved => tr("Moved to another place").clone_into(&mut m.what),
        What::Swapped(was) => m.what = trf("In place of {name}", &[("name", tr(was))]),
        What::Renamed(was) => (m.what, m.from, m.to) = (tr("Name").to_owned(), was.clone(), d.block.clone()),
        What::Switched(now) => (m.what, m.from, m.to) = (tr("Switched").to_owned(), String::new(), on(*now)),
        What::Blend(a, b) => {
            let name = |b: &neodag::BlendMode| tr(b.label()).to_owned();
            (m.what, m.from, m.to) = (tr("Blending").to_owned(), name(a), name(b));
        }
        What::Area(a, b) => (m.what, m.from, m.to) = (tr("Applies to").to_owned(), masks::label(a.as_ref()), masks::label(b.as_ref())),
        What::Combined(mode) => (m.what, m.to) = (tr("Runs its blocks").to_owned(), tr(mode_label(*mode)).to_lowercase()),
        What::Value(v) => {
            m.what = if v.setting.is_some() { tr(&v.spec.name).to_owned() } else { tr("Strength").to_owned() };
            (m.from, m.to) = (v.spec.show(&v.from), v.spec.show(&v.to));
            let unit = |x: &Value| x.as_f64().and_then(|x| v.spec.to_unit(x)).map(|k| k as f32);
            m.range = unit(&v.from).zip(unit(&v.to));
        }
        What::ControlAdded(name) => (m.what, m.to) = (tr("New control").to_owned(), name.clone()),
        What::ControlRemoved(name) => (m.what, m.to) = (tr("Control taken off").to_owned(), name.clone()),
    }
    m
}

/// One card of the view. The app draws the window at a block with the same parts.
pub fn entry(ui: &mut Ui, st: &mut AgentState, e: &mut Entry, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    if !e.open {
        closed(ui, st, e, out);
        return;
    }
    let frame = egui::Frame::new().fill(theme::shade(t.chrome, 1.12)).corner_radius(10).inner_margin(12.0);
    let r = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui, st, e, view, false, out);
    });
    art::ring(ui.painter(), r.response.rect.shrink(0.5), 10.0, 1.0, 0.05, 0.6);
}

/// The inside of a card; `small` at a block, where the big picture is in sight.
pub fn body(ui: &mut Ui, st: &mut AgentState, e: &mut Entry, view: &View<'_>, small: bool, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
    let mut next: Vec<String> = Vec::new();
    match &mut e.body {
        Body::Options(c) => {
            options(ui, st, e.id, c, small, out);
            next.clone_from(&c.card.next);
        }
        Body::Change(m) => {
            change(ui, e.id, m, view, small, out);
            if m.on && m.here {
                next.clone_from(&m.card.next);
            }
        }
        Body::Answer(a) => {
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                art::star(ui, r.center(), 8.0, false);
                ui.add(egui::Label::new(RichText::new(&a.text).size(13.0).color(t.text)).wrap());
            });
            blocks(ui, view, &a.blocks, out);
            next.clone_from(&a.next);
        }
        Body::Problem(f) => problem(ui, st, f, &e.want, out),
    }
    for l in &e.learned {
        ui.horizontal(|ui| {
            icons::paint(
                ui.painter(),
                Icon::Star,
                Rect::from_center_size(ui.cursor().left_top() + vec2(7.0, ui.available_height() * 0.5), Vec2::splat(12.0)),
                t.text_dim,
            );
            ui.add_space(18.0);
            let r = ui.add(egui::Label::new(RichText::new(trf("Noted: {what}", &[("what", l)])).size(11.0).color(t.text_dim)).truncate());
            r.on_hover_text(tr("NeoAgent remembers this on your computer. See or clear it in its settings."));
        });
    }
    if !next.is_empty() && !matches!(e.body, Body::Problem(_)) {
        let block = e.want.block().filter(|p| view.place(p).is_some()).cloned();
        ui.add_enabled_ui(!st.is_busy(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for n in &next {
                    if art::idea(ui, n).clicked() {
                        out.push(Intent::Agent(Act::Ask(Want { popup: e.want.popup, ..Want::change(n, block.clone()) })));
                    }
                }
            });
        });
    }
}

/// An earlier card, in one line.
fn closed(ui: &mut Ui, st: &mut AgentState, e: &mut Entry, out: &mut Vec<Intent>) {
    let t = tokens();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let (title, pic, on) = match &e.body {
        Body::Options(c) => (options_title(c), c.pics.get(c.taken.unwrap_or(0)).cloned(), true),
        Body::Change(m) => (m.card.title.clone(), Some(Rc::clone(&m.pic)), m.on && m.here),
        Body::Answer(a) => (a.text.clone(), None, true),
        Body::Problem(_) => (e.want.said(), None, false),
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Open the card: {name}", &[("name", &title)])));
    ui.painter().rect_filled(r, 8.0, if resp.hovered() { t.hover } else { theme::shade(t.chrome, 1.06) });
    let pr = Rect::from_min_size(r.min + vec2(5.0, 5.0), vec2(42.0, 28.0));
    match &pic {
        Some(p) => widgets::cover(ui.painter(), p.tex(ui.ctx()), pr, 4, if on { Color32::WHITE } else { Color32::from_white_alpha(70) }),
        None => art::star(ui, pr.center(), 7.0, false),
    }
    let mut right = r.right() - 8.0;
    if matches!(&e.body, Body::Change(m) if m.on && m.here) {
        let b = Rect::from_center_size(pos2(right - 11.0, r.center().y), Vec2::splat(22.0));
        let tip = trf("Take back “{name}” and nothing else", &[("name", &title)]);
        if icons::button_at(ui, resp.id.with("undo"), Icon::Undo, b, &tip, Weight::Normal).clicked() {
            out.push(Intent::Agent(Act::Undo(e.id)));
        }
        right -= 28.0;
    }
    let sub = match &e.body {
        Body::Options(c) => c.taken.map_or_else(
            || trf("{n} to choose from", &[("n", &c.pics.len().to_string())]),
            |i| trf("You chose {name}", &[("name", &c.card.choices[i].title)]),
        ),
        Body::Change(m) if !m.here => tr("On an earlier look").to_owned(),
        Body::Change(m) if !m.on => tr("Taken back").to_owned(),
        Body::Change(_) => tr("On your picture").to_owned(),
        Body::Answer(_) => e.want.said(),
        Body::Problem(_) => tr("Did not work").to_owned(),
    };
    let w = right - pr.right() - 10.0;
    widgets::text_at(ui, pos2(pr.right() + 9.0, r.top() + 12.0), &title, theme::semibold(12.0), if on { t.text } else { t.text_dim }, w);
    widgets::text_at(ui, pos2(pr.right() + 9.0, r.top() + 27.0), &sub, FontId::proportional(10.5), t.text_faint, w);
    if resp.clicked() {
        e.open = true;
        if let Body::Options(c) = &e.body
            && c.taken.is_none()
        {
            st.stage = Some(e.id);
        }
    }
}

pub fn options_title(c: &Choosing) -> String {
    if !c.card.title.is_empty() {
        return c.card.title.clone();
    }
    match c.card.kind {
        Kind::Directions => tr("Three ways your photo could go").to_owned(),
        Kind::Alternatives => tr("Alternatives").to_owned(),
        Kind::Question => tr("Which one do you mean?").to_owned(),
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).font(theme::semibold(14.0)).color(tokens().text)).wrap());
}

fn dim(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(tokens().text_dim)).wrap());
}

fn options(ui: &mut Ui, st: &mut AgentState, id: u64, c: &Choosing, small: bool, out: &mut Vec<Intent>) {
    let t = tokens();
    title(ui, &options_title(c));
    if !small && c.taken.is_none() {
        dim(ui, tr("Point at one to see it on your picture. Click it to make it yours."));
    }
    let n = c.pics.len().max(1);
    let gap = 8.0;
    let w = (ui.available_width() - gap * (n - 1) as f32) / n as f32;
    let h = (w / c.pics.first().map_or(1.5, |p| p.aspect()).clamp(0.6, 2.2)).min(130.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 20.0), Sense::hover());
    for (i, (pic, choice)) in c.pics.iter().zip(&c.card.choices).enumerate() {
        let r = Rect::from_min_size(pos2(row.left() + i as f32 * (w + gap), row.top()), vec2(w, h));
        let resp = ui.interact(r.with_max_y(row.bottom()), ui.scope_id().with(("choice", id, i)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Use {name}", &[("name", &choice.title)])));
        let taken = c.taken == Some(i);
        let faint = c.taken.is_some() && !taken && !resp.hovered();
        widgets::cover(ui.painter(), pic.tex(ui.ctx()), r, 6, if faint { Color32::from_white_alpha(110) } else { Color32::WHITE });
        if taken || resp.hovered() {
            art::ring(ui.painter(), r.shrink(1.0), 6.0, 2.0, 0.1, 1.0);
        }
        let ink = if taken || resp.hovered() { t.text } else { t.text_dim };
        let g = widgets::fit_text(ui, &choice.title, theme::semibold(11.5), ink, w);
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() + 5.0), g, ink);
        if resp.hovered() {
            st.next_peek = Some((Rc::clone(pic), choice.title.clone()));
        }
        let resp = if choice.why.is_empty() { resp } else { resp.on_hover_text(&choice.why) };
        if resp.clicked() {
            out.push(Intent::Agent(Act::Take(id, i)));
        }
    }
    ui.horizontal_wrapped(|ui| {
        if !small && st.stage != Some(id) && widgets::pill(ui, tr("Show Large")).clicked() {
            st.stage = Some(id);
        }
        if st.is_busy() {
            ui.disable();
        }
        if let Some(want) = st.entry_want(id).filter(|_| c.card.kind != Kind::Question)
            && widgets::pill(ui, tr("Three More")).on_hover_text(tr("Three quite different ones")).clicked()
        {
            out.push(Intent::Agent(Act::Ask(want)));
        }
    });
}

/// `before` and `after` in one picture; pointing at it moves the line between them.
pub fn compare(ui: &mut Ui, before: &Rc<Pic>, after: &Rc<Pic>, height: f32) {
    let w = ui.available_width();
    let h = (w / after.aspect()).min(height);
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let split = resp.hover_pos().map_or(0.5, |p| ((p.x - r.left()) / r.width()).clamp(0.0, 1.0));
    // What was there on the left, as everywhere in the studio.
    let p = ui.painter();
    widgets::cover(p, after.tex(ui.ctx()), r, 6, Color32::WHITE);
    let left = r.with_max_x(r.left() + r.width() * split);
    widgets::cover(&p.with_clip_rect(left.intersect(p.clip_rect())), before.tex(ui.ctx()), r, 6, Color32::WHITE);
    if split > 0.0 && split < 1.0 {
        let x = left.right();
        p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.5, theme::fade(Color32::WHITE, 0.9)));
    }
    widgets::caption(p, r.left_bottom() + vec2(7.0, -7.0), Align2::LEFT_BOTTOM, tr("Before"));
    widgets::caption(p, r.right_bottom() + vec2(-7.0, -7.0), Align2::RIGHT_BOTTOM, tr("After"));
}

fn change(ui: &mut Ui, id: u64, m: &mut Made, view: &View<'_>, small: bool, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.horizontal(|ui| {
        let w = ui.available_width() - 74.0;
        ui.allocate_ui(vec2(w, 20.0), |ui| title(ui, &m.card.title));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if !m.here {
                // The timeline leads back to it.
            } else if m.on {
                let tip = tr("Take back this change alone: what you did after it stays");
                if widgets::pill(ui, tr("Undo")).on_hover_text(tip).clicked() {
                    out.push(Intent::Agent(Act::Undo(id)));
                }
            } else if widgets::pill(ui, tr("Put Back")).on_hover_text(tr("Put this change on again")).clicked() {
                out.push(Intent::Agent(Act::Redo(id)));
            }
        });
    });
    if !m.card.why.is_empty() {
        dim(ui, &m.card.why);
    }
    if !m.here {
        compare(ui, &m.was, &m.pic, 140.0);
        let text = tr("This was on an earlier look. It is still there on the timeline.");
        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(t.text_faint)).wrap());
        return;
    }
    if !m.on {
        ui.label(RichText::new(tr("Taken back: your picture is as it was without it.")).size(11.5).color(t.text_faint));
        return;
    }
    // Controls made for the wish come first; without any, how much of it to keep.
    if let Some(p) = &m.card.panel {
        panel(ui, id, p, view, out);
    }
    if !small {
        compare(ui, &m.was, &m.pic, 140.0);
    }
    if m.card.panel.is_none() {
        amount(ui, id, m, out);
    }
    rows(ui, m, view, out);
}

/// How much of the change to keep.
fn amount(ui: &mut Ui, id: u64, m: &Made, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Amount")).size(12.0));
        let mut x = m.amount;
        let w = ui.available_width() - 44.0;
        if widgets::slider(ui, &mut x, 0.0..=1.5, false, w, Some(1.0), tr("Amount of this change")).changed() {
            out.push(Intent::Agent(Act::Amount(id, x)));
        }
        ui.label(RichText::new(format!("{:.0}%", m.amount * 100.0)).monospace().size(11.0).color(t.text_dim));
    });
}

/// What moved and why.
fn rows(ui: &mut Ui, m: &Made, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    // The controls of a panel are on the card already, and a new look is told by its blocks.
    let ours = |d: &&Difference| match d.what {
        _ if m.card.fresh => d.what == What::Added,
        What::ControlAdded(_) => m.card.panel.is_none(),
        _ => true,
    };
    let all: Vec<&Difference> = m.card.moved.iter().filter(ours).collect();
    if all.is_empty() {
        return;
    }
    ui.add_space(2.0);
    let title = if m.card.fresh { tr("What it is made of") } else { tr("What changed") };
    ui.label(RichText::new(title).font(theme::semibold(11.5)).color(t.text_dim));
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut said: Vec<EdgeId> = Vec::new();
    for d in all.iter().take(ROWS) {
        let mut w = moved(d);
        if m.card.fresh {
            w.what.clear();
        }
        if let [group @ .., _] = d.path.as_slice()
            && let Some(p) = view.place(group).filter(|p| !group.is_empty() && !view.is_single(p.node))
        {
            w.what = trf("{what}, in {group}", &[("what", &w.what), ("group", tr(p.name()))]);
        }
        let why = d.path.last().filter(|e| !said.contains(e)).and_then(|e| m.card.reasons.get(e)).map(String::as_str).unwrap_or_default();
        said.extend(d.path.last());
        row(ui, &w, why, view, out);
    }
    if all.len() > ROWS {
        let more = trf("and {n} more, all in Steps", &[("n", &(all.len() - ROWS).to_string())]);
        ui.label(RichText::new(more).size(11.0).color(t.text_faint));
    }
}

fn row(ui: &mut Ui, m: &Moved, why: &str, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let width = ui.available_width();
    let note = (!why.is_empty()).then(|| {
        let job = egui::text::LayoutJob::simple(why.to_owned(), FontId::proportional(11.0), t.text_dim, width - 26.0);
        ui.painter().layout_job(job)
    });
    let h = 20.0 + note.as_ref().map_or(0.0, |g| g.size().y + 3.0) + if m.range.is_some() { 6.0 } else { 0.0 };
    let there = view.place(&m.path);
    let (r, resp) = ui.allocate_exact_size(vec2(width, h), if there.is_some() { Sense::click() } else { Sense::hover() });
    let line = format!("{}: {}", m.block, m.plain());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, there.is_some(), &line));
    if resp.hovered() && there.is_some() {
        ui.painter().rect_filled(r.expand2(vec2(4.0, 0.0)), 4.0, t.hover);
        out.push(Intent::Peek(Peek::Lit(m.path.clone())));
    }
    let y = r.top() + 10.0;
    let tile = Rect::from_center_size(pos2(r.left() + 7.0, y), Vec2::splat(15.0));
    match there {
        Some(p) => glyphs::tile(ui.painter(), &Face::block(view, &m.path).sign, tile, 4.0.into(), t.chrome, face::faint(p.edge.enabled)),
        None => {
            ui.painter().circle_filled(tile.center(), 3.5, t.text_faint);
        }
    }
    let value = match (m.from.as_str(), m.to.as_str()) {
        ("", to) => to.to_owned(),
        (from, to) => format!("{from} → {to}"),
    };
    let font = FontId::monospace(10.5);
    let g = widgets::fit_text(ui, &value, font, t.text_dim, width * 0.45);
    let left = r.right() - g.size().x;
    ui.painter().galley(pos2(left, y - g.size().y / 2.0), g, t.text_dim);
    let name = widgets::text_at(ui, pos2(r.left() + 20.0, y), &m.block, theme::semibold(11.5), t.text, (left - r.left() - 24.0) * 0.62);
    widgets::text_at(ui, pos2(name.right() + 7.0, y), &m.what, FontId::proportional(11.0), t.text_faint, left - name.right() - 12.0);
    let mut y = r.top() + 20.0;
    if let Some((a, b)) = m.range {
        let rail = Rect::from_min_size(pos2(r.left() + 18.0, y + 1.0), vec2(width - 18.0, 2.0));
        ui.painter().rect_filled(rail, 1.0, t.field_border);
        let x = |k: f32| rail.left() + rail.width() * k.clamp(0.0, 1.0);
        let (lo, hi) = (x(a.min(b)), x(a.max(b)));
        art::fill(ui.painter(), Rect::from_min_max(pos2(lo, rail.top()), pos2(hi.max(lo + 2.0), rail.bottom())), 1.0, art::hue);
        ui.painter().circle_filled(pos2(x(b), rail.center().y), 2.8, t.text);
        y += 6.0;
    }
    if let Some(g) = note {
        ui.painter().galley(pos2(r.left() + 18.0, y), g, t.text_dim);
    }
    let resp = resp.on_hover_text(tr("Point: see what this block changes. Click: open it in the Inspector"));
    if resp.clicked() {
        out.push(Intent::Select(m.path.clone()));
    }
}

/// The blocks an answer is about.
fn blocks(ui: &mut Ui, view: &View<'_>, paths: &[Vec<EdgeId>], out: &mut Vec<Intent>) {
    if paths.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for p in paths {
            let Some(place) = view.place(p) else { continue };
            let r = widgets::chip(ui, &view.title(p), view.sel.has(p), Some(view.color(&place.node.id)));
            if r.hovered() {
                out.push(Intent::Peek(Peek::Lit(p.clone())));
            }
            if r.clicked() {
                out.push(Intent::Select(p.clone()));
            }
        }
    });
}

fn problem(ui: &mut Ui, st: &mut AgentState, f: &Failure, want: &Want, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(4.0, 16.0), Sense::hover());
        ui.painter().rect_filled(r, 2.0, t.warning);
        let text = trf("“{what}” did not work", &[("what", &want.said())]);
        ui.add(egui::Label::new(RichText::new(text).font(theme::semibold(12.5))).wrap());
    });
    dim(ui, tr(&f.to_string()));
    ui.horizontal_wrapped(|ui| {
        let settings = matches!(f, Failure::BadKey | Failure::NoModel | Failure::NotAllowed | Failure::Limit | Failure::NoCredit);
        if settings && widgets::pill(ui, tr("NeoAgent Settings")).clicked() {
            st.settings = true;
        }
        if st.is_busy() {
            ui.disable();
        }
        if widgets::pill(ui, tr("Try Again")).clicked() {
            out.push(Intent::Agent(Act::Ask(want.clone())));
        }
    });
}

// ------------------------------------------------------------------------------------------------
// Controls made for a wish

fn dial_value(view: &View<'_>, d: &Dial) -> Option<f64> {
    view.node(LOOK)?.settings().iter().find(|m| m.key == d.key)?.default_value().as_f64()
}

/// The controls NeoAgent made, with a pad for two of them and named positions.
fn panel(ui: &mut Ui, id: u64, p: &Panel, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let there: Vec<(usize, &Dial, f64)> = p.dials.iter().enumerate().filter_map(|(i, d)| Some((i, d, dial_value(view, d)?))).collect();
    if there.is_empty() {
        return;
    }
    let value = |i: usize| there.iter().find(|(k, ..)| *k == i).map(|(_, _, v)| *v);
    let frame = egui::Frame::new().fill(theme::fade(Color32::BLACK, 0.16)).corner_radius(8).inner_margin(10.0);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let pad = p.pad.and_then(|[x, y]| Some((x, value(x)?, y, value(y)?)));
        if let Some((x, vx, y, vy)) = pad {
            let side = (ui.available_width() * 0.42).clamp(110.0, 170.0);
            // Beside the pad where there is room for a slider, else below it.
            let below = ui.available_width() < side + 90.0;
            let dir = if below { egui::Layout::top_down(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
            ui.with_layout(dir, |ui| {
                pad_2d(ui, id, side, (&p.dials[x], vx), (&p.dials[y], vy), out);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    for (_, d, v) in &there {
                        dial(ui, d, *v, out);
                    }
                });
            });
        } else {
            for (_, d, v) in &there {
                dial(ui, d, *v, out);
            }
        }
        if !p.stops.is_empty() {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                for s in &p.stops {
                    let on = s.values.iter().all(|(k, x)| there.iter().any(|(_, d, v)| d.key == *k && (v - x).abs() < 0.01));
                    if widgets::chip(ui, &s.name, on, None).clicked() {
                        let cmds: Vec<Command> = s.values.iter().map(|(k, x)| dial_to(k, *x)).collect();
                        out.push(Intent::Group { label: s.name.clone(), cmds, merge: None });
                    }
                }
            });
        }
    });
    ui.label(RichText::new(tr("These controls stay with your look: find them in Controls too.")).size(10.5).color(t.text_faint));
}

fn dial_to(key: &str, x: f64) -> Command {
    Command::BlockValue { path: Vec::new(), setting: Some(key.to_owned()), value: Some(Value::Num(x)) }
}

fn dial(ui: &mut Ui, d: &Dial, v: f64, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.spacing_mut().item_spacing.y = 1.0;
    let w = ui.available_width();
    let (top, resp) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
    widgets::text_at(ui, pos2(top.left(), top.center().y), &d.name, theme::semibold(12.0), t.text, w - 40.0);
    let num = format!("{:.0}", v * 100.0);
    ui.painter().text(top.right_center(), Align2::RIGHT_CENTER, num, FontId::monospace(11.0), t.text_dim);
    let mut x = v;
    let s = widgets::slider(ui, &mut x, 0.0..=1.0, false, w, Some(d.start), &d.name);
    if s.changed() {
        out.push(set_value(&[], Some(&d.key), Some(Value::Num(x))));
    }
    if s.double_clicked() {
        out.push(set_value(&[], Some(&d.key), Some(Value::Num(d.start))));
    }
    if s.hovered() || resp.hovered() {
        out.push(Intent::PointAt(d.key.clone()));
    }
    let (low, _) = ui.allocate_exact_size(vec2(w, 13.0), Sense::hover());
    let font = FontId::proportional(10.0);
    let half = w / 2.0 - 4.0;
    widgets::text_at(ui, low.left_center(), &d.ends[0], font.clone(), t.text_faint, half);
    let g = widgets::fit_text(ui, &d.ends[1], font, t.text_faint, half);
    ui.painter().galley(pos2(low.right() - g.size().x, low.center().y - g.size().y / 2.0), g, t.text_faint);
    ui.add_space(5.0);
}

/// Two controls at once: across and up.
fn pad_2d(ui: &mut Ui, id: u64, side: f32, (dx, vx): (&Dial, f64), (dy, vy): (&Dial, f64), out: &mut Vec<Intent>) {
    let t = tokens();
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
    let name = trf("{a} across, {b} up", &[("a", &dx.name), ("b", &dy.name)]);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, &name));
    let p = ui.painter();
    art::fill(p, r, 8.0, |x| theme::fade(art::hue(x), 0.40));
    // Darker towards the bottom, so up reads as more.
    widgets::scrim_round(p, r, 0.55, 8);
    for i in 1..4 {
        let k = side * i as f32 / 4.0;
        let faint = Stroke::new(1.0, theme::fade(Color32::WHITE, 0.07));
        p.line_segment([pos2(r.left() + k, r.top()), pos2(r.left() + k, r.bottom())], faint);
        p.line_segment([pos2(r.left(), r.top() + k), pos2(r.right(), r.top() + k)], faint);
    }
    p.rect_stroke(r, 8.0, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    let inner = r.shrink(9.0);
    let font = FontId::proportional(9.5);
    let ink = theme::fade(Color32::WHITE, 0.62);
    p.text(pos2(r.right() - 7.0, r.bottom() - 6.0), Align2::RIGHT_BOTTOM, format!("{} →", dx.name), font.clone(), ink);
    p.text(pos2(r.left() + 7.0, r.top() + 6.0), Align2::LEFT_TOP, format!("↑ {}", dy.name), font, ink);
    let knob = pos2(inner.left() + inner.width() * vx as f32, inner.bottom() - inner.height() * vy as f32);
    p.circle(knob, if resp.hovered() || resp.dragged() { 8.0 } else { 7.0 }, Color32::WHITE, Stroke::new(2.0, art::hue(0.2)));
    if (resp.dragged() || resp.clicked())
        && let Some(at) = resp.interact_pointer_pos()
    {
        let x = f64::from(((at.x - inner.left()) / inner.width()).clamp(0.0, 1.0));
        let y = f64::from(((inner.bottom() - at.y) / inner.height()).clamp(0.0, 1.0));
        if (x - vx).abs() > 1e-4 || (y - vy).abs() > 1e-4 {
            let label = trf("{a} and {b}", &[("a", &dx.name), ("b", &dy.name)]);
            out.push(Intent::Group { label, cmds: vec![dial_to(&dx.key, x), dial_to(&dy.key, y)], merge: Some(format!("agent-pad:{id}")) });
        }
    }
}

/// What a card cost, for its corner.
pub fn price(ui: &mut Ui, cost: f64) {
    if cost > 0.0 {
        ui.label(RichText::new(cost::dollars(cost)).size(10.5).color(tokens().text_faint))
            .on_hover_text(tr("About what this request cost, by the service's public prices"));
    }
}
