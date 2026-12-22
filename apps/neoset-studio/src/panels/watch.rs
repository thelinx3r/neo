//! Watch it being built: the look plays like a film, from the untouched picture to the finished
//! one. Every step sweeps one more block over the picture and says in a plain sentence what it
//! does. The film can be stopped anywhere, and then the block on show is the selected one, ready
//! to be changed.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use neodag::Graph;
use neodag::project::OUT;
use neofx::{Image, Renderer};
use neolab::playback::{self, Detail, Impact, Path, Step};

use super::{Intent, View};
use crate::actions::Action;
use crate::bench::{Bench, Tray};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};
use crate::widgets;
use crate::workspace::Workspace;

/// How fast the film plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl Pace {
    /// How many times as long a step takes as at the normal pace.
    fn stretch(self) -> f64 {
        match self {
            Pace::Slow => 1.8,
            Pace::Normal => 1.0,
            Pace::Fast => 0.45,
        }
    }
}

/// Seconds a step takes to sweep over the picture.
const SWEEP: f64 = 0.95;
/// The same when a person goes to a step themselves.
const HOP: f64 = 0.35;
/// Seconds a step stays, and more for every letter there is to read.
const STAY: f64 = 1.1;
const READ: f64 = 0.016;
/// Seconds the end of the film takes: the whole way once more, from the first picture to the last.
const FINALE: f64 = 1.7;
/// The look must have rested this long before the film is made anew.
const CALM: f64 = 0.35;
/// Long side of the small pictures, in pixels.
const SMALL: usize = 220;
/// Longest side of the large ones, and with very many steps.
const LARGE: usize = 1280;
const MANY: usize = 20;
/// Height of the strip of steps: the groups, the pictures and the names.
const GROUPS: f32 = 18.0;
const CELL: f32 = 62.0;
const NAMES: f32 = 20.0;

struct Job {
    looks: Vec<Arc<Graph>>,
    photo: Arc<Image>,
    side: usize,
}

struct Frame {
    large: TextureHandle,
    small: TextureHandle,
    /// What the step changed.
    impact: Impact,
}

struct Shot {
    number: usize,
    large: egui::ColorImage,
    small: egui::ColorImage,
    impact: Impact,
}

/// What a film was made of.
#[derive(Clone, Debug, Default, PartialEq)]
struct Script {
    look: u64,
    photo: u64,
    side: usize,
    detail: Detail,
    opened: BTreeSet<Path>,
}

#[derive(Default)]
pub struct WatchState {
    bench: Option<Bench<Job, Shot>>,
    script: Option<Script>,
    changed_at: f64,
    seen: u64,
    steps: Vec<Step>,
    /// The picture before the first step, and after each of them.
    frames: Vec<Option<Frame>>,
    detail: Detail,
    /// The groups shown from the inside; chosen for the person until they open or close one.
    opened: BTreeSet<Path>,
    pace: Pace,
    playing: bool,
    /// The frame on show, the one it came from, and since when.
    at: usize,
    from: usize,
    since: f64,
    /// The film ran to its end: everything the look does sweeps over the picture once more.
    finale: bool,
    /// The selection as this view made or saw it last.
    selected: Path,
    /// Bring the step on show into view.
    reveal: bool,
}

impl std::fmt::Debug for WatchState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatchState").field("at", &self.at).field("steps", &self.steps.len()).finish_non_exhaustive()
    }
}

impl WatchState {
    pub fn is_busy(&self) -> bool {
        self.playing || self.bench.as_ref().is_some_and(Bench::is_busy)
    }

    /// The step on show (0: the untouched picture) and how many there are.
    pub fn position(&self) -> (usize, usize) {
        (self.at, self.steps.len())
    }

    /// The steps of the film, in order.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    fn go(&mut self, to: usize, now: f64) {
        let to = to.min(self.steps.len());
        if to != self.at {
            self.from = self.at;
            self.at = to;
            self.since = now;
            self.reveal = true;
            self.finale = false;
        }
    }

    fn play(&mut self, now: f64) {
        self.playing = true;
        self.finale = false;
        if self.at >= self.steps.len() {
            self.go(0, now);
        } else {
            // On from here, after another look at this step.
            self.since = now - SWEEP * self.pace.stretch();
        }
    }

    fn frame(&self, i: usize) -> Option<&Frame> {
        self.frames.get(i)?.as_ref()
    }
}

fn worker(ctx: &egui::Context) -> Bench<Job, Shot> {
    // Each step only works on what is new in it: the rest is still in the renderer's cache.
    let mut renderer = Renderer::new(384 << 20);
    Bench::new(ctx, "neoset-watch", move |job: Job, tray: &Tray<Shot>| {
        let photo = Arc::new(job.photo.downscale(job.side));
        let show = |number, p: &Image, impact| {
            let small = p.downscale(SMALL);
            let img = |p: &Image| egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.to_rgba8());
            tray.put(Shot { number, large: img(p), small: img(&small), impact });
        };
        show(0, &photo, Impact::default());
        let mut before = Arc::clone(&photo);
        for (i, look) in job.looks.iter().enumerate() {
            if tray.stop().load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            // A block that cannot be rendered leaves the picture as it was.
            let after = neolab::picture(look, &photo, &mut renderer).unwrap_or_else(|_| Arc::clone(&before));
            show(i + 1, &after, Impact::between(&before, &after));
            before = after;
        }
    })
}

pub fn show(ui: &mut Ui, st: &mut WatchState, view: &View<'_>, out: &mut Vec<Intent>) {
    let now = ui.input(|i| i.time);
    let area = ui.available_rect_before_wrap();
    if view.doc.is_blank() {
        *st = WatchState { pace: st.pace, detail: st.detail, ..WatchState::default() };
        widgets::empty(ui, tr("Nothing to watch yet"), tr("Open a preset, and see how it is built on your picture."));
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            if widgets::pill_primary(ui, tr("Find a look")).clicked() {
                out.push(Intent::Act(Action::Switch(Workspace::Explore)));
            }
        });
        return;
    }
    write(ui, st, view, now);
    receive(ui, st);
    follow_selection(st, view, now);
    advance(ui, st, now, out);
    let low = 44.0 + GROUPS + CELL + NAMES + 14.0;
    let stage = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - low));
    self::stage(ui, st, view, stage, now, out);
    let bar = Rect::from_min_size(pos2(area.left(), stage.bottom()), vec2(area.width(), 44.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 5.0))).id_salt("transport"));
    transport(&mut inner, st, now, out);
    let strip = Rect::from_min_max(pos2(area.left(), bar.bottom()), area.max);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(strip.shrink2(vec2(12.0, 0.0))).id_salt("film"));
    film(&mut inner, st, view, now, out);
    ui.advance_cursor_after_rect(area);
}

/// Takes the look apart into steps and has them rendered, when anything about them changed.
fn write(ui: &Ui, st: &mut WatchState, view: &View<'_>, now: f64) {
    let look = view.look.hashes.get(OUT).copied().unwrap_or(0);
    if look != st.seen {
        st.seen = look;
        st.changed_at = now;
    }
    let long = ui.available_width().max(ui.available_height() - 160.0) * ui.ctx().pixels_per_point();
    let most = if st.steps.len() > MANY { LARGE * 2 / 3 } else { LARGE };
    let side = ((long / 256.0).ceil() as usize * 256).clamp(512, most);
    let first = st.script.is_none();
    let wanted = Script { look, photo: view.photo_id(), side, detail: st.detail, opened: st.opened.clone() };
    if st.script.as_ref() == Some(&wanted) || view.awaits_subject() {
        return;
    }
    // While a control is dragged, the film waits.
    let rest = CALM - (now - st.changed_at);
    if !first && rest > 0.0 && st.script.as_ref().is_some_and(|s| s.look != look) {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(rest));
        return;
    }
    let project = view.doc.look();
    let here = st.at.checked_sub(1).and_then(|i| st.steps.get(i)).map(|s| s.path.clone());
    let ended = st.at >= st.steps.len();
    let mut steps = playback::steps(project, st.detail, &st.opened);
    // Another look altogether: its film starts from the beginning.
    let known = |p: &Path| view.doc.look().node(neodag::project::LOOK).is_some_and(|n| n.inputs().iter().any(|e| Some(&e.id) == p.first()));
    let fresh = first || !st.steps.iter().any(|s| known(&s.path));
    if fresh {
        st.opened = playback::opening(project);
        steps = playback::steps(project, st.detail, &st.opened);
        st.frames.clear();
    } else if st.script.as_ref().is_some_and(|s| s.photo != view.photo_id()) {
        st.frames.clear();
    }
    let new_order = steps.len() != st.steps.len() || steps.iter().zip(&st.steps).any(|(a, b)| a.path != b.path);
    if new_order {
        // The pictures of steps that are still there stay until the new ones come.
        let mut old: Vec<Option<Frame>> = std::mem::take(&mut st.frames);
        st.frames = std::iter::once(old.first_mut().and_then(Option::take))
            .chain(steps.iter().map(|s| {
                let i = st.steps.iter().position(|o| o.path == s.path)?;
                old.get_mut(i + 1).and_then(Option::take)
            }))
            .collect();
    }
    st.frames.resize_with(steps.len() + 1, || None);
    st.steps = steps;
    if fresh {
        (st.at, st.from, st.since) = (0, 0, now);
        // Someone who came for one block sees that one.
        st.playing = view.sel.path.is_empty();
        st.selected = Path::new();
    } else if new_order {
        // The same place: the step itself, or the first one inside the group it was.
        let place = here.and_then(|h| {
            let same = st.steps.iter().rposition(|s| s.path == h || h.starts_with(&s.path));
            same.or_else(|| st.steps.iter().position(|s| s.path.starts_with(&h)))
        });
        st.at = if ended { st.steps.len() } else { place.map_or(0, |i| i + 1) }.min(st.steps.len());
        (st.from, st.reveal) = (st.at, true);
    }
    let looks = st.steps.iter().map(|s| Arc::clone(&s.look)).collect();
    let job = Job { looks, photo: Arc::clone(view.photo), side };
    st.bench.get_or_insert_with(|| worker(ui.ctx())).ask(job);
    st.script = Some(Script { opened: st.opened.clone(), ..wanted });
}

fn receive(ui: &Ui, st: &mut WatchState) {
    for s in st.bench.iter().flat_map(Bench::take).collect::<Vec<_>>() {
        let tex = |img| ui.ctx().load_texture("step", img, TextureOptions::LINEAR);
        if let Some(f) = st.frames.get_mut(s.number) {
            *f = Some(Frame { large: tex(s.large), small: tex(s.small), impact: s.impact });
        }
    }
}

/// A block selected elsewhere is the one to look at.
fn follow_selection(st: &mut WatchState, view: &View<'_>, now: f64) {
    let sel = &view.sel.path;
    if *sel == st.selected {
        return;
    }
    st.selected.clone_from(sel);
    if sel.is_empty() {
        return;
    }
    let step = st.steps.iter().position(|s| s.path == *sel).or_else(|| st.steps.iter().rposition(|s| s.path.starts_with(sel)));
    if let Some(i) = step.or_else(|| st.steps.iter().position(|s| sel.starts_with(&s.path))) {
        st.playing = false;
        st.go(i + 1, now);
    }
}

/// Runs the film.
fn advance(ui: &Ui, st: &mut WatchState, now: f64, out: &mut Vec<Intent>) {
    let typing = ui.memory(|m| m.focused().is_some());
    if !typing && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
        toggle(st, now, out);
    }
    if !st.playing {
        return;
    }
    let read = st.at.checked_sub(1).and_then(|i| st.steps.get(i)).map_or(0.0, |s| s.says.chars().count() as f64 * READ);
    let next = st.since + if st.finale { FINALE } else { (SWEEP + STAY + read) * st.pace.stretch() };
    if now < next {
        // The sweep itself is drawn at full speed; see `stage`.
        ui.ctx().request_repaint_after(Duration::from_secs_f64((next - now).min(0.05)));
    } else if st.finale {
        st.playing = false;
    } else if st.at >= st.steps.len() {
        (st.finale, st.since) = (true, now);
        // The whole look is what is on show now.
        st.selected.clear();
        out.push(Intent::Select(Path::new()));
    } else if st.frame(st.at + 1).is_some() {
        st.go(st.at + 1, now);
        // The other views follow the film.
        select(st, out);
    } else {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

/// Plays or pauses. A film that stands still shows a block to work on, so that one is selected.
fn toggle(st: &mut WatchState, now: f64, out: &mut Vec<Intent>) {
    if st.playing {
        st.playing = false;
        select(st, out);
    } else {
        st.play(now);
    }
}

/// Selects the block on show.
fn select(st: &mut WatchState, out: &mut Vec<Intent>) {
    let path = st.at.checked_sub(1).and_then(|i| st.steps.get(i)).map(|s| s.path.clone()).unwrap_or_default();
    st.selected.clone_from(&path);
    out.push(Intent::Select(path));
}

/// A person went to a step.
fn hop(st: &mut WatchState, to: usize, now: f64, out: &mut Vec<Intent>) {
    st.playing = false;
    st.go(to, now);
    select(st, out);
}

// ------------------------------------------------------------------------------------------------
// The picture

fn stage(ui: &mut Ui, st: &mut WatchState, view: &View<'_>, area: Rect, now: f64, out: &mut Vec<Intent>) {
    let t = tokens();
    let p = ui.painter().with_clip_rect(area);
    p.rect_filled(area, 0.0, t.canvas);
    // Nothing more is coming, or it seems so.
    let stuck = st.bench.as_ref().is_some_and(Bench::is_stuck);
    let lost = stuck || st.bench.as_ref().is_some_and(|b| b.broke() && !b.is_busy());
    let room = area.shrink(14.0);
    let (w, h) = (view.photo.width.max(1) as f32, view.photo.height.max(1) as f32);
    let k = (room.width() / w).min(room.height() / h);
    let pic = Rect::from_center_size(room.center(), vec2(w, h) * k);
    let resp = ui.interact(pic, ui.scope_id().with("stage"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("The look being built")));
    if resp.clicked() {
        toggle(st, now, out);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let Some(frame) = st.frame(st.at) else {
        p.rect_filled(pic, 0.0, t.field);
        let text = match st.at {
            _ if stuck => tr("This takes unusually long"),
            _ if lost => tr("Something went wrong while the pictures were made."),
            0 => tr("Getting ready…"),
            _ => tr("Making this step…"),
        };
        p.text(pic.center(), Align2::CENTER_CENTER, text, FontId::proportional(13.0), t.text_dim);
        if lost {
            let at = Rect::from_center_size(pic.center() + vec2(0.0, 30.0), vec2(110.0, 26.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt("again"));
            if inner.vertical_centered(|ui| widgets::pill_primary(ui, tr("Try Again")).clicked()).inner {
                if let Some(b) = st.bench.take().filter(|_| stuck) {
                    b.abandon();
                }
                // The film is made anew as soon as it has no script.
                st.script = None;
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(50));
        return;
    };
    let sweep = match st.playing {
        true if st.finale => FINALE,
        true => SWEEP * st.pace.stretch().min(1.2),
        false => HOP,
    };
    let k = widgets::ease(((now - st.since) / sweep) as f32);
    let from = if st.finale { 0 } else { st.from };
    match st.frame(from).filter(|_| from != st.at && k < 1.0) {
        Some(before) => {
            ui.ctx().request_repaint();
            // Going back sweeps back.
            if st.at > from {
                widgets::reveal(&p, &before.large, &frame.large, pic, 0, k);
                glow(&p, pic, k);
            } else {
                widgets::reveal(&p, &frame.large, &before.large, pic, 0, 1.0 - k);
                glow(&p, pic, 1.0 - k);
            }
        }
        None => widgets::cover(&p, &frame.large, pic, 0, Color32::WHITE),
    }
    let since = (now - st.since) / if st.playing { st.pace.stretch() } else { 0.5 };
    words(ui, &p, st, view, frame, pic, since);
    if resp.hovered() && !st.playing && st.at >= st.steps.len() {
        big_button(&p, pic, Icon::Play);
    }
}

/// Light at the edge of a sweep.
fn glow(p: &egui::Painter, pic: Rect, k: f32) {
    let x = pic.left() + pic.width() * k;
    let wide = (pic.width() * 0.09).min(90.0);
    // Strongest in the middle of the way.
    let strength = (k * (1.0 - k) * 4.0).min(1.0) * 0.38;
    let mut m = egui::Mesh::default();
    for (x, a) in [(x - wide, 0.0), (x, strength), (x + wide * 0.25, 0.0)] {
        let ink = Color32::from_white_alpha((a * 255.0) as u8);
        m.colored_vertex(pos2(x, pic.top()), ink);
        m.colored_vertex(pos2(x, pic.bottom()), ink);
    }
    for i in [0, 2] {
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i + 1, i + 2, i + 3);
    }
    p.with_clip_rect(pic.intersect(p.clip_rect())).add(m);
}

fn big_button(p: &egui::Painter, pic: Rect, icon: Icon) {
    p.circle_filled(pic.center(), 34.0, theme::fade(Color32::BLACK, 0.55));
    icons::paint(p, icon, Rect::from_center_size(pic.center() + vec2(2.0, 0.0), Vec2::splat(30.0)), Color32::WHITE);
}

/// What is happening, over the foot of the picture.
fn words(ui: &Ui, p: &egui::Painter, st: &WatchState, view: &View<'_>, frame: &Frame, pic: Rect, since: f64) {
    let t = tokens();
    let k = widgets::ease(((since - 0.12) / 0.4) as f32);
    if k < 1.0 {
        ui.ctx().request_repaint();
    }
    let total = st.steps.len();
    let step = st.at.checked_sub(1).and_then(|i| st.steps.get(i));
    let look = view.doc.look_name();
    let count = |one: &str, many: &str| trf(if total == 1 { one } else { many }, &[("n", &total.to_string()), ("look", look)]);
    let (above, title, says) = match step.filter(|_| !st.finale) {
        Some(s) => {
            let mut above = trf("Step {n} of {total}", &[("n", &st.at.to_string()), ("total", &total.to_string())]);
            for group in &s.within {
                above.push_str("  ›  ");
                above.push_str(tr(group));
            }
            (above, tr(&s.name).to_owned(), tr(&s.says).to_owned())
        }
        None if st.finale => {
            let says = count("One step, and every part of it is yours to change.", "{n} steps, and every one of them is yours to change.");
            (tr("Finished").to_owned(), look.to_owned(), says)
        }
        None => {
            let says = count("One step turns it into {look}.", "{n} steps turn it into {look}.");
            (tr("The beginning").to_owned(), tr("Your picture").to_owned(), says)
        }
    };
    let white = |a: f32| Color32::from_white_alpha((a * k * 255.0) as u8);
    let left = pic.left() + 20.0;
    let wide = (pic.width() - 40.0).min(620.0);
    let says = p.layout(says, FontId::proportional(14.0), white(0.92), wide);
    let title = widgets::fit_text(ui, &title, theme::semibold(24.0), white(1.0), wide);
    let above = widgets::fit_text(ui, &above, theme::semibold(12.0), white(0.75), wide);
    let last = 22.0;
    let height = above.size().y + title.size().y + says.size().y + 12.0 + if step.is_some() && !st.finale { last } else { 0.0 };
    let top = pic.bottom() - height - 18.0;
    widgets::scrim(p, pic.with_min_y((top - 70.0).max(pic.top())), 0.86);
    let mut y = top + 10.0 * (1.0 - k);
    for g in [above, title, says] {
        let h = g.size().y;
        p.galley(pos2(left, y), g, Color32::WHITE);
        y += h + 4.0;
    }
    if let Some(s) = step.filter(|_| !st.finale) {
        let bar = Rect::from_min_size(pos2(left, y + 7.0), vec2(96.0, 5.0));
        widgets::impact_bar(ui, bar, Some(frame.impact.amount * k), true);
        let mut text = tr(&frame.impact.says()).to_owned();
        if s.strength < 0.995 {
            let n = format!("{:.0}%", s.strength * 100.0);
            text = format!("{text}  ·  {}", trf("at {n} strength", &[("n", &n)]));
        }
        p.text(pos2(bar.right() + 10.0, bar.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.0), theme::fade(t.ok, k));
    }
}

// ------------------------------------------------------------------------------------------------
// The buttons and the strip

fn transport(ui: &mut Ui, st: &mut WatchState, now: f64, out: &mut Vec<Intent>) {
    let t = tokens();
    let last = st.steps.len();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if icons::button(ui, Icon::First, 28.0, tr("Back to your picture"), Weight::Normal).clicked() {
            hop(st, 0, now, out);
        }
        if icons::button(ui, Icon::Previous, 28.0, tr("Previous step"), Weight::Normal).clicked() {
            hop(st, st.at.saturating_sub(1), now, out);
        }
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
        let name = if st.playing { tr("Pause") } else { tr("Play") };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let fill = if resp.hovered() { theme::shade(t.accent, 1.15) } else { t.accent };
        ui.painter().circle_filled(r.center(), 16.0, fill);
        let icon = if st.playing { Icon::Pause } else { Icon::Play };
        icons::paint(ui.painter(), icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), Color32::WHITE);
        if resp.has_focus() {
            ui.painter().circle_stroke(r.center(), 18.5, Stroke::new(1.5, t.accent));
        }
        if resp.on_hover_text(trf("{what} (Space)", &[("what", name)])).clicked() {
            toggle(st, now, out);
        }
        if icons::button(ui, Icon::Next, 28.0, tr("Next step"), Weight::Normal).clicked() {
            hop(st, (st.at + 1).min(last), now, out);
        }
        ui.add_space(8.0);
        ui.label(RichText::new(format!("{} / {last}", st.at)).color(t.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let paces = [
                (Pace::Slow, tr("Slow"), tr("More time to read and look")),
                (Pace::Normal, tr("Normal"), ""),
                (Pace::Fast, tr("Fast"), tr("The whole look in a few seconds")),
            ];
            widgets::segmented(ui, &paces, &mut st.pace);
            ui.add_space(10.0);
            let details = [
                (Detail::Blocks, tr("Blocks"), tr("The parts the look is put together from")),
                (Detail::Effects, tr("Every effect"), tr("Down to the last single effect")),
            ];
            widgets::segmented(ui, &details, &mut st.detail);
        });
    });
}

/// The group a step is in, when it is shown from the inside.
fn group_of(s: &Step) -> Option<(&[u64], &str)> {
    s.within.last().map(|name| (&s.path[..s.path.len() - 1], name.as_str()))
}

/// Every step as a small picture. A click goes there; groups open to show the steps inside.
fn film(ui: &mut Ui, st: &mut WatchState, view: &View<'_>, now: f64, out: &mut Vec<Intent>) {
    let t = tokens();
    let aspect = view.photo.width.max(1) as f32 / view.photo.height.max(1) as f32;
    let size = vec2((CELL * aspect).clamp(64.0, 112.0), CELL);
    let step = size.x + 8.0;
    let mut hopped = None;
    let mut turned: Option<Path> = None;
    egui::ScrollArea::horizontal().id_salt("steps").auto_shrink([false; 2]).show(ui, |ui| {
        let count = st.steps.len() + 1;
        let (area, _) = ui.allocate_exact_size(vec2(count as f32 * step + 4.0, GROUPS + CELL + NAMES), Sense::hover());
        let cell = |i: usize| Rect::from_min_size(area.min + vec2(2.0 + i as f32 * step, GROUPS), size);
        // The groups that are open, over their steps.
        let mut i = 0;
        while i < st.steps.len() {
            let Some((group, name)) = group_of(&st.steps[i]) else {
                i += 1;
                continue;
            };
            let run = st.steps[i..].iter().take_while(|s| group_of(s).is_some_and(|(g, _)| g == group)).count();
            let r = Rect::from_min_max(pos2(cell(i + 1).left(), area.top()), pos2(cell(i + run).right(), area.top() + GROUPS - 4.0));
            let can_close = st.detail == Detail::Blocks;
            let resp = ui.interact(r, ui.scope_id().with(("group", group)), if can_close { Sense::click() } else { Sense::hover() });
            let ink = if resp.hovered() && can_close { t.text } else { t.text_dim };
            let fill = theme::fade(t.accent, if resp.hovered() && can_close { 0.35 } else { 0.2 });
            ui.painter().rect_filled(r, t.radius, fill);
            let mut x = r.left() + 6.0;
            if can_close {
                icons::paint(ui.painter(), Icon::Down, Rect::from_center_size(pos2(x + 4.0, r.center().y), Vec2::splat(9.0)), ink);
                x += 13.0;
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Close {name}", &[("name", name)])));
            }
            widgets::text_at(ui, pos2(x, r.center().y), tr(name), FontId::proportional(10.5), ink, r.right() - x - 4.0);
            if resp.on_hover_text(if can_close { tr("Show this block as one step") } else { tr(name) }).clicked() {
                turned = Some(group.to_vec());
            }
            i += run;
        }
        for i in 0..count {
            let r = cell(i);
            let s = i.checked_sub(1).and_then(|k| st.steps.get(k));
            let name = s.map_or_else(|| tr("Your picture"), |s| tr(&s.name));
            let resp = ui.interact(r.with_max_y(r.bottom() + NAMES), ui.scope_id().with(("step", i)), Sense::click());
            let on = i == st.at;
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, on, trf("Step {n}: {name}", &[("n", &i.to_string()), ("name", name)]))
            });
            if on && std::mem::take(&mut st.reveal) {
                ui.scroll_to_rect(r.expand2(vec2(step * 1.5, 0.0)), None);
            }
            if !ui.is_rect_visible(r) {
                continue;
            }
            widgets::thumb(ui, st.frame(i).map(|f| &f.small), r, t.radius, i > st.at && !resp.hovered());
            let line = if on {
                Stroke::new(2.0, t.accent)
            } else if resp.hovered() || resp.has_focus() {
                Stroke::new(1.5, theme::fade(Color32::WHITE, 0.8))
            } else {
                Stroke::new(1.0, theme::fade(Color32::WHITE, 0.1))
            };
            ui.painter().rect_stroke(r, t.radius, line, StrokeKind::Outside);
            let ink = if on { t.text } else { t.text_dim };
            widgets::text_at(ui, pos2(r.left() + 1.0, r.bottom() + 11.0), name, FontId::proportional(11.0), ink, r.width());
            if on && st.playing && !st.finale {
                let read = s.map_or(0.0, |s| s.says.chars().count() as f64 * READ);
                let k = ((now - st.since) / ((SWEEP + STAY + read) * st.pace.stretch())).clamp(0.0, 1.0) as f32;
                let low = Rect::from_min_size(pos2(r.left(), r.bottom() - 3.0), vec2(r.width() * k, 3.0));
                ui.painter().rect_filled(low, 0.0, t.accent);
            }
            if let Some(s) = s.filter(|s| s.inside > 1) {
                let b = Rect::from_min_size(pos2(r.right() - 32.0, r.top() + 4.0), vec2(28.0, 17.0));
                let open = ui.interact(b, ui.scope_id().with(("open", i)), Sense::click());
                open.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Open {name}", &[("name", name)])));
                ui.painter().rect_filled(b, 8.0, if open.hovered() { t.accent } else { theme::fade(Color32::BLACK, 0.62) });
                ui.painter().text(
                    pos2(b.left() + 7.0, b.center().y),
                    Align2::LEFT_CENTER,
                    s.inside.to_string(),
                    theme::semibold(10.5),
                    Color32::WHITE,
                );
                let a = Rect::from_center_size(pos2(b.right() - 8.0, b.center().y), Vec2::splat(9.0));
                icons::paint(ui.painter(), Icon::Right, a, Color32::WHITE);
                let tip = trf("{n} blocks inside: show each as a step", &[("n", &s.inside.to_string())]);
                if open.on_hover_text(tip).clicked() {
                    turned = Some(s.path.clone());
                    continue;
                }
            }
            let resp = match s {
                Some(s) => resp.on_hover_text(tr(&s.says)),
                None => resp,
            };
            if resp.clicked() {
                hopped = Some(i);
            }
        }
    });
    if let Some(i) = hopped {
        hop(st, i, now, out);
    }
    if let Some(path) = turned {
        if !st.opened.remove(&path) {
            st.opened.insert(path);
        } else {
            // What was open inside it closes with it.
            st.opened.retain(|p| !p.starts_with(&path));
        }
    }
}
