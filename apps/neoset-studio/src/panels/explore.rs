//! Explore: nine versions of the person's picture. A click on the best one makes it the look, and
//! eight variations grow around it. Nobody has to know what an effect is called to find a look.
//!
//! A picture without a look starts with nine very different presets; with one, the first grid
//! already grows around it. The grid follows the look: when it is changed anywhere else, the
//! variations are made anew.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use neodag::Graph;
use neodag::project::{self, OUT};
use neofx::Image;
use neolab::explore::{self, Ask, Kind, MIDDLE, Survey, TILES, Tile, Trail};

use super::{Intent, Peek, Sketch, View, picture_key};
use crate::bench::{Bench, Tray};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{self, tokens};
use crate::widgets;

/// How long the picked picture takes to move to the middle.
const FLIGHT: f64 = 0.34;
/// How long a new picture takes to appear, and how much later the next one starts.
const APPEAR: f64 = 0.28;
const STAGGER: f64 = 0.035;
/// The look must have rested this long before the grid follows it.
const CALM: f64 = 0.45;
const GAP: f32 = 8.0;
/// Height of the strip with the steps so far.
const STRIP: f32 = 58.0;

struct Job {
    library: Arc<Graph>,
    library_rev: u64,
    photo: Arc<Image>,
    what: What,
    /// Long side of the pictures, in pixels.
    side: usize,
}

enum What {
    /// A new grid.
    Grid(Ask),
    /// New pictures of looks that are on show already.
    Again(Vec<Arc<Graph>>),
}

enum Made {
    Grid(Box<Ask>, Vec<Tile>),
    /// The picture of a look, known by its address.
    Picture(usize, egui::ColorImage),
    Failed(String),
}

/// What a look is known by while it is on show.
fn address(look: &Arc<Graph>) -> usize {
    Arc::as_ptr(look) as usize
}

#[derive(Default)]
pub struct ExploreState {
    trail: Trail,
    bench: Option<Bench<Job, Made>>,
    /// The picture the grids are of, and with which subject their pictures were made.
    photo: Option<u64>,
    subject: u64,
    /// What the look does that the grid on show grew around (or that was picked from it).
    base: u64,
    /// What the look did in the frame before, and when that changed.
    seen: u64,
    changed_at: f64,
    /// A grid is on its way.
    waiting: bool,
    pictures: HashMap<usize, TextureHandle>,
    /// The tile that is moving to the middle, and since when.
    flight: Option<(usize, f64)>,
    /// When the grid on show arrived.
    arrived: f64,
    problem: Option<String>,
}

impl std::fmt::Debug for ExploreState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExploreState").field("waiting", &self.waiting).finish_non_exhaustive()
    }
}

impl ExploreState {
    pub fn is_busy(&self) -> bool {
        self.waiting || self.bench.as_ref().is_some_and(Bench::is_busy)
    }

    /// The grid on show.
    pub fn trail(&self) -> &Trail {
        &self.trail
    }

    fn ask(&mut self, ui: &Ui, view: &View<'_>, around: Option<Arc<Graph>>, side: usize) {
        let what = What::Grid(self.trail.ask(around));
        self.start(ui, view, what, side);
        self.waiting = true;
        self.problem = None;
    }

    /// The picture has another outline: whatever works on it is rendered anew.
    fn again(&mut self, ui: &Ui, view: &View<'_>, side: usize) {
        let tiles = self.trail.rounds().0.iter().flat_map(|r| &r.tiles);
        let looks: Vec<Arc<Graph>> = tiles.filter(|t| t.look.needs_subject(OUT)).map(|t| Arc::clone(&t.look)).collect();
        if !looks.is_empty() {
            self.start(ui, view, What::Again(looks), side);
        }
    }

    fn start(&mut self, ui: &Ui, view: &View<'_>, what: What, side: usize) {
        let job =
            Job { library: Arc::clone(view.doc.library()), library_rev: view.doc.library_rev(), photo: Arc::clone(view.photo), what, side };
        self.bench.get_or_insert_with(|| worker(ui.ctx())).ask(job);
    }

    /// Takes what the worker has finished.
    fn receive(&mut self, ui: &Ui) {
        let now = ui.input(|i| i.time);
        for m in self.bench.iter().flat_map(Bench::take).collect::<Vec<_>>() {
            match m {
                Made::Grid(ask, tiles) => {
                    self.trail.show(&ask, tiles);
                    self.waiting = false;
                    self.flight = None;
                    self.arrived = now;
                    // Pictures of grids that were given up are let go.
                    let kept: Vec<usize> = self.trail.rounds().0.iter().flat_map(|r| &r.tiles).map(|t| address(&t.look)).collect();
                    self.pictures.retain(|k, _| kept.contains(k));
                }
                Made::Picture(key, img) => {
                    self.pictures.insert(key, ui.ctx().load_texture("variation", img, TextureOptions::LINEAR));
                }
                Made::Failed(e) => {
                    self.waiting = false;
                    self.problem = Some(e);
                }
            }
        }
    }
}

fn worker(ctx: &egui::Context) -> Bench<Job, Made> {
    // Trying every preset on a picture is done once for it.
    let mut survey: Option<((u64, u64), Survey)> = None;
    let mut small: Option<((u64, usize), Arc<Image>)> = None;
    Bench::new(ctx, "neoset-explore", move |job: Job, tray: &Tray<Made>| {
        let made = (|| {
            let looks = match job.what {
                What::Again(looks) => looks,
                What::Grid(ask) => {
                    // How a preset suits a picture hardly depends on where its outline runs.
                    let key = (job.photo.pixels(), job.library_rev);
                    if survey.as_ref().is_none_or(|(k, _)| *k != key) {
                        survey = Some((key, Survey::new(&job.library, &job.photo, tray.stop())?));
                    }
                    let Some((_, survey)) = &survey else { return Ok(()) };
                    let tiles = explore::grid(&job.library, survey, &ask, tray.stop())?;
                    // The middle first, then the others.
                    let mut looks: Vec<Arc<Graph>> = tiles.iter().map(|t| Arc::clone(&t.look)).collect();
                    if ask.around.is_some() && looks.len() > MIDDLE {
                        looks.swap(0, MIDDLE);
                    }
                    tray.put(Made::Grid(Box::new(ask), tiles));
                    looks
                }
            };
            let size = (job.photo.fp, job.side);
            if small.as_ref().is_none_or(|(k, _)| *k != size) {
                small = Some((size, Arc::new(job.photo.downscale(job.side))));
            }
            let Some((_, photo)) = &small else { return Ok(()) };
            neolab::pictures(&looks, photo, tray.stop(), |i, p| {
                let img = egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.to_rgba8());
                tray.put(Made::Picture(address(&looks[i]), img));
            })
        })();
        match made {
            Ok(()) | Err(neolab::Error::Stopped) => {}
            Err(e) => tray.put(Made::Failed(e.to_string())),
        }
    })
}

/// What the person's look does to a picture.
fn look_now(view: &View<'_>) -> u64 {
    view.look.hashes.get(OUT).copied().unwrap_or(0)
}

/// The look to grow around, unless there is none yet.
fn around(view: &View<'_>) -> Option<Arc<Graph>> {
    (!view.doc.is_blank()).then(|| Arc::clone(view.doc.look()))
}

pub fn show(ui: &mut Ui, st: &mut ExploreState, view: &View<'_>, out: &mut Vec<Intent>) {
    st.receive(ui);
    let rect = ui.available_rect_before_wrap();
    let aspect = view.photo.width.max(1) as f32 / view.photo.height.max(1) as f32;
    // Pictures as sharp as the window can show them, in steps so that a drag of a divider does not
    // ask for new ones.
    let cell_w = (rect.width() - 2.0 * GAP) / 3.0;
    let side = (cell_w * ui.ctx().pixels_per_point() * (1.0 / aspect).max(1.0) / 128.0).ceil().clamp(2.0, 6.0) as usize * 128;
    follow(ui, st, view, side);
    header(ui, st, view, side, out);
    let strip = if st.trail.rounds().0.len() > 1 { STRIP } else { 0.0 };
    let area = ui.available_rect_before_wrap();
    let area = Rect::from_min_max(area.min + vec2(0.0, 6.0), area.max - vec2(0.0, strip));
    grid(ui, st, view, area, aspect, side, out);
    if strip > 0.0 {
        steps_so_far(ui, st, view, Rect::from_min_max(pos2(area.left(), area.bottom() + 6.0), rect.max), aspect, out);
    }
}

/// Keeps the grid with the picture and the look.
fn follow(ui: &Ui, st: &mut ExploreState, view: &View<'_>, side: usize) {
    let now = ui.input(|i| i.time);
    let look = look_now(view);
    if st.photo != Some(view.photo.pixels()) {
        // Looks that cut the subject out are only worth showing once it is found.
        if view.subject.known == super::subject::Known::Looking {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        // Another picture: what suited the last one says little about it.
        st.trail = st.trail.restart(view.photo.pixels());
        st.pictures.clear();
        st.photo = Some(view.photo.pixels());
        st.subject = view.photo.fp;
        (st.base, st.seen) = (look, look);
        st.ask(ui, view, around(view), side);
        return;
    }
    if st.subject != view.photo.fp && !st.is_busy() {
        // The same picture with another outline: the same looks, seen again.
        st.subject = view.photo.fp;
        st.again(ui, view, side);
    }
    if look != st.seen {
        st.seen = look;
        st.changed_at = now;
    }
    if look == st.base {
        return;
    }
    // Something else changed the look: a control, a preset, a step back.
    let rest = CALM - (now - st.changed_at);
    if rest > 0.0 || ui.input(|i| i.pointer.any_down()) {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(rest.max(0.05)));
        return;
    }
    st.base = look;
    let (rounds, _) = st.trail.rounds();
    let before = rounds.iter().rposition(|r| r.around.as_ref().map_or(view.doc.is_blank(), |l| picture_key(l, OUT) == look));
    match before {
        Some(i) => {
            st.trail.go(i);
            st.flight = None;
        }
        None => st.ask(ui, view, around(view), side),
    }
}

fn header(ui: &mut Ui, st: &mut ExploreState, view: &View<'_>, side: usize, out: &mut Vec<Intent>) {
    let t = tokens();
    let fresh = st.trail.round().is_none_or(|r| r.around.is_none());
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        let title = if fresh { tr("Click the one you like best") } else { tr("Click the best one: eight more grow around it") };
        ui.label(RichText::new(title).font(theme::semibold(14.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::pill(ui, tr("Nine new styles")).on_hover_text(tr("Start over with nine presets you have not seen yet")).clicked() {
                st.ask(ui, view, None, side);
            }
            if !fresh
                && widgets::pill_primary(ui, tr("Eight others")).on_hover_text(tr("Other variations of the look in the middle")).clicked()
            {
                let same = st.trail.round().and_then(|r| r.around.clone());
                st.ask(ui, view, same.or_else(|| around(view)), side);
            }
        });
    });
    if fresh {
        return;
    }
    let mut again = false;
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        ui.label(RichText::new(tr("Close to it")).color(t.text_dim));
        let mut spread = f64::from(st.trail.spread);
        let r = widgets::slider(ui, &mut spread, 0.0..=1.0, false, 150.0, None, tr("How different"))
            .on_hover_text(tr("How far the variations go from the look in the middle"));
        st.trail.spread = spread as f32;
        again |= r.drag_stopped() || r.changed() && !r.dragged();
        ui.label(RichText::new(tr("Wild")).color(t.text_dim));
        widgets::bar_divider(ui);
        ui.label(RichText::new(tr("Try other")).color(t.text_dim));
        for k in Kind::ALL {
            let on = st.trail.kinds.contains(&k);
            if widgets::chip(ui, tr(&k.label().to_lowercase()), on, None).on_hover_text(tr(k.explain())).clicked() {
                // Something has to change.
                if !on {
                    st.trail.kinds.insert(k);
                } else if st.trail.kinds.len() > 1 {
                    st.trail.kinds.remove(&k);
                } else {
                    out.push(Intent::Explain(tr("At least one thing has to change").to_owned()));
                }
                again = true;
            }
        }
    });
    if again {
        let same = st.trail.round().and_then(|r| r.around.clone());
        st.ask(ui, view, same.or_else(|| around(view)), side);
    }
}

fn ease(x: f64) -> f32 {
    let x = x.clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - x).powi(3)
}

/// The nine cells, as large as the area allows.
fn cells(area: Rect, aspect: f32) -> [Rect; TILES] {
    let w = ((area.width() - 2.0 * GAP) / 3.0).min((area.height() - 2.0 * GAP) / 3.0 * aspect).max(24.0);
    let size = vec2(w, w / aspect);
    let whole = size * 3.0 + Vec2::splat(2.0 * GAP);
    let from = pos2(area.center().x - whole.x / 2.0, area.top() + ((area.height() - whole.y) / 2.0).clamp(0.0, 12.0));
    std::array::from_fn(|i| Rect::from_min_size(from + vec2((i % 3) as f32, (i / 3) as f32) * (size + Vec2::splat(GAP)), size))
}

fn grid(ui: &mut Ui, st: &mut ExploreState, view: &View<'_>, area: Rect, aspect: f32, side: usize, out: &mut Vec<Intent>) {
    let t = tokens();
    let now = ui.input(|i| i.time);
    let cells = cells(area, aspect);
    if let Some(e) = &st.problem {
        ui.painter().text(area.center(), Align2::CENTER_CENTER, e, FontId::proportional(13.0), t.text_dim);
        return;
    }
    let tiles: Vec<Tile> = st.trail.round().map(|r| r.tiles.clone()).unwrap_or_default();
    let grown = st.trail.round().is_some_and(|r| r.around.is_some());
    // Nothing to show yet, or the picked one is on its way to the middle.
    let gone = st.flight.map(|(_, since)| ease((now - since) / FLIGHT));
    if tiles.is_empty() || gone.is_some() {
        for (i, c) in cells.iter().enumerate() {
            waiting(ui, *c, now, i, gone.unwrap_or(1.0));
        }
        ui.ctx().request_repaint();
    }
    if tiles.is_empty() {
        let text = trf("Trying {n} presets on your picture…", &[("n", &neolab::presets(view.doc.library()).count().to_string())]);
        widgets::caption(ui.painter(), cells[MIDDLE].center(), Align2::CENTER_CENTER, &text);
    }
    let mut picked = None;
    // The moving one is drawn last, over the others.
    let mut order: Vec<usize> = (0..tiles.len().min(TILES)).collect();
    order.sort_by_key(|i| st.flight.is_some_and(|(f, _)| f == *i));
    for i in order {
        let tile = &tiles[i];
        let is_now = grown && i == MIDDLE;
        let tex = st.pictures.get(&address(&tile.look));
        let mut rect = cells[i];
        let mut alpha = 1.0;
        match (st.flight, gone) {
            (Some((f, _)), Some(k)) if f == i => {
                rect = Rect::from_center_size(rect.center() + (cells[MIDDLE].center() - rect.center()) * k, rect.size());
            }
            (Some(_), Some(k)) => alpha = 1.0 - k,
            _ if !is_now => {
                let k = ease((now - st.arrived - STAGGER * i as f64) / APPEAR);
                if k < 1.0 {
                    ui.ctx().request_repaint();
                }
                alpha = k;
                rect = Rect::from_center_size(rect.center(), rect.size() * (0.94 + 0.06 * k));
            }
            _ => {}
        }
        if alpha <= 0.0 {
            continue;
        }
        if tex.is_none() && alpha >= 1.0 {
            waiting(ui, rect, now, i, 1.0);
            ui.ctx().request_repaint();
        }
        let resp = ui.interact(cells[i], ui.scope_id().with(("variation", i)), Sense::click());
        let words = tile.words.join(" · ");
        let name = if is_now { tr("The look you have now").to_owned() } else { words.clone() };
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Version {n}: {what}", &[("n", &(i + 1).to_string()), ("what", &name)]))
        });
        let hot = resp.hovered() && st.flight.is_none() && !is_now;
        let grow = ui.ctx().animate_bool_with_time(resp.id.with("grow"), hot, 0.10);
        rect = rect.expand(2.5 * grow);
        let white = Color32::from_white_alpha((alpha * 255.0) as u8);
        if let Some(tex) = tex {
            widgets::cover(ui.painter(), tex, rect, t.radius_lg, white);
        }
        if !words.is_empty() && st.flight.is_none_or(|(f, _)| f != i) {
            label(ui, rect, &words, alpha, hot);
        }
        if is_now {
            ui.painter().rect_stroke(rect, t.radius_lg, Stroke::new(2.0, t.accent), StrokeKind::Outside);
            tag(ui, rect, tr("Now"), alpha);
        } else if hot || resp.has_focus() {
            ui.painter().rect_stroke(rect, t.radius_lg, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
        }
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let key = picture_key(&tile.look, OUT);
            out.push(Intent::Peek(Peek::Look(Sketch { key, look: Arc::clone(&tile.look), name })));
        }
        if resp.clicked() && st.flight.is_none() && !is_now {
            picked = Some(i);
        }
    }
    if let Some(i) = picked {
        pick(ui, st, view, i, side, out);
    }
}

/// The best one was clicked: it becomes the look, and the next grid grows around it.
fn pick(ui: &Ui, st: &mut ExploreState, view: &View<'_>, i: usize, side: usize, out: &mut Vec<Intent>) {
    let Some(tile) = st.trail.round().and_then(|r| r.tiles.get(i)).cloned() else { return };
    let Some(look) = st.trail.pick(i) else { return };
    st.base = picture_key(&look, OUT);
    st.flight = Some((i, ui.input(|x| x.time)));
    out.push(match &tile.preset {
        Some(id) => Intent::Open(id.clone()),
        None => adopt(&look, tile.words.join(", ")),
    });
    st.ask(ui, view, Some(look), side);
}

/// Makes `look` the person's, as one step on the timeline.
fn adopt(look: &Graph, title: String) -> Intent {
    Intent::Adopt { nodes: project::nodes(look).cloned().collect(), title, why: tr("Picked in Explore").to_owned() }
}

/// A cell whose picture is still being made: a soft light runs over it.
fn waiting(ui: &Ui, rect: Rect, now: f64, i: usize, alpha: f32) {
    let t = tokens();
    let wave = ((now * 2.2 - i as f64 * 0.35).sin() * 0.5 + 0.5) as f32;
    let fill = theme::fade(theme::shade(t.field, 1.0 + 0.35 * wave), alpha);
    ui.painter().rect_filled(rect, t.radius_lg, fill);
}

/// What a variation is, on its picture.
fn label(ui: &Ui, rect: Rect, words: &str, alpha: f32, hot: bool) {
    let p = ui.painter();
    let font = FontId::proportional(12.0);
    let ink = Color32::from_white_alpha((alpha * 255.0) as u8);
    let mut job = egui::text::LayoutJob::simple(words.to_owned(), font, ink, rect.width() - 18.0);
    job.wrap.max_rows = if hot { 3 } else { 1 };
    job.wrap.overflow_character = Some('…');
    let g = p.layout_job(job);
    let h = g.size().y + 22.0;
    widgets::scrim_round(
        p,
        Rect::from_min_max(pos2(rect.left(), (rect.bottom() - h).max(rect.top())), rect.max),
        0.78 * alpha,
        tokens().radius_lg,
    );
    p.galley(pos2(rect.left() + 9.0, rect.bottom() - g.size().y - 7.0), g, ink);
}

fn tag(ui: &Ui, rect: Rect, text: &str, alpha: f32) {
    let t = tokens();
    let p = ui.painter();
    let g = p.layout_no_wrap(text.to_owned(), theme::semibold(11.0), t.accent_text);
    let r = Rect::from_min_size(rect.min + vec2(8.0, 8.0), g.size() + vec2(14.0, 6.0));
    p.rect_filled(r, 9.0, theme::fade(t.accent, alpha));
    p.galley(r.min + vec2(7.0, 3.0), g, t.accent_text);
}

/// Every grid so far, by the look in its middle: a click goes back there.
fn steps_so_far(ui: &mut Ui, st: &mut ExploreState, view: &View<'_>, rect: Rect, aspect: f32, out: &mut Vec<Intent>) {
    let t = tokens();
    let (rounds, at) = st.trail.rounds();
    let h = rect.height() - 4.0;
    let size = vec2((h * aspect).clamp(30.0, 110.0), h);
    let arrow = 18.0;
    let fits = ((rect.width() + arrow) / (size.x + arrow)).floor().max(1.0) as usize;
    let from = (at + 1 + fits / 3).min(rounds.len()).saturating_sub(fits);
    let mut go = None;
    let mut x = rect.left();
    for (i, r) in rounds.iter().enumerate().skip(from).take(fits) {
        let c = Rect::from_min_size(pos2(x, rect.top() + 2.0), size);
        x += size.x + arrow;
        let resp = ui.interact(c, ui.scope_id().with(("round", i)), Sense::click());
        // What was picked there says what the step was.
        let from_pick = i.checked_sub(1).and_then(|b| rounds.get(b)).and_then(|b| b.tiles.get(b.picked?)).map(|x| x.words.join(" · "));
        let name = match (&r.around, from_pick) {
            (None, _) => tr("Nine styles").to_owned(),
            (_, Some(w)) if !w.is_empty() => w,
            _ => tr("Your look").to_owned(),
        };
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                i == at,
                trf("Step {n}: {what}", &[("n", &(i + 1).to_string()), ("what", &name)]),
            )
        });
        match &r.around {
            Some(l) => widgets::thumb(ui, st.pictures.get(&address(l)), c, t.radius, i != at && !resp.hovered()),
            None => {
                ui.painter().rect_filled(c, t.radius, t.field);
                // The nine styles themselves, very small.
                let s = (size - Vec2::splat(8.0)) / 3.0;
                for (k, tile) in r.tiles.iter().enumerate().take(TILES) {
                    let m =
                        Rect::from_min_size(c.min + Vec2::splat(2.0) + vec2((k % 3) as f32, (k / 3) as f32) * (s + Vec2::splat(2.0)), s);
                    widgets::thumb(ui, st.pictures.get(&address(&tile.look)), m, 1, i != at && !resp.hovered());
                }
            }
        }
        if i == at {
            ui.painter().rect_stroke(c, t.radius, Stroke::new(2.0, t.accent), StrokeKind::Outside);
        }
        if i + 1 < rounds.len() && i + 1 < from + fits {
            let a = Rect::from_center_size(pos2(c.right() + arrow / 2.0, c.center().y), Vec2::splat(11.0));
            icons::paint(ui.painter(), Icon::Right, a, t.text_faint);
        }
        if resp.on_hover_text(trf("Back to: {what}", &[("what", &name)])).clicked() && i != at {
            go = Some((i, r.around.clone(), name));
        }
    }
    if let Some((i, look, name)) = go {
        st.trail.go(i);
        st.flight = None;
        match look {
            Some(look) => {
                st.base = picture_key(&look, OUT);
                out.push(adopt(&look, trf("Back to: {what}", &[("what", &name)])));
            }
            // Among the presets again; the look stays until one of them is clicked.
            None => st.base = look_now(view),
        }
    }
}
