//! The picture's subject: looking for it in the background, taking in what the brush paints, and
//! getting the precise finders. The window never waits for any of it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, TextureOptions};
use neodag::project::OUT;
use neofx::color::smoothstep;
use neofx::{Image, Matte};
use neosubject::{DownloadError, FindError, Method, Model};

use super::{Studio, Tone};
use crate::bench::background;
use crate::doc::Painted;
use crate::i18n::{tr, trf};
use crate::panels::subject::{By, Coming, Do, Known, method_label, method_of};
use crate::theme::tokens;
use crate::workspace::{self, Pane};

/// How long after a picture is opened its subject is looked for when nothing needs it yet, so
/// that it is there when something does.
const CALM: Duration = Duration::from_millis(900);
/// Longest side of the outline the views work with.
const MIDDLE: usize = 1600;
/// Longest side of the small picture of the subject.
const CARD: usize = 340;
/// Outlines kept so that taking a stroke back is instant, in bytes.
const KEPT: usize = 384 << 20;

/// Something running on a thread of its own.
#[derive(Debug)]
struct Work<T> {
    out: Receiver<T>,
    share: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

/// How a worker says how far it is, and hears whether to go on.
struct Line {
    share: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
}

impl Line {
    fn go_on(&self, share: f32) -> bool {
        self.share.store(share.to_bits(), Ordering::Relaxed);
        self.ctx.request_repaint_after(Duration::from_millis(80));
        !self.stop.load(Ordering::Relaxed)
    }
}

enum State<T> {
    Running,
    Done(T),
    /// It ended without a word.
    Lost,
}

impl<T: Send + 'static> Work<T> {
    fn spawn(ctx: &egui::Context, name: &str, work: impl FnOnce(&Line) -> T + Send + 'static) -> Self {
        let (tx, out) = mpsc::channel();
        let (share, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let line = Line { share: Arc::clone(&share), stop: Arc::clone(&stop), ctx: ctx.clone() };
        let spawned = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
            let _ = tx.send(work(&line));
            line.ctx.request_repaint();
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start the thread {name}: {e}");
        }
        Self { out, share, stop }
    }

    fn poll(&self) -> State<T> {
        match self.out.try_recv() {
            Ok(v) => State::Done(v),
            Err(TryRecvError::Empty) => State::Running,
            Err(TryRecvError::Disconnected) => State::Lost,
        }
    }

    fn share(&self) -> f32 {
        f32::from_bits(self.share.load(Ordering::Relaxed))
    }
}

impl<T> Work<T> {
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

type Found = Result<Option<Arc<Matte>>, FindError>;

/// An outline ready to go on the picture.
#[derive(Debug)]
struct Outline {
    /// How many strokes are in it.
    strokes: usize,
    full: Arc<Matte>,
    middle: Arc<Matte>,
    shade: egui::ColorImage,
    card: egui::ColorImage,
}

/// What goes on about the subject of the open picture.
#[derive(Debug)]
pub(super) struct Finder {
    /// What was found, before the brush.
    base: Option<Arc<Matte>>,
    /// The method whose answer that is (also when the answer is that nothing stands out).
    have: Option<Method>,
    /// The person asked for it.
    asked: bool,
    /// Something on screen works on it.
    needed: bool,
    /// The precise finder could not run: the instant one has to do.
    failed: bool,
    /// The picture has what there is to know about its subject.
    settled: bool,
    /// What was found and painted is not on the picture yet.
    stale: bool,
    /// Counts up when outlines made before no longer count.
    age: u64,
    kept: Vec<(usize, Arc<Matte>)>,
    search: Option<(Method, Work<Found>)>,
    painting: Option<(u64, Work<Outline>)>,
    fetches: Vec<(Model, Work<Result<bool, DownloadError>>)>,
    opened: Instant,
    told: bool,
}

impl Finder {
    pub(super) fn new() -> Self {
        Self {
            base: None,
            have: None,
            asked: false,
            needed: false,
            failed: false,
            settled: false,
            stale: false,
            age: 0,
            kept: Vec::new(),
            search: None,
            painting: None,
            fetches: Vec::new(),
            opened: Instant::now(),
            told: false,
        }
    }

    fn forget(&mut self) {
        if let Some((_, w)) = self.search.take() {
            w.stop();
        }
        self.painting = None;
        self.kept.clear();
        self.age += 1;
    }

    /// Something that is about to be shown works on the subject.
    pub(super) fn need(&mut self) {
        self.needed = true;
    }
}

/// What is left to do before a picture is exported, for the export to do itself.
#[derive(Debug)]
pub(super) struct Finish {
    search: Option<Method>,
    base: Option<Arc<Matte>>,
    painted: Painted,
}

impl Finish {
    /// `picture` with its subject as the person will see it in the end.
    pub(super) fn picture(self, picture: &Image) -> Image {
        let found = match self.search {
            Some(m) => neosubject::find(picture, m, &|_| true).ok().flatten().map(Arc::new).or(self.base),
            None => self.base,
        };
        let painted = paint(picture, found.as_ref().filter(|_| !self.painted.from_nothing), &self.painted.strokes);
        picture.clone().with_subject(painted.filter(|m| has_subject(m)))
    }
}

/// The outline with every stroke in it; `None` when there is neither.
fn paint(picture: &Image, base: Option<&Arc<Matte>>, strokes: &[neosubject::Stroke]) -> Option<Arc<Matte>> {
    match (base, strokes) {
        (b, []) => b.cloned(),
        (Some(b), s) => Some(Arc::new(neosubject::fix(picture, b, s))),
        (None, s) => Some(Arc::new(neosubject::fix(picture, &Matte::new(picture.width, picture.height, Vec::new()), s))),
    }
}

fn has_subject(m: &Matte) -> bool {
    m.data.iter().any(|v| *v >= 0.5)
}

impl Studio {
    /// Another picture was opened. `known` is its outline when it brought one along.
    pub(super) fn forget_subject(&mut self, known: Option<Arc<Matte>>) {
        let f = &mut self.finder;
        f.forget();
        f.base = known;
        f.have = None;
        (f.asked, f.needed, f.failed, f.told) = (false, false, false, false);
        f.settled = f.base.is_some();
        f.stale = f.base.is_some();
        f.opened = Instant::now();
        let s = &mut self.subject;
        s.by = f.base.is_some().then_some(By::Picture);
        s.undone.clear();
        s.editing = false;
        (s.shade, s.card) = (None, None);
        s.rev += 1;
        self.doc.painted = Painted::default();
    }

    /// What was painted when the project was saved.
    pub(super) fn restore_painted(&mut self, painted: Painted) {
        if !painted.is_empty() {
            self.finder.stale = true;
            self.finder.asked |= !painted.from_nothing;
            if painted.from_nothing {
                self.subject.by = Some(By::Hand);
            }
        }
        self.doc.painted = painted;
    }

    /// Whether the subject is looked for and nothing is known yet: what works on it had better
    /// wait a moment.
    pub(super) fn awaits_subject(&self) -> bool {
        self.subject.known == Known::Looking
    }

    pub(super) fn is_subject_settled(&self) -> bool {
        self.finder.search.is_none() && self.finder.painting.is_none() && !self.finder.stale && !self.awaits_subject()
    }

    fn may_search(&self) -> bool {
        (self.prefs.find_subject || self.finder.asked) && !self.doc.painted.from_nothing && self.subject.by != Some(By::Picture)
    }

    /// The finder that should have the last word.
    fn best_finder(&self) -> Method {
        if self.finder.failed { Method::Instant } else { self.subject.settled }
    }

    fn look_needs_subject(&self) -> bool {
        self.look_facts.1.subject.contains(OUT)
    }

    /// What to look with next, if anything.
    fn next_search(&self) -> Option<Method> {
        let f = &self.finder;
        if f.search.is_some() || !self.may_search() {
            return None;
        }
        let worth = self.look_needs_subject() || self.subject.editing;
        // Its pictures wait for the subject.
        let exploring = workspace::is_in_front(&self.layout, Pane::Explore);
        match f.have {
            // Always the instant one first: something to see at once.
            None => (worth || exploring || f.needed || f.asked || f.opened.elapsed() > CALM).then_some(Method::Instant),
            Some(m) => Some(self.best_finder()).filter(|b| *b != m && worth),
        }
    }

    pub(super) fn poll_subject(&mut self, ctx: &egui::Context) {
        self.poll_fetches();
        self.poll_search();
        self.poll_painting(ctx);
        if let Some(method) = self.next_search() {
            let picture = Arc::clone(&self.picture);
            let work = Work::spawn(ctx, "neoset-subject", move |line| {
                let found = background(|| neosubject::find(&picture, method, &|k| line.go_on(k)));
                // Let go of the picture before the window hears of it, which then need not copy it.
                drop(picture);
                found.map(|m| m.map(Arc::new))
            });
            self.finder.search = Some((method, work));
        } else if self.finder.have.is_none() && self.finder.search.is_none() && self.may_search() {
            ctx.request_repaint_after(CALM);
        }
        self.start_painting(ctx);
        self.tell_subject();
    }

    /// Brings what the views know up to date.
    fn tell_subject(&mut self) {
        let waiting = !self.finder.settled && self.may_search();
        let f = &self.finder;
        let s = &mut self.subject;
        s.search = f.search.as_ref().map(|(m, w)| (*m, w.share()));
        s.known = if waiting {
            Known::Looking
        } else if f.base.is_some() || !self.doc.painted.is_empty() {
            Known::Found
        } else if f.have.is_some() {
            Known::Nothing
        } else {
            Known::Not
        };
        s.auto = self.prefs.find_subject;
        s.method = self.prefs.subject_finder;
        s.downloads = f.fetches.iter().map(|(model, w)| Coming { model: *model, share: w.share() }).collect();
    }

    fn poll_search(&mut self) {
        let Some((method, work)) = &self.finder.search else { return };
        let method = *method;
        let found = match work.poll() {
            State::Running => return,
            State::Done(r) => r,
            State::Lost => Err(FindError::Failed(tr("it ended unexpectedly").to_owned())),
        };
        self.finder.search = None;
        match found {
            Ok(Some(m)) => {
                let f = &mut self.finder;
                (f.base, f.have, f.stale) = (Some(m), Some(method), true);
                f.age += 1;
                f.kept.clear();
                self.subject.by = Some(By::Finder(method));
            }
            Ok(None) => {
                let f = &mut self.finder;
                f.have = Some(method);
                // Where a finer eye sees nothing special, the first guess is still the best one.
                if f.base.is_none() {
                    f.settled = true;
                    f.stale = !self.doc.painted.strokes.is_empty();
                    if self.look_needs_subject() && !std::mem::replace(&mut self.finder.told, true) {
                        self.notify(
                            Tone::Info,
                            tr("Nothing stands out in this picture, so the whole picture counts as the subject. Paint another with the brush."),
                        );
                    }
                }
            }
            Err(FindError::Stopped) => {}
            Err(e) => {
                let f = &mut self.finder;
                if method == Method::Instant {
                    (f.have, f.settled) = (Some(method), true);
                }
                f.failed = true;
                let text =
                    trf("The {name} finder could not run ({error}).", &[("name", tr(method_label(method))), ("error", &e.to_string())]);
                self.notify(Tone::Problem, text);
            }
        }
    }

    /// Works out the outline with everything painted, when it is not on the picture yet.
    fn start_painting(&mut self, ctx: &egui::Context) {
        let f = &mut self.finder;
        if !f.stale || f.painting.is_some() {
            return;
        }
        let painted = &self.doc.painted;
        let n = painted.strokes.len();
        // From the last outline that has only strokes in it that are still there.
        let kept = f.kept.iter().rev().find(|(k, _)| *k <= n);
        let (from, base) = match kept {
            Some((k, m)) => (*k, Some(Arc::clone(m))),
            None => (0, f.base.clone().filter(|_| !painted.from_nothing)),
        };
        let strokes = painted.strokes[from..].to_vec();
        let (picture, small) = (Arc::clone(&self.picture), self.render.small_copy());
        let accent = tokens().accent;
        let work = Work::spawn(ctx, "neoset-outline", move |_| {
            let full =
                paint(&picture, base.as_ref(), &strokes).unwrap_or_else(|| Arc::new(Matte::new(picture.width, picture.height, Vec::new())));
            drop(picture);
            let k = (MIDDLE as f32 / full.width.max(full.height).max(1) as f32).min(1.0);
            let side = |n: usize| ((n as f32 * k).round() as usize).max(1);
            let middle = if k < 1.0 { Arc::new(full.resized(side(full.width), side(full.height))) } else { Arc::clone(&full) };
            let shade = shade(&middle, accent);
            let card = card(&small.downscale(CARD), &middle, accent);
            Outline { strokes: n, full, middle, shade, card }
        });
        f.painting = Some((f.age, work));
    }

    fn poll_painting(&mut self, ctx: &egui::Context) {
        let Some((age, work)) = &self.finder.painting else { return };
        let fresh = *age == self.finder.age;
        let done = match work.poll() {
            State::Running => return,
            State::Done(o) => Some(o),
            State::Lost => None,
        };
        self.finder.painting = None;
        let Some(o) = done else {
            // Trying the same again would end the same way.
            (self.finder.stale, self.finder.settled) = (false, true);
            return;
        };
        let now = self.doc.painted.strokes.len();
        if !fresh || o.strokes > now {
            return;
        }
        let f = &mut self.finder;
        f.stale = o.strokes != now;
        f.settled = true;
        f.kept.retain(|(k, _)| *k != o.strokes);
        f.kept.push((o.strokes, Arc::clone(&o.full)));
        f.kept.sort_by_key(|(k, _)| *k);
        while f.kept.len() > 1 && f.kept.iter().map(|(_, m)| m.data.len() * 4).sum::<usize>() > KEPT {
            f.kept.remove(0);
        }
        let some = has_subject(&o.middle);
        let before = self.picture.fp;
        self.render.let_go();
        let blank = Arc::new(Image::filled(1, 1, [0.0; 4]));
        let picture = Arc::unwrap_or_clone(std::mem::replace(&mut self.picture, blank));
        self.picture = Arc::new(picture.with_subject(some.then_some(o.full)));
        if self.picture.fp != before {
            let middle = some.then_some(o.middle);
            self.panels.agent.set_subject(middle.clone());
            self.render.set_subject(middle);
        }
        let load = |slot: &mut Option<egui::TextureHandle>, name: &str, img| match slot {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => *slot = Some(ctx.load_texture(name, img, TextureOptions::LINEAR)),
        };
        load(&mut self.subject.shade, "subject-shade", o.shade);
        load(&mut self.subject.card, "subject-card", o.card);
        self.subject.rev += 1;
    }

    fn poll_fetches(&mut self) {
        let mut ended = Vec::new();
        self.finder.fetches.retain(|(m, w)| match w.poll() {
            State::Running => true,
            State::Done(r) => {
                ended.push((*m, r));
                false
            }
            State::Lost => {
                ended.push((*m, Err(DownloadError::Unreachable(tr("it ended unexpectedly").to_owned()))));
                false
            }
        });
        for (model, r) in ended {
            let method = method_of(model);
            let name = tr(method_label(method));
            match r {
                Ok(true) => {
                    self.use_finder(method);
                    self.notify(Tone::Done, trf("The {name} finder is ready", &[("name", name)]));
                }
                Ok(false) => {}
                Err(e) => {
                    let text = trf("The {name} finder could not be downloaded: {error}", &[("name", name), ("error", &e.to_string())]);
                    self.notify(Tone::Problem, text);
                }
            }
        }
    }

    fn use_finder(&mut self, m: Method) {
        self.prefs.subject_finder = m;
        self.prefs_changed = true;
        self.finder.failed = false;
        self.subject.settled = m.settled();
    }

    pub(super) fn subject_do(&mut self, ctx: &egui::Context, what: Do) {
        match what {
            Do::Edit(on) => {
                self.subject.editing = on;
                if on {
                    self.finder.asked |= !self.doc.painted.from_nothing;
                    self.dialogs.subject = false;
                    if !workspace::is_in_front(&self.layout, Pane::Picture) {
                        workspace::show(&mut self.layout, Pane::Picture);
                    }
                }
            }
            Do::Paint(stroke) => {
                let n = self.doc.painted.strokes.len();
                if !self.subject.undone.is_empty() {
                    // Outlines with the strokes taken back in them are of no more use.
                    self.subject.undone.clear();
                    self.finder.kept.retain(|(k, _)| *k <= n);
                    self.finder.age += 1;
                }
                self.doc.painted.strokes.push(stroke);
                self.finder.stale = true;
                self.saver.touch_session();
            }
            Do::Find | Do::FromNothing => {
                let nothing = what == Do::FromNothing;
                self.finder.forget();
                self.subject.undone.clear();
                self.doc.painted = Painted { from_nothing: nothing, strokes: Vec::new() };
                self.subject.by = nothing.then_some(By::Hand);
                let f = &mut self.finder;
                (f.have, f.failed, f.asked, f.settled, f.stale) = (None, false, !nothing, nothing, nothing);
                if !nothing {
                    f.base = None;
                }
                self.saver.touch_session();
            }
            Do::Auto(on) => {
                self.prefs.find_subject = on;
                self.prefs_changed = true;
            }
            Do::Use(m) => self.use_finder(m),
            Do::Get(model) => {
                if self.finder.fetches.iter().all(|(m, _)| *m != model) {
                    let work = Work::spawn(ctx, "neoset-download", move |line| neosubject::download(model, &|k| line.go_on(k)));
                    self.finder.fetches.push((model, work));
                }
            }
            Do::Stop(model) => {
                for (_, w) in self.finder.fetches.iter().filter(|(m, _)| *m == model) {
                    w.stop();
                }
            }
            Do::Remove(model) => {
                if let Err(e) = model.remove() {
                    self.notify(Tone::Problem, trf("It could not be deleted: {error}", &[("error", &e.to_string())]));
                }
                let next = if self.prefs.subject_finder == method_of(model) { Method::Best } else { self.prefs.subject_finder };
                self.use_finder(next);
            }
        }
    }

    /// Whether undo is about the brush right now.
    pub(super) fn is_brush_undo(&self) -> bool {
        self.subject.editing && !self.doc.painted.strokes.is_empty()
    }

    pub(super) fn is_brush_redo(&self) -> bool {
        self.subject.editing && !self.subject.undone.is_empty()
    }

    pub(super) fn undo_stroke(&mut self) {
        if let Some(s) = self.doc.painted.strokes.pop() {
            self.subject.undone.push(s);
            self.finder.stale = true;
            self.saver.touch_session();
        }
    }

    pub(super) fn redo_stroke(&mut self) {
        if let Some(s) = self.subject.undone.pop() {
            self.doc.painted.strokes.push(s);
            self.finder.stale = true;
            self.saver.touch_session();
        }
    }

    /// What an export has to do first, when the look works on a subject that is not final yet.
    pub(super) fn finish_subject(&self) -> Option<Finish> {
        let search = Some(self.best_finder()).filter(|b| self.may_search() && self.finder.have != Some(*b));
        (self.look_needs_subject() && (search.is_some() || self.finder.stale || self.finder.painting.is_some())).then(|| Finish {
            search,
            base: self.finder.base.clone(),
            painted: self.doc.painted.clone(),
        })
    }
}

/// How much of a thin line along the outline lies on pixel `i`.
fn line_at(m: &Matte, x: usize, y: usize) -> f32 {
    let (x, y) = (x as isize, y as isize);
    let g = (m.at(x + 1, y) - m.at(x - 1, y)).hypot(m.at(x, y + 1) - m.at(x, y - 1)) / 2.0;
    if g < 0.02 {
        return 0.0;
    }
    (1.6 - ((m.at(x, y) - 0.5) / g).abs()).clamp(0.0, 1.0) * smoothstep(0.02, 0.09, g)
}

/// Darkness over everything but the subject, and a line around it.
fn shade(m: &Matte, accent: Color32) -> egui::ColorImage {
    let ink = [accent.r(), accent.g(), accent.b()].map(f32::from);
    let dark = [9.0, 11.0, 18.0];
    let px = (0..m.width * m.height).map(|i| {
        let line = line_at(m, i % m.width, i / m.width);
        let k = (1.0 - m.data[i]) * 0.64 * (1.0 - line);
        let a = line + k;
        let [r, g, b] = std::array::from_fn(|c| ((ink[c] * line + dark[c] * k) / a.max(1e-4)) as u8);
        Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0 + 0.5) as u8)
    });
    egui::ColorImage::new([m.width, m.height], px.collect())
}

/// The subject in colour, everything else dark and grey.
fn card(small: &Image, m: &Matte, accent: Color32) -> egui::ColorImage {
    let m = m.resized(small.width, small.height);
    let ink = [accent.r(), accent.g(), accent.b()].map(|v| f32::from(v) / 255.0);
    let px = small.data.iter().enumerate().map(|(i, p)| {
        let grey = (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]) * 0.2 + 0.03;
        let line = line_at(&m, i % m.width, i / m.width) * 0.8;
        let [r, g, b] = std::array::from_fn(|c| {
            let v = grey + (p[c].clamp(0.0, 1.0) - grey) * m.data[i];
            ((v + (ink[c] - v) * line) * 255.0 + 0.5) as u8
        });
        Color32::from_rgb(r, g, b)
    });
    egui::ColorImage::new([small.width, small.height], px.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(side: usize) -> Matte {
        let c = side as f32 / 2.0;
        let at = |i: usize| ((i % side) as f32 + 0.5 - c).hypot((i / side) as f32 + 0.5 - c);
        Matte::new(side, side, (0..side * side).map(|i| (c * 0.6 - at(i) + 0.5).clamp(0.0, 1.0)).collect())
    }

    #[test]
    fn the_shade_darkens_all_but_the_subject_and_draws_its_edge() {
        let s = shade(&disc(60), Color32::from_rgb(0, 200, 255));
        assert_eq!(s.pixels[30 * 60 + 30].a(), 0, "the subject itself is untouched");
        let far = s.pixels[60 + 1];
        assert!(far.a() > 150 && far.b() < 40);
        let edge = s.pixels[30 * 60 + 47];
        assert!(edge.b() > 150, "{edge:?}");
    }

    #[test]
    fn an_export_finds_what_is_still_missing() {
        let picture = neofx::sample::scene(320, 200).with_subject(None);
        let stroke = neosubject::Stroke { snap: false, softness: 0.0, radius: 0.1, points: vec![[0.5, 0.5]], ..Default::default() };
        let painted = Painted { from_nothing: true, strokes: vec![stroke] };
        let out = Finish { search: None, base: Some(Arc::new(disc(200))), painted }.picture(&picture);
        let share = out.subject.and_then(|m| m.extent()).map_or(0.0, |e| e.share);
        assert!(share > 0.005 && share < 0.05, "only the stroke counts: {share}");
        let found = Finish { search: Some(Method::Instant), base: None, painted: Painted::default() }.picture(&picture);
        assert!(found.subject.is_some());
    }
}
