//! Explore: nine versions of the person's picture. A click on the best one makes it the look, and
//! eight variations grow around it. Nobody has to know what an effect is called to find a look.
//!
//! A picture without a look starts with nine very different presets; with one, the first grid
//! already grows around it. The grid follows the look: when it is changed anywhere else, the
//! variations are made anew.
//!
//! No cell is ever just empty. While a grid is made, the pictures that are being tried pass by in
//! it, and a line says how far it is. The grid itself starts with the small pictures it was chosen
//! by, until the sharp ones are there. What fails says so, and can be tried again.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use neodag::Graph;
use neodag::project::{self, OUT};
use neofx::Image;
use neolab::explore::{self, Ask, Kind, MIDDLE, Round, Survey, TILES, Tile, Trail};
use neolab::{Rough, Watch};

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
/// How long a picture that is being tried stays at least, and takes to appear.
const GLIMPSE: f64 = 0.7;
const GLIMPSE_IN: f64 = 0.25;
/// Pictures being tried reach the window at most this often.
const GLIMPSES: Duration = Duration::from_millis(60);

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
    /// A picture that was just tried for the grid.
    Tried(egui::ColorImage),
    Grid(Box<Ask>, Vec<Tile>),
    /// The picture of a look, known by its address; `None` when it could not be drawn.
    Picture(usize, Option<egui::ColorImage>),
    Failed(String),
}

/// The picture of a look on show.
struct Shown {
    tex: TextureHandle,
    /// The small one it was chosen by: the sharp one is still to come.
    rough: bool,
}

/// A picture that is being tried, passing by in a cell.
struct Glimpse {
    tex: TextureHandle,
    before: Option<TextureHandle>,
    since: f64,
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
    /// A grid is on its way, and what it grows around (`None`: presets).
    waiting: bool,
    asked: Option<Arc<Graph>>,
    pictures: HashMap<usize, Shown>,
    /// The looks whose sharp picture could not be drawn.
    failed: HashSet<usize>,
    glimpses: [Option<Glimpse>; TILES],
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

    /// Whether every picture of the grid on show is there, as sharp as it gets.
    pub fn is_sharp(&self) -> bool {
        let tiles = self.trail.round().map(|r| r.tiles.as_slice()).unwrap_or_default();
        !tiles.is_empty() && tiles.iter().all(|t| self.pictures.get(&address(&t.look)).is_some_and(|p| !p.rough))
    }

    /// Whether every cell of the grid shows something: a picture, or that there will be none.
    pub fn is_filled(&self) -> bool {
        let tiles = self.trail.round().map(|r| r.tiles.as_slice()).unwrap_or_default();
        !tiles.is_empty() && tiles.iter().map(|t| address(&t.look)).all(|k| self.pictures.contains_key(&k) || self.failed.contains(&k))
    }

    /// The grid on show.
    pub fn trail(&self) -> &Trail {
        &self.trail
    }

    fn ask(&mut self, ui: &Ui, view: &View<'_>, around: Option<Arc<Graph>>, side: usize) {
        let what = What::Grid(self.trail.ask(around.clone()));
        self.start(ui, view, what, side);
        self.waiting = true;
        self.asked = around;
        self.glimpses = Default::default();
        self.problem = None;
    }

    /// Tries once more what failed, or seems stuck.
    fn retry(&mut self, ui: &Ui, view: &View<'_>, side: usize) {
        if self.is_stuck()
            && let Some(b) = self.bench.take()
        {
            b.abandon();
        }
        self.failed.clear();
        if self.waiting || self.problem.is_some() {
            let around = self.asked.clone();
            self.ask(ui, view, around, side);
        }
    }

    fn is_stuck(&self) -> bool {
        self.bench.as_ref().is_some_and(Bench::is_stuck)
    }

    /// The picture has another outline: whatever works on it is rendered anew.
    fn again(&mut self) {
        for t in self.trail.rounds().0.iter().flat_map(|r| &r.tiles).filter(|t| t.look.needs_subject(OUT)) {
            let key = address(&t.look);
            self.failed.remove(&key);
            if let Some(p) = self.pictures.get_mut(&key) {
                p.rough = true;
            }
        }
    }

    /// Asks for the sharp pictures that are still missing: those of the grid on show, then those of
    /// the others. A click stops the work on a grid, so one that a person goes back to may have
    /// some left to do.
    fn complete(&mut self, ui: &Ui, view: &View<'_>, side: usize) {
        if self.waiting || self.is_busy() {
            return;
        }
        let missing = |r: &Round| -> Vec<Arc<Graph>> {
            let keys = r.tiles.iter().map(|t| (address(&t.look), &t.look));
            let left = keys.filter(|(k, _)| !self.failed.contains(k) && self.pictures.get(k).is_none_or(|p| p.rough));
            left.map(|(_, l)| Arc::clone(l)).collect()
        };
        let here = self.trail.round().into_iter();
        let looks = here.chain(self.trail.rounds().0.iter().rev()).map(missing).find(|l| !l.is_empty());
        if let Some(looks) = looks {
            self.start(ui, view, What::Again(looks), side);
        }
    }

    /// The picture of a look, as good as there is one.
    fn texture(&self, look: &Arc<Graph>) -> Option<&TextureHandle> {
        self.pictures.get(&address(look)).map(|p| &p.tex)
    }

    fn start(&mut self, ui: &Ui, view: &View<'_>, what: What, side: usize) {
        let job =
            Job { library: Arc::clone(view.doc.library()), library_rev: view.doc.library_rev(), photo: Arc::clone(view.photo), what, side };
        self.bench.get_or_insert_with(|| worker(ui.ctx())).ask(job);
    }

    /// Takes what the worker has finished.
    fn receive(&mut self, ui: &Ui) {
        let now = ui.input(|i| i.time);
        let texture = |img| ui.ctx().load_texture("variation", img, TextureOptions::LINEAR);
        for m in self.bench.iter().flat_map(Bench::take).collect::<Vec<_>>() {
            match m {
                Made::Tried(img) => self.glimpse(texture(img), now),
                Made::Grid(ask, tiles) => {
                    for t in &tiles {
                        if let Some(r) = &t.rough {
                            // A picture that is there already is better.
                            self.pictures.entry(address(&t.look)).or_insert_with(|| Shown { tex: texture(rough(r)), rough: true });
                        }
                    }
                    self.trail.show(&ask, tiles);
                    self.waiting = false;
                    self.flight = None;
                    self.arrived = now;
                    // Pictures of grids that were given up are let go.
                    let kept: HashSet<usize> = self.trail.rounds().0.iter().flat_map(|r| &r.tiles).map(|t| address(&t.look)).collect();
                    self.pictures.retain(|k, _| kept.contains(k));
                    self.failed.retain(|k| kept.contains(k));
                }
                Made::Picture(key, Some(img)) => {
                    self.failed.remove(&key);
                    self.pictures.insert(key, Shown { tex: texture(img), rough: false });
                }
                Made::Picture(key, None) => {
                    self.failed.insert(key);
                }
                Made::Failed(e) => self.fail(e),
            }
        }
        if self.bench.as_ref().is_some_and(Bench::broke) {
            self.fail(tr("Something went wrong while the pictures were made.").to_owned());
        }
    }

    /// The work ended early. Without a grid there is a problem; with one, some of it stays rough.
    fn fail(&mut self, why: String) {
        if self.waiting {
            self.waiting = false;
            self.problem = Some(why);
            return;
        }
        let tiles = self.trail.rounds().0.iter().flat_map(|r| &r.tiles).map(|t| address(&t.look));
        self.failed.extend(tiles.filter(|k| self.pictures.get(k).is_none_or(|p| p.rough)));
    }

    /// Lets a picture that is being tried pass by, where the last one has been there the longest.
    fn glimpse(&mut self, tex: TextureHandle, now: f64) {
        // The picked one keeps the middle.
        let free = (0..TILES).filter(|i| self.flight.is_none() || *i != MIDDLE);
        let since = |i: &usize| self.glimpses[*i].as_ref().map_or(f64::MIN, |g| g.since);
        if let Some(i) = free.min_by(|a, b| since(a).total_cmp(&since(b)))
            && now - since(&i) > GLIMPSE
        {
            let before = self.glimpses[i].take().map(|g| g.tex);
            self.glimpses[i] = Some(Glimpse { tex, before, since: now });
        }
    }
}

fn rough(r: &Rough) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([r.width, r.height], &r.rgba)
}

fn worker(ctx: &egui::Context) -> Bench<Job, Made> {
    // Trying every preset on a picture is done once for it.
    let mut survey: Option<((u64, u64), Survey)> = None;
    let mut small: Option<((u64, usize), Arc<Image>)> = None;
    Bench::new(ctx, "neoset-explore", move |job: Job, tray: &Tray<Made>| {
        let last = Mutex::new(None::<Instant>);
        // Passes on what is tried, as often as a person can follow, and how far this part of the
        // work is.
        let part = |from: f32, to: f32| {
            let last = &last;
            move |share: f32, tried: Option<&Image>| {
                tray.tell(from + (to - from) * share);
                let Some(p) = tried else { return };
                let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
                if last.is_none_or(|t| t.elapsed() > GLIMPSES) {
                    *last = Some(Instant::now());
                    drop(last);
                    tray.put(Made::Tried(rough(&Rough::from(p))));
                }
            }
        };
        let made = (|| {
            let looks = match job.what {
                What::Again(looks) => looks,
                What::Grid(ask) => {
                    // How a preset suits a picture hardly depends on where its outline runs.
                    let key = (job.photo.pixels(), job.library_rev);
                    let mut from = 0.0;
                    if survey.as_ref().is_none_or(|(k, _)| *k != key) {
                        // For nine presets, that is all there is to do.
                        from = if ask.around.is_some() { 0.6 } else { 1.0 };
                        let watch = Watch { stop: tray.stop(), tell: &part(0.0, from) };
                        survey = Some((key, Survey::new(&job.library, &job.photo, watch)?));
                    }
                    let Some((_, survey)) = &survey else { return Ok(()) };
                    let watch = Watch { stop: tray.stop(), tell: &part(from, 1.0) };
                    let tiles = explore::grid(&job.library, survey, &ask, watch)?;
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
                let img = p.ok().map(|p| egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.to_rgba8()));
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
    st.complete(ui, view, side);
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
        st.again();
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
            (st.flight, st.problem) = (None, None);
        }
        None => st.ask(ui, view, around(view), side),
    }
}

fn header(ui: &mut Ui, st: &mut ExploreState, view: &View<'_>, side: usize, out: &mut Vec<Intent>) {
    let t = tokens();
    let fresh = st.trail.round().is_none_or(|r| r.around.is_none());
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        let title = |ui: &mut Ui, s: &str| ui.label(RichText::new(s).font(theme::semibold(14.0)).color(t.text));
        if st.photo != Some(view.photo.pixels()) {
            title(ui, tr("Finding the subject of your picture…"));
            progress(ui, view.subject.search.map_or(0.0, |(_, share)| share));
        } else if st.is_stuck() {
            title(ui, tr("This takes unusually long"));
            if widgets::pill_primary(ui, tr("Try Again")).clicked() {
                st.retry(ui, view, side);
            }
        } else if st.waiting {
            let presets = || trf("Trying {n} presets on your picture…", &[("n", &neolab::presets(view.doc.library()).count().to_string())]);
            title(ui, &if st.asked.is_some() { tr("Growing eight more around it…").to_owned() } else { presets() });
            progress(ui, st.bench.as_ref().map_or(0.0, Bench::share));
        } else if st.problem.is_some() {
            title(ui, tr("No pictures yet"));
        } else {
            title(ui, if fresh { tr("Click the one you like best") } else { tr("Click the best one: eight more grow around it") });
        }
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

/// How far the work on the next grid is.
fn progress(ui: &mut Ui, share: f32) {
    let t = tokens();
    let (r, resp) = ui.allocate_exact_size(vec2(130.0, 4.0), Sense::hover());
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, tr("New pictures"));
        info.value = Some(f64::from(share));
        info
    });
    // It never looks as if nothing had begun, and glides from one part to the next.
    let k = ui.ctx().animate_value_with_time(resp.id.with("share"), share.clamp(0.04, 1.0), 0.2);
    ui.painter().rect_filled(r, 2.0, t.field_border);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * k, r.height())), 2.0, t.accent);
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
    if let Some(e) = st.problem.clone() {
        widgets::empty(ui, tr("The pictures could not be made"), &e);
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            if widgets::pill_primary(ui, tr("Try Again")).clicked() {
                st.retry(ui, view, side);
            }
        });
        return;
    }
    let tiles: Vec<Tile> = st.trail.round().map(|r| r.tiles.clone()).unwrap_or_default();
    let grown = st.trail.round().is_some_and(|r| r.around.is_some());
    // Nothing to show yet, or the picked one is on its way to the middle.
    let gone = st.flight.map(|(_, since)| ease((now - since) / FLIGHT));
    let arriving = now - st.arrived < APPEAR + STAGGER * TILES as f64;
    if tiles.is_empty() || gone.is_some() || arriving {
        // What was tried last stays below the new grid until that has appeared.
        for (i, c) in cells.iter().enumerate() {
            waiting(ui, *c, now, i, gone.unwrap_or(1.0));
            if let Some(g) = &st.glimpses[i] {
                glimpse(ui, g, *c, now);
            }
        }
        ui.ctx().request_repaint();
    } else if !st.waiting {
        st.glimpses = Default::default();
    }
    let mut picked = None;
    let mut retry = false;
    // The moving one is drawn last, over the others.
    let mut order: Vec<usize> = (0..tiles.len().min(TILES)).collect();
    order.sort_by_key(|i| st.flight.is_some_and(|(f, _)| f == *i));
    for i in order {
        let tile = &tiles[i];
        let is_now = grown && i == MIDDLE;
        let key = address(&tile.look);
        let (shown, failed) = (st.pictures.get(&key), st.failed.contains(&key));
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
        if shown.is_none() && !failed && alpha >= 1.0 {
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
        match shown {
            Some(p) => {
                widgets::cover(ui.painter(), &p.tex, rect, t.radius_lg, white);
                if p.rough && !failed && st.flight.is_none() {
                    sheen(ui, rect, now, i);
                    ui.ctx().request_repaint();
                }
            }
            None => {
                ui.painter().rect_filled(rect, t.radius_lg, theme::fade(t.field, alpha));
            }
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
        if failed && st.flight.is_none() {
            let corner = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + if is_now { 34.0 } else { 8.0 }), vec2(110.0, 26.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(corner).id_salt(("failed", i)));
            retry |= widgets::pill_primary(&mut inner, tr("Try Again")).on_hover_text(tr("The sharp picture could not be drawn")).clicked();
        }
    }
    if retry {
        st.retry(ui, view, side);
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

/// A picture that is being tried, passing by: fainter than one that can be picked.
fn glimpse(ui: &Ui, g: &Glimpse, rect: Rect, now: f64) {
    let (k, radius) = (ease((now - g.since) / GLIMPSE_IN), tokens().radius_lg);
    let ink = |k: f32| Color32::from_white_alpha((k * 110.0) as u8);
    if let Some(before) = g.before.as_ref().filter(|_| k < 1.0) {
        widgets::cover(ui.painter(), before, rect, radius, ink(1.0 - k));
    }
    widgets::cover(ui.painter(), &g.tex, rect, radius, ink(k));
}

/// Light that runs over a rough picture while the sharp one is made.
fn sheen(ui: &Ui, rect: Rect, now: f64, i: usize) {
    let at = ((now * 0.8 - i as f64 * 0.08).rem_euclid(1.6) / 1.1) as f32;
    let wide = rect.width() * 0.3;
    let x = rect.left() - wide + (rect.width() + 2.0 * wide) * at;
    let mut m = egui::Mesh::default();
    for (x, a) in [(x - wide, 0), (x, 26), (x + wide, 0)] {
        m.colored_vertex(pos2(x, rect.top()), Color32::from_white_alpha(a));
        m.colored_vertex(pos2(x, rect.bottom()), Color32::from_white_alpha(a));
    }
    for i in [0, 2] {
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i + 1, i + 2, i + 3);
    }
    let p = ui.painter();
    p.with_clip_rect(rect.shrink(1.0).intersect(p.clip_rect())).add(m);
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
            Some(l) => widgets::thumb(ui, st.texture(l), c, t.radius, i != at && !resp.hovered()),
            None => {
                ui.painter().rect_filled(c, t.radius, t.field);
                // The nine styles themselves, very small.
                let s = (size - Vec2::splat(8.0)) / 3.0;
                for (k, tile) in r.tiles.iter().enumerate().take(TILES) {
                    let m =
                        Rect::from_min_size(c.min + Vec2::splat(2.0) + vec2((k % 3) as f32, (k / 3) as f32) * (s + Vec2::splat(2.0)), s);
                    widgets::thumb(ui, st.texture(&tile.look), m, 1, i != at && !resp.hovered());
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
        (st.flight, st.problem) = (None, None);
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
