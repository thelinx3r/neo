//! Blend: two looks on a pad. The pad is one picture, the person's own, with every point mixed as
//! the pad mixes there: the first look at its left end, the second at its right, and up and down
//! they swap colours. Dragging the dot to the part that looks best is all there is to it.
//!
//! The blend is an ordinary look with two controls, so it can be moved on its pad for as long as
//! it is open, also after it was saved and opened again.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use eframe::egui::epaint::{PathShape, PathStroke};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
    Vec2, pos2, vec2,
};
use neodag::project::{self, LOOK, OUT};
use neodag::{Command, Graph, NodeId, Value};
use neofx::{Image, Renderer};
use neolab::blend::{self, At, COLOURS, Pick, STYLE, Sides};

use super::{Dragged, Intent, Peek, ThumbKey, View, picture_key, want_picture, want_thumb};
use crate::bench::{Bench, Tray};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight, button};
use crate::theme::{self, tokens};
use crate::widgets;

/// The blend must have rested this long before its pad is painted anew.
const CALM: f64 = 0.35;
/// The dot settles on a corner, the middle or the straight line between the looks when it is this
/// close (as a part of the pad).
const SETTLE: f32 = 0.035;
/// The four pictures at the ends of the pad: the first look, the second, and each in the other's
/// colours.
const ENDS: [At; 4] = [At::FIRST, At::SECOND, At::SECOND_RECOLOURED, At::FIRST_RECOLOURED];

/// The pad is painted from this many mixes each way.
const FINE: usize = 5;

enum Job {
    /// Mix two looks.
    Mix { library: Arc<Graph>, picks: [Pick; 2], photo: Arc<Image> },
    /// Paint the pad of an open blend, about this many pixels wide.
    Paint { look: Arc<Graph>, photo: Arc<Image>, side: usize },
}

enum Made {
    Mixed(Box<Graph>, [Pick; 2]),
    /// The pad, and whether it is the final one.
    Pad(egui::ColorImage, bool),
    End(usize, egui::ColorImage),
    Failed(String),
}

/// What the pad on show was painted of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Painted {
    /// What the blend does in the middle of its pad.
    look: u64,
    photo: u64,
}

#[derive(Default)]
pub struct BlendState {
    bench: Option<Bench<Job, Made>>,
    /// The version of the look that was last examined, and what it is.
    examined: Option<u64>,
    now: Option<(At, Sides)>,
    wanted: Painted,
    wanted_at: f64,
    /// What the worker is painting, and what is on show.
    painting: Option<Painted>,
    painted: Painted,
    pad: Option<TextureHandle>,
    ends: [Option<TextureHandle>; 4],
    /// The two looks being mixed.
    mixing: Option<[Pick; 2]>,
    /// What an open blend was made of: its [`Painted::look`] and the two looks.
    made_of: Option<(u64, [Pick; 2])>,
    /// Where it started: the best place that was found.
    best: Option<At>,
    /// The side a look is being chosen for.
    choosing: Option<usize>,
    query: String,
    /// A preset to mix with the look, asked for elsewhere.
    asked: Option<NodeId>,
    problem: Option<String>,
}

impl std::fmt::Debug for BlendState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlendState").field("now", &self.now).field("mixing", &self.mixing.is_some()).finish_non_exhaustive()
    }
}

impl BlendState {
    pub fn is_busy(&self) -> bool {
        self.mixing.is_some() || self.painted != self.wanted || self.bench.as_ref().is_some_and(Bench::is_busy)
    }

    /// Something was asked of the worker that has not come yet.
    fn waits(&self) -> bool {
        self.mixing.is_some() || self.painting.is_some_and(|p| p == self.wanted && p != self.painted)
    }

    fn fail(&mut self, why: String) {
        self.mixing = None;
        self.painted = self.wanted;
        self.problem = Some(why);
    }

    /// Leaves a worker that is stuck behind.
    fn renew(&mut self) {
        if let Some(b) = self.bench.take() {
            b.abandon();
        }
    }

    /// Mixes the look with this preset as soon as the view is shown.
    pub fn mix_with(&mut self, id: NodeId) {
        self.asked = Some(id);
    }

    fn ask(&mut self, ui: &Ui, job: Job) {
        self.bench.get_or_insert_with(|| Bench::new(ui.ctx(), "neoset-blend", work())).ask(job);
    }

    fn mix(&mut self, ui: &Ui, view: &View<'_>, picks: [Pick; 2]) {
        self.mixing = Some(picks.clone());
        // The worker does one thing at a time.
        self.painting = None;
        self.choosing = None;
        self.query.clear();
        self.problem = None;
        self.ask(ui, Job::Mix { library: Arc::clone(view.doc.library()), picks, photo: Arc::clone(view.photo) });
    }

    /// The two looks of the open blend, as something to mix again.
    fn parents(&self, look: &Graph) -> Option<[Pick; 2]> {
        match &self.made_of {
            Some((made, picks)) if *made == self.wanted.look => Some(picks.clone()),
            _ => Some([0, 1].map(|i| blend::side(look, i).map(|g| Pick::Look(Arc::new(g))))).and_then(|[a, b]| Some([a?, b?])),
        }
    }
}

fn work() -> impl FnMut(Job, &Tray<Made>) + Send + 'static {
    let mut renderer = Renderer::default();
    move |job, tray| match job {
        Job::Mix { library, picks, photo } => {
            let made = blend::mix(&library, &picks[0], &picks[1], &photo, &mut renderer);
            tray.put(match made {
                Ok(look) => Made::Mixed(Box::new(look), picks),
                Err(e) => Made::Failed(e.to_string()),
            });
        }
        Job::Paint { look, photo, side } => {
            let (w, h) = (photo.width.max(1), photo.height.max(1));
            let photo = Arc::new(photo.downscale(side * w.max(h) / w.min(h)));
            let places = blend::places(FINE);
            let all: Vec<OnceLock<Arc<Image>>> = places.iter().map(|_| OnceLock::new()).collect();
            // Every other one first: enough to see what there is.
            let (rough, rest): (Vec<usize>, Vec<usize>) =
                (0..places.len()).partition(|i| (i % FINE).is_multiple_of(2) && (i / FINE).is_multiple_of(2));
            for part in [&rough, &rest] {
                let mix = |i: &usize| {
                    let mut one = (*look).clone();
                    let _ = blend::set(&mut one, places[*i]);
                    Arc::new(one)
                };
                let looks: Vec<Arc<Graph>> = part.iter().map(mix).collect();
                let done = neolab::pictures(&looks, &photo, tray.stop(), |k, p| {
                    // A pad needs every one of them; see below.
                    let (i, Ok(p)) = (part[k], p) else { return };
                    if let Some(end) = ENDS.iter().position(|e| *e == places[i]) {
                        tray.put(Made::End(end, to_screen(&p)));
                    }
                    let _ = all[i].set(p);
                });
                if done.is_err() {
                    return;
                }
                let first = part.len() == rough.len();
                let made: Vec<Arc<Image>> =
                    (0..places.len()).filter(|i| !first || rough.contains(i)).filter_map(|i| all[i].get().cloned()).collect();
                match blend::chart(&made, side) {
                    Some(pad) => tray.put(Made::Pad(to_screen(&pad), !first)),
                    None => return tray.put(Made::Failed(tr("This blend cannot be shown on the pad").to_owned())),
                }
            }
        }
    }
}

fn to_screen(p: &Image) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.to_rgba8())
}

pub fn show(ui: &mut Ui, st: &mut BlendState, view: &View<'_>, out: &mut Vec<Intent>) {
    receive(ui, st, out);
    examine(ui, st, view);
    if let Some(id) = st.asked.take() {
        match st.now.is_none() && view.doc.is_blank() {
            true => out.push(Intent::Open(id)),
            false => st.mix(ui, view, [Pick::Look(Arc::clone(view.doc.look())), Pick::Preset(id)]),
        }
    }
    if let Some(e) = st.problem.take() {
        out.push(Intent::Explain(e));
    }
    let stuck = st.bench.as_ref().is_some_and(Bench::is_stuck);
    if let Some(picks) = st.mixing.clone() {
        let names = picks.each_ref().map(|p| p.name(view.doc.library()));
        if mixing(ui, &names, stuck) {
            st.renew();
            st.mix(ui, view, picks);
        }
    } else if let (Some((at, sides)), None) = (st.now.clone(), st.choosing) {
        pad(ui, st, view, at, &sides, out);
    } else {
        choose(ui, st, view, out);
    }
}

/// Takes what the worker has finished.
fn receive(ui: &Ui, st: &mut BlendState, out: &mut Vec<Intent>) {
    let texture = |name: &str, img| ui.ctx().load_texture(name, img, TextureOptions::LINEAR);
    for m in st.bench.iter().flat_map(Bench::take).collect::<Vec<_>>() {
        match m {
            Made::Mixed(look, picks) => {
                st.mixing = None;
                st.made_of = Some((middle(&look), picks));
                st.best = blend::place(&look);
                (st.pad, st.ends) = (None, Default::default());
                let name = look.node(LOOK).map(|n| n.name.clone()).unwrap_or_default();
                let title = trf("Blend {names}", &[("names", &name)]);
                out.push(Intent::Adopt { nodes: project::nodes(&look).cloned().collect(), title, why: String::new() });
            }
            Made::Pad(img, last) => {
                st.pad = Some(texture("pad", img));
                if last {
                    st.painted = st.painting.unwrap_or(st.wanted);
                }
            }
            Made::End(i, img) => st.ends[i] = Some(texture("pad end", img)),
            Made::Failed(e) => st.fail(e),
        }
    }
    if st.waits() && st.bench.as_ref().is_some_and(Bench::broke) {
        st.fail(tr("Something went wrong while the pictures were made.").to_owned());
    }
}

/// What a blend does in the middle of its pad: the same wherever the dot is.
fn middle(look: &Graph) -> u64 {
    let mut g = look.clone();
    // A look without the two controls has no pad to be in the middle of.
    if blend::set(&mut g, At::MIDDLE).is_err() {
        return 0;
    }
    picture_key(&g, OUT)
}

/// Finds out whether the look is a blend, and has its pad painted when it changed.
fn examine(ui: &Ui, st: &mut BlendState, view: &View<'_>) {
    let now = ui.input(|i| i.time);
    let rev = view.doc.look_rev();
    if st.examined != Some(rev) {
        st.examined = Some(rev);
        let look = view.doc.look();
        st.now = blend::place(look).zip(blend::sides(look));
        let wanted = Painted { look: if st.now.is_some() { middle(look) } else { 0 }, photo: view.photo_id() };
        if wanted.look != st.wanted.look {
            st.wanted_at = now;
        }
        st.wanted = wanted;
    }
    st.wanted.photo = view.photo_id();
    if st.now.is_none() {
        st.painted = st.wanted;
        return;
    }
    if view.awaits_subject() {
        return;
    }
    if st.painted == st.wanted || st.painting == Some(st.wanted) || st.mixing.is_some() {
        return;
    }
    // While a control of one of its blocks is dragged, the pad waits.
    let rest = CALM - (now - st.wanted_at);
    if st.pad.is_some() && rest > 0.0 {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(rest));
        return;
    }
    st.painting = Some(st.wanted);
    let side = (ui.available_width() * ui.ctx().pixels_per_point() / 128.0).ceil().clamp(3.0, 5.0) as usize * 96;
    st.ask(ui, Job::Paint { look: Arc::clone(view.doc.look()), photo: Arc::clone(view.photo), side });
}

// ------------------------------------------------------------------------------------------------
// The pad

/// Where everything on the pad is.
#[derive(Clone, Copy)]
struct Place {
    centre: Pos2,
    /// From the middle to each end.
    reach: f32,
    /// Side of the pictures at the ends.
    end: f32,
}

impl Place {
    fn new(area: Rect) -> Self {
        let size = area.width().min(area.height()).min(680.0);
        let end = (size * 0.2).clamp(52.0, 118.0);
        Self { centre: area.center(), reach: (size - end) / 2.0, end }
    }

    /// The middle of each end, in the order of [`ENDS`].
    fn ends(&self) -> [Pos2; 4] {
        let r = self.reach;
        [vec2(-r, 0.0), vec2(r, 0.0), vec2(0.0, -r), vec2(0.0, r)].map(|v| self.centre + v)
    }

    /// The place under the pointer. It settles on `best`, when that is near.
    fn at(&self, p: Pos2, best: Option<At>) -> At {
        if let Some(b) = best.filter(|b| self.point(*b).distance(p) < SETTLE * 1.3 * self.reach) {
            return b;
        }
        let v = (p - self.centre) / self.reach;
        // Beyond the edge the dot stays on it, at the point that is closest.
        let out = (v.x.abs() + v.y.abs() - 1.0).max(0.0) / 2.0;
        let v = if out > 0.0 { vec2(v.x.signum() * (v.x.abs() - out).max(0.0), v.y.signum() * (v.y.abs() - out).max(0.0)) } else { v };
        let v = settle(v);
        At::on_pad(f64::from(v.x + 1.0) / 2.0, f64::from(-v.y))
    }

    fn point(&self, at: At) -> Pos2 {
        let (across, up) = at.pad();
        self.centre + vec2(across as f32 * 2.0 - 1.0, -up as f32) * self.reach
    }
}

/// Settles on the places people look for: the ends, the middle and the straight line between the
/// two looks.
fn settle(v: Vec2) -> Vec2 {
    let places = [vec2(0.0, 0.0), vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)];
    if let Some(p) = places.into_iter().find(|p| (*p - v).length() < SETTLE * 1.6) {
        return p;
    }
    if v.y.abs() < SETTLE { vec2(v.x, 0.0) } else { v }
}

/// Moves the blend, as one step for a whole drag.
fn go(at: At) -> Intent {
    let set = |key: &str, v: f64| Command::BlockValue { path: vec![], setting: Some(key.to_owned()), value: Some(Value::Num(v)) };
    Intent::Group {
        label: tr("Moved the blend").to_owned(),
        cmds: vec![set(STYLE, at.style), set(COLOURS, at.colours)],
        merge: Some("blend".to_owned()),
    }
}

/// How much of one side a mix has, in a few words.
fn share(x: f64, [a, b]: &[String; 2]) -> String {
    match x {
        x if x < 0.02 => a.clone(),
        x if x < 0.36 => trf("mostly {name}", &[("name", a)]),
        x if x <= 0.64 => trf("half {a}, half {b}", &[("a", a), ("b", b)]),
        x if x <= 0.98 => trf("mostly {name}", &[("name", b)]),
        _ => b.clone(),
    }
}

fn pad(ui: &mut Ui, st: &mut BlendState, view: &View<'_>, at: At, sides: &Sides, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        ui.label(RichText::new(tr("Drag the dot to where it looks best")).font(theme::semibold(14.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            surprise(ui, st, view, true);
        });
    });
    let foot = 64.0;
    let area = ui.available_rect_before_wrap();
    let area = Rect::from_min_max(area.min + vec2(0.0, 4.0), area.max - vec2(0.0, foot));
    let shape = Place::new(area);
    let resp = ui.interact(area, ui.scope_id().with("pad"), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Blend pad")));
    let mut now = at;
    let best = st.best.filter(|_| st.made_of.as_ref().is_some_and(|(made, _)| *made == st.wanted.look));
    if (resp.dragged() || resp.drag_started() || resp.clicked())
        && let Some(p) = resp.interact_pointer_pos()
    {
        now = shape.at(p, best);
        resp.request_focus();
    }
    if resp.has_focus() {
        now = keys(ui, &resp, now);
    }
    if now != at {
        out.push(go(now));
    }
    paint_pad(ui, st, &shape, now, &resp);
    pad_again(ui, st, &shape);
    if let Some(b) = best {
        star(ui, &shape, b, now);
    }
    for (i, p) in shape.ends().into_iter().enumerate() {
        end(ui, st, &shape, p, i, now, sides, out);
    }
    names(ui, st, area, &shape, sides);
    dot(ui, &shape, now, &resp);
    drops(ui, st, view, area, &shape, sides);
    ui.advance_cursor_after_rect(area);
    ui.add_space(2.0);
    ui.vertical_centered(|ui| {
        let style = share(now.style, &sides.names);
        let colours = share(now.colours, &sides.names);
        let text = if style == colours { style } else { trf("{style}  ·  colors: {colors}", &[("style", &style), ("colors", &colours)]) };
        let text = text.chars().take(1).flat_map(char::to_uppercase).chain(text.chars().skip(1)).collect::<String>();
        ui.add(egui::Label::new(RichText::new(text).font(theme::semibold(13.0)).color(t.text)).truncate());
    });
    on_top(ui, view, sides, out);
}

/// Arrow keys move the dot; with Shift, further.
fn keys(ui: &Ui, resp: &Response, at: At) -> At {
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() });
    });
    let (dx, dy, far) = ui.input(|i| {
        let pressed = |k| f64::from(u8::from(i.key_pressed(k)));
        (
            pressed(egui::Key::ArrowRight) - pressed(egui::Key::ArrowLeft),
            pressed(egui::Key::ArrowUp) - pressed(egui::Key::ArrowDown),
            i.modifiers.shift,
        )
    });
    if dx == 0.0 && dy == 0.0 {
        return at;
    }
    let step = if far { 0.1 } else { 0.02 };
    let (across, up) = at.pad();
    let up = (up + dy * step * 2.0).clamp(-1.0, 1.0);
    // Along the edges, up and down lead back towards the middle.
    let room = (1.0 - up.abs()) / 2.0;
    At::on_pad((across + dx * step).clamp(0.5 - room, 0.5 + room), up)
}

fn paint_pad(ui: &Ui, st: &BlendState, shape: &Place, at: At, resp: &Response) {
    let t = tokens();
    let p = ui.painter();
    let ends = shape.ends();
    let around = [ends[0], ends[2], ends[1], ends[3]];
    match &st.pad {
        Some(tex) => {
            let mut m = egui::Mesh::with_texture(tex.id());
            for q in around {
                let uv = (q - shape.centre) / (2.0 * shape.reach) + Vec2::splat(0.5);
                m.vertices.push(egui::epaint::Vertex { pos: q, uv: uv.to_pos2(), color: Color32::WHITE });
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(m);
        }
        None => {
            p.add(Shape::convex_polygon(around.to_vec(), t.field, Stroke::NONE));
            let c = shape.centre + vec2(0.0, 34.0);
            let text = if st.painted == st.wanted { tr("The pad could not be painted") } else { tr("Painting the pad…") };
            p.text(c, Align2::CENTER_CENTER, text, FontId::proportional(12.0), t.text_dim);
        }
    }
    // The edge is drawn over the picture's own, which is not smooth.
    p.add(PathShape::closed_line(around.to_vec(), PathStroke::new(3.0, t.chrome)));
    p.add(PathShape::closed_line(around.to_vec(), PathStroke::new(1.0, theme::fade(Color32::WHITE, 0.35))));
    // How strongly each end pulls.
    let dot = shape.point(at);
    let awake = ui.ctx().animate_bool_with_time(resp.id.with("awake"), resp.dragged(), 0.15);
    for (i, e) in ends.into_iter().enumerate() {
        let w = pull(at, i);
        let ink = theme::fade(Color32::WHITE, (0.18 + 0.5 * w) * (0.45 + 0.55 * awake));
        p.line_segment([dot, e], Stroke::new(1.0 + 2.0 * w, ink));
    }
}

/// Offers to paint the pad again when that failed, or seems stuck.
fn pad_again(ui: &mut Ui, st: &mut BlendState, shape: &Place) {
    let stuck = st.waits() && st.bench.as_ref().is_some_and(Bench::is_stuck);
    if !stuck && (st.pad.is_some() || st.painted != st.wanted) {
        return;
    }
    let at = Rect::from_center_size(shape.centre + vec2(0.0, 62.0), vec2(110.0, 26.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt("pad again"));
    if inner.vertical_centered(|ui| widgets::pill_primary(ui, tr("Try Again")).clicked()).inner {
        if stuck {
            st.renew();
        }
        (st.painted, st.painting) = (Painted::default(), None);
    }
}

/// How much of the picture at an end (see [`ENDS`]) is in the mix.
fn pull(at: At, end: usize) -> f32 {
    let one = |x: f64, to: f64| if to > 0.5 { x } else { 1.0 - x };
    (one(at.style, ENDS[end].style) * one(at.colours, ENDS[end].colours)) as f32
}

/// The picture at one end of the pad: a click goes there.
fn end(ui: &Ui, st: &BlendState, shape: &Place, c: Pos2, i: usize, at: At, sides: &Sides, out: &mut Vec<Intent>) {
    let t = tokens();
    let r = Rect::from_center_size(c, Vec2::splat(shape.end));
    let resp = ui.interact(r, ui.scope_id().with(("end", i)), Sense::click());
    let [a, b] = &sides.names;
    let name = match i {
        0 => a.clone(),
        1 => b.clone(),
        2 => trf("{style} in the colors of {colors}", &[("style", b), ("colors", a)]),
        _ => trf("{style} in the colors of {colors}", &[("style", a), ("colors", b)]),
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let grow = ui.ctx().animate_bool_with_time(resp.id.with("grow"), resp.hovered(), 0.1);
    let r = r.expand(2.0 * grow);
    ui.painter().rect_filled(r.expand(4.0), t.radius_lg + 4, t.chrome);
    widgets::thumb(ui, st.ends[i].as_ref(), r, t.radius_lg, false);
    let near = pull(at, i);
    let line = if near > 0.99 { t.accent } else { theme::fade(Color32::WHITE, 0.25 + 0.6 * near.max(grow)) };
    ui.painter().rect_stroke(r, t.radius_lg, Stroke::new(if near > 0.99 { 2.5 } else { 1.5 }, line), StrokeKind::Outside);
    if resp.on_hover_text(&name).clicked() {
        out.push(go(ENDS[i]));
    }
}

/// What stands at the ends, in the free corners beside them.
fn names(ui: &mut Ui, st: &mut BlendState, area: Rect, shape: &Place, sides: &Sides) {
    let t = tokens();
    let [left, right, top, bottom] = shape.ends();
    let half = shape.end / 2.0;
    let wide = shape.end + 24.0;
    let [a, b] = &sides.names;
    let line = |ui: &Ui, at: Pos2, align: Align2, text: &str, font: FontId, ink: Color32, width: f32| {
        let g = widgets::fit_text(ui, text, font, ink, width);
        let r = align.anchor_size(at, g.size());
        ui.painter().galley(r.min, g, ink);
    };
    for (i, (c, name, dir)) in [(left, a, 1.0), (right, b, -1.0)].into_iter().enumerate() {
        let x = c.x - dir * half;
        let (above, below) = if dir > 0.0 { (Align2::LEFT_BOTTOM, Align2::LEFT_TOP) } else { (Align2::RIGHT_BOTTOM, Align2::RIGHT_TOP) };
        line(ui, pos2(x, c.y - half - 8.0), above, name, theme::semibold(13.0), t.text, wide);
        let at = below.anchor_size(pos2(x, c.y + half + 8.0), vec2(74.0, 24.0));
        let mut spot = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt(("change", i)));
        spot.with_layout(
            if dir > 0.0 { egui::Layout::left_to_right(egui::Align::Center) } else { egui::Layout::right_to_left(egui::Align::Center) },
            |ui| {
                let r = widgets::pill(ui, tr("Change…"));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Change {name}", &[("name", name)])));
                if r.on_hover_text(tr("Choose another look for this side. You can also drop a preset here.")).clicked() {
                    st.choosing = Some(i);
                }
            },
        );
    }
    for (c, style, colours, y) in [(top, b, a, top.y - half + 2.0), (bottom, a, b, bottom.y + half - 34.0)] {
        let x = c.x + half + 14.0;
        let room = area.right() - x;
        line(ui, pos2(x, y), Align2::LEFT_TOP, style, theme::semibold(12.0), t.text, room);
        let text = trf("in the colors of {name}", &[("name", colours)]);
        line(ui, pos2(x, y + 17.0), Align2::LEFT_TOP, &text, FontId::proportional(11.0), t.text_dim, room);
    }
}

/// Marks the place the blend started at, once the dot has left it.
fn star(ui: &Ui, shape: &Place, best: At, now: At) {
    let c = shape.point(best);
    let away = ((shape.point(now).distance(c) - 18.0) / 14.0).clamp(0.0, 1.0);
    if away > 0.0 {
        ui.painter().circle_filled(c, 11.0, theme::fade(Color32::BLACK, 0.5 * away));
        icons::paint(ui.painter(), Icon::StarFull, Rect::from_center_size(c, Vec2::splat(14.0)), theme::fade(Color32::WHITE, away));
        let near = Rect::from_center_size(c, Vec2::splat(22.0));
        ui.interact(near, ui.scope_id().with("best"), Sense::hover()).on_hover_text(tr("The mix NeoSet likes best on your picture"));
    }
}

fn dot(ui: &Ui, shape: &Place, at: At, resp: &Response) {
    let t = tokens();
    let c = shape.point(at);
    let hot = resp.dragged() || resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.distance(c) < 22.0);
    let r = 11.0 + 3.5 * ui.ctx().animate_bool_with_time(resp.id.with("dot"), hot, 0.12);
    let p = ui.painter();
    p.circle_filled(c + vec2(0.0, 1.5), r + 4.0, theme::fade(Color32::BLACK, 0.35));
    p.circle_filled(c, r + 1.5, Color32::WHITE);
    p.circle_filled(c, r - 2.0, t.accent);
    if resp.has_focus() {
        p.circle_stroke(c, r + 5.0, Stroke::new(1.5, t.accent));
    }
    if hot {
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
}

/// A preset dropped on either half takes that side.
fn drops(ui: &Ui, st: &mut BlendState, view: &View<'_>, area: Rect, shape: &Place, sides: &Sides) {
    for i in 0..2 {
        let half = if i == 0 { area.with_max_x(area.center().x) } else { area.with_min_x(area.center().x) };
        let resp = ui.interact(half, ui.scope_id().with(("half", i)), Sense::hover());
        if let Some(id) = dropped(
            ui,
            &resp,
            |ui, name| {
                let [left, right, top, bottom] = shape.ends();
                let tri = vec![top, if i == 0 { left } else { right }, bottom];
                ui.painter().add(Shape::convex_polygon(tri, theme::fade(tokens().accent, 0.45), Stroke::new(2.0, tokens().accent)));
                let text = trf("{new} instead of {old}", &[("new", name), ("old", &sides.names[i])]);
                widgets::caption(
                    ui.painter(),
                    shape.centre + vec2(if i == 0 { -0.36 } else { 0.36 } * shape.reach, 0.0),
                    Align2::CENTER_CENTER,
                    &text,
                );
            },
            view,
        ) && let Some(mut picks) = st.parents(view.doc.look())
        {
            picks[i] = Pick::Preset(id);
            st.mix(ui, view, picks);
        }
    }
}

/// The library item let go of over `resp`; `hint` draws what would happen while it is held there.
fn dropped(ui: &Ui, resp: &Response, hint: impl FnOnce(&Ui, &str), view: &View<'_>) -> Option<NodeId> {
    let held = resp.dnd_hover_payload::<Dragged>()?;
    let Dragged::Item(id) = &*held else { return None };
    hint(ui, view.node(id).map_or("", |n| tr(&n.name)));
    match &*resp.dnd_release_payload::<Dragged>()? {
        Dragged::Item(id) => Some(id.clone()),
        Dragged::Block(_) => None,
    }
}

/// Which of the two draws over the other. The four ends stay as they are.
fn on_top(ui: &mut Ui, view: &View<'_>, sides: &Sides, out: &mut Vec<Intent>) {
    let t = tokens();
    let [a, b] = &sides.names;
    let mut top = sides.on_top;
    let width = |ui: &Ui, s: &str| ui.painter().layout_no_wrap(s.to_owned(), FontId::proportional(12.0), t.text).size().x;
    let words = tr("Works last, on top of the other:");
    let wide = width(ui, words) + width(ui, a) + width(ui, b) + 56.0;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.add_space(((ui.available_width() - wide) / 2.0).max(0.0));
        ui.label(RichText::new(words).color(t.text_dim));
        let tip = tr("Changes how the two mix in between. The pictures at the ends stay the same.");
        if widgets::segmented(ui, &[(0, a, tip), (1, b, tip)], &mut top) {
            let other = sides.blocks[usize::from(top == 0)];
            let index = view.doc.look().node(LOOK).and_then(|n| n.inputs().iter().position(|e| e.id == other));
            let cmd = Command::BlockMove { parent: LOOK.into(), edge: sides.blocks[top], to: LOOK.into(), index };
            let label = trf("{name} works last", &[("name", &sides.names[top])]);
            out.push(Intent::Group { label, cmds: vec![cmd], merge: None });
        }
    });
}

// ------------------------------------------------------------------------------------------------
// Choosing the two looks

/// Two presets nobody asked for: the quickest way to something new.
fn surprise(ui: &mut Ui, st: &mut BlendState, view: &View<'_>, both: bool) {
    let r = widgets::pill(ui, tr("Surprise me"));
    let tip = if both { tr("Mix two presets picked by chance") } else { tr("Mix it with a preset picked by chance") };
    if !r.on_hover_text(tip).clicked() {
        return;
    }
    let ids: Vec<NodeId> = neolab::presets(view.doc.library()).map(|n| n.id.clone()).collect();
    if ids.len() < 2 {
        return;
    }
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos() as usize / 97);
    let first = seed % ids.len();
    let second = (first + 1 + seed / ids.len() % (ids.len() - 1)) % ids.len();
    let one = if both { Pick::Preset(ids[first].clone()) } else { Pick::Look(Arc::clone(view.doc.look())) };
    st.mix(ui, view, [one, Pick::Preset(ids[second].clone())]);
}

/// While two looks are being mixed.
/// Says that two looks are being mixed. If that is `stuck`, it can be tried again: whether to.
fn mixing(ui: &mut Ui, [a, b]: &[String; 2], stuck: bool) -> bool {
    let t = tokens();
    ui.add_space(ui.available_height() * 0.32);
    ui.vertical_centered(|ui| {
        ui.spinner();
        ui.add_space(8.0);
        ui.label(RichText::new(format!("{a} × {b}")).font(theme::semibold(15.0)).color(t.text));
        ui.label(
            RichText::new(if stuck { tr("This takes unusually long") } else { tr("Mixing the two on your picture…") }).color(t.text_dim),
        );
        ui.add_space(4.0);
        stuck && widgets::pill_primary(ui, tr("Try Again")).clicked()
    })
    .inner
}

/// Two places for looks and, below, the presets to fill the empty one with.
fn choose(ui: &mut Ui, st: &mut BlendState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let blank = view.doc.is_blank();
    let blended = st.now.clone().map(|(_, s)| s);
    let side = st.choosing.filter(|_| !blank).unwrap_or(usize::from(!blank));
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        let title = match (&blended, blank, side) {
            (Some(s), _, i) => trf("Choose a look to replace {name}", &[("name", &s.names[i])]),
            (None, true, _) => tr("Choose the first look").to_owned(),
            (None, false, 0) => tr("Choose another first look").to_owned(),
            (None, false, _) => tr("Now choose the look to mix it with").to_owned(),
        };
        ui.label(RichText::new(title).font(theme::semibold(14.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if blended.is_some() {
                if button(ui, Icon::Close, 24.0, tr("Back to the pad"), Weight::Normal).clicked() {
                    st.choosing = None;
                }
            } else {
                surprise(ui, st, view, blank);
            }
        });
    });
    let h = (ui.available_width() * 0.2).clamp(72.0, 120.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let gap = 34.0;
    let w = (row.width() - gap) / 2.0;
    for i in 0..2 {
        let r = Rect::from_min_size(row.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, h));
        slot(ui, st, view, r, i, i == side, blended.as_ref(), out);
    }
    ui.painter().text(row.center(), Align2::CENTER_CENTER, "×", FontId::proportional(22.0), t.text_dim);
    ui.add_space(6.0);
    widgets::search(ui, &mut st.query, tr("Search the presets"), ui.available_width());
    ui.add_space(4.0);
    let q = st.query.trim().to_lowercase();
    let mut found: Vec<&neodag::Node> = neolab::presets(view.doc.library()).filter(|n| crate::shelves::matches(n, &q)).collect();
    found.sort_by_cached_key(|n| (!view.favourites.contains(&n.id), n.name.to_lowercase()));
    if found.is_empty() {
        widgets::empty(ui, tr("Nothing by that name"), tr("Try another word: a mood, a color, a material."));
        return;
    }
    let ids: Vec<NodeId> = found.into_iter().map(|n| n.id.clone()).collect();
    egui::ScrollArea::vertical().id_salt("blend with").auto_shrink([false; 2]).show(ui, |ui| {
        if let Some(id) = cards(ui, view, &ids, out) {
            take(ui, st, view, side, id, out);
        }
    });
}

/// A preset was chosen for a side.
fn take(ui: &Ui, st: &mut BlendState, view: &View<'_>, side: usize, id: NodeId, out: &mut Vec<Intent>) {
    let look = view.doc.look();
    if st.now.is_some() {
        if let Some(mut picks) = st.parents(look) {
            picks[side] = Pick::Preset(id);
            st.mix(ui, view, picks);
        }
    } else if side == 0 || view.doc.is_blank() {
        // The first look is simply the look.
        st.choosing = None;
        out.push(Intent::Open(id));
    } else {
        st.mix(ui, view, [Pick::Look(Arc::clone(look)), Pick::Preset(id)]);
    }
}

/// One of the two places for a look.
fn slot(ui: &Ui, st: &mut BlendState, view: &View<'_>, r: Rect, i: usize, active: bool, blended: Option<&Sides>, out: &mut Vec<Intent>) {
    let t = tokens();
    let resp = ui.interact(r, ui.scope_id().with(("slot", i)), Sense::click());
    let look = view.doc.look();
    let (name, tex) = match blended {
        Some(s) => (Some(s.names[i].clone()), st.ends[i].as_ref()),
        None if i == 0 && !view.doc.is_blank() => {
            (Some(view.doc.look_name().to_owned()), want_picture(view, picture_key(look, OUT), look, OUT, out))
        }
        None => (None, None),
    };
    let label = name.clone().unwrap_or_else(|| if i == 0 { tr("First look").to_owned() } else { tr("Second look").to_owned() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, &label));
    let p = ui.painter();
    let line = if active { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.field_border) };
    match &name {
        Some(name) => {
            widgets::thumb(ui, tex, r, t.radius_lg, active && blended.is_some());
            let low = r.with_min_y(r.bottom() - 40.0);
            widgets::scrim_round(p, low, 0.8, t.radius_lg);
            widgets::text_at(ui, pos2(r.left() + 10.0, r.bottom() - 13.0), name, theme::semibold(12.5), Color32::WHITE, r.width() - 20.0);
        }
        None => {
            p.rect_filled(r, t.radius_lg, t.field);
            let text = if active { tr("Click a preset below, or drop one here") } else { tr("Then the second look") };
            let g = p.layout(text.to_owned(), FontId::proportional(12.0), t.text_dim, r.width() - 24.0);
            p.galley(r.center() - g.size() / 2.0, g, t.text_dim);
        }
    }
    p.rect_stroke(r, t.radius_lg, line, StrokeKind::Outside);
    let drop = dropped(
        ui,
        &resp,
        |ui, _| {
            ui.painter().rect_filled(r, t.radius_lg, theme::fade(t.accent, 0.4));
        },
        view,
    );
    if let Some(id) = drop {
        take(ui, st, view, i, id, out);
    } else if resp.clicked() && !view.doc.is_blank() {
        st.choosing = Some(i);
    }
}

/// The presets, on the person's picture. Returns the one that was clicked.
fn cards(ui: &mut Ui, view: &View<'_>, ids: &[NodeId], out: &mut Vec<Intent>) -> Option<NodeId> {
    let t = tokens();
    let gap = 8.0;
    let width = ui.available_width() - 4.0;
    let columns = (((width + gap) / (112.0 + gap)).floor() as usize).max(2);
    let w = (width - gap * (columns - 1) as f32) / columns as f32;
    let size = vec2(w, w * 0.72);
    let rows = ids.len().div_ceil(columns);
    let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (size.y + gap)), Sense::hover());
    let clip = ui.clip_rect();
    let mut chosen = None;
    for (i, id) in ids.iter().enumerate() {
        let r = Rect::from_min_size(area.min + vec2((i % columns) as f32, (i / columns) as f32) * (size + Vec2::splat(gap)), size);
        let Some(n) = view.node(id) else { continue };
        let resp = ui.interact(r, ui.scope_id().with(("mix with", id)), Sense::click());
        let name = tr(&n.name);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Mix with {name}", &[("name", name)])));
        if clip.intersects(r) {
            widgets::thumb(ui, want_thumb(view, ThumbKey::Item(id.clone()), out), r, t.radius_lg, false);
            widgets::scrim_round(ui.painter(), r.with_min_y(r.bottom() - 34.0), 0.8, t.radius_lg);
            widgets::text_at(ui, pos2(r.left() + 8.0, r.bottom() - 11.0), name, theme::semibold(11.5), Color32::WHITE, r.width() - 16.0);
            if resp.hovered() || resp.has_focus() {
                ui.painter().rect_stroke(r, t.radius_lg, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
            }
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            out.push(Intent::Peek(Peek::Item(id.clone())));
        }
        if resp.clicked() {
            chosen = Some(id.clone());
        }
    }
    chosen
}
