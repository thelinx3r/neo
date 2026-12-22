//! Work done away from the interface thread: the picture, the small pictures, how much each block
//! changes, and exports. The interface never waits on any of it; the renderer keeps only the
//! newest request, so dragging a slider renders the latest value, not a queue of old ones.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use neodag::project::{self, OUT};
use neodag::{Graph, NodeId, Params};
use neofx::{Ctx, Image, RenderError, Renderer};

use crate::bench::background;
use crate::panels::{Path, ThumbKey};

/// Locks a mutex, carrying on with the data if a worker panicked while holding it.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A slot that holds the newest request, and a signal for the worker.
#[derive(Debug)]
struct Latest<T> {
    slot: Mutex<Option<T>>,
    ready: Condvar,
    /// Set while a request waits that is newer than the one worked on.
    newer: Arc<AtomicBool>,
}

impl<T> Latest<T> {
    fn new() -> Self {
        Self { slot: Mutex::new(None), ready: Condvar::new(), newer: Arc::new(AtomicBool::new(false)) }
    }

    fn put(&self, v: T) {
        let mut slot = lock(&self.slot);
        *slot = Some(v);
        self.newer.store(true, Ordering::Release);
        self.ready.notify_one();
    }

    fn take(&self) -> T {
        let mut slot = lock(&self.slot);
        loop {
            if let Some(v) = slot.take() {
                self.newer.store(false, Ordering::Release);
                return v;
            }
            slot = self.ready.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// What to render for the picture.
#[derive(Clone, Debug)]
pub struct PreviewJob {
    pub graph: Arc<Graph>,
    pub node: NodeId,
    pub source: Arc<Image>,
    /// Preview pixels per length unit (see `neofx::look_scale`).
    pub scale: f32,
    /// The look without one block: the picture then shows what that block changes, lit up.
    pub without: Option<Arc<Graph>>,
    /// Identifies the request, so a finished render can be matched to what is on screen.
    pub key: u64,
}

/// A finished picture.
#[derive(Debug)]
pub struct PreviewResult {
    pub key: u64,
    pub image: Result<Arc<Image>, String>,
    pub took: Duration,
    /// A small picture to look at while the real one is made, which follows.
    pub draft: bool,
}

/// A picture that takes longer than this is shown small first: beyond it, a picture no longer
/// feels attached to the slider that changes it.
const AT_ONCE: Duration = Duration::from_millis(140);
/// Long side of the smallest draft, in pixels.
const DRAFT_SIDE: usize = 300;

/// The long side of a draft that is ready in about [`AT_ONCE`], for a picture `long` pixels wide
/// that takes `took`. None if the picture itself is quick enough, or a draft would hardly be
/// quicker.
fn draft_side(long: usize, took: Duration) -> Option<usize> {
    if took <= AT_ONCE {
        return None;
    }
    let side = long as f64 * (AT_ONCE.as_secs_f64() / took.as_secs_f64()).sqrt();
    // In a few fixed steps, so that one slider's drafts share a size and what is kept of it.
    let side = [DRAFT_SIDE, 400, 540, 720, 960, 1280].into_iter().rev().find(|s| *s as f64 <= side).unwrap_or(DRAFT_SIDE);
    (side * 3 <= long * 2).then_some(side)
}

/// When to leave a picture that is being made.
#[derive(Clone, Copy, Debug)]
enum Patience {
    /// At this moment, to make a draft first.
    Until(Instant),
    /// Once a newer one is asked for.
    WhileWanted,
}

/// Makes the small pictures shown while the real one is made.
#[derive(Debug)]
struct Drafts {
    renderer: Renderer,
    /// The small copy of the picture they are made from, its size and what it is a copy of.
    source: Option<(u64, usize, Arc<Image>)>,
}

impl Drafts {
    /// A draft of what `job` asks for, if the picture itself, which takes `takes`, is worth one.
    fn make(&mut self, job: &PreviewJob, takes: Duration) -> Option<Arc<Image>> {
        let side = draft_side(job.source.width.max(job.source.height), takes)?;
        let source = match &self.source {
            Some((fp, s, img)) if *fp == job.source.fp && *s == side => Arc::clone(img),
            _ => Arc::new(job.source.downscale(side)),
        };
        self.source = Some((job.source.fp, side, Arc::clone(&source)));
        let scale = job.scale * source.width as f32 / job.source.width.max(1) as f32;
        picture_of(&mut self.renderer, job, &source, scale).ok()
    }
}

/// Renders what a job asks for from `source`, a copy of the job's picture.
fn picture_of(renderer: &mut Renderer, job: &PreviewJob, source: &Arc<Image>, scale: f32) -> Result<Arc<Image>, RenderError> {
    let ctx = Ctx::preview(source, scale);
    let mut render = |g: &Graph| renderer.render_safely(g, &job.node, &Params::default(), source, &ctx);
    let with = render(&job.graph)?;
    Ok(match &job.without {
        None => with,
        Some(without) => Arc::new(lit(&with, &*render(without)?)),
    })
}

/// The picture's renderer, on its own thread with a cache, so a change renders only what comes
/// after it.
#[derive(Debug)]
pub struct Previewer {
    jobs: Arc<Latest<PreviewJob>>,
    done: Arc<Mutex<Option<PreviewResult>>>,
    busy: Arc<AtomicBool>,
}

impl Previewer {
    /// `cache` is how many bytes of intermediate pictures it may keep.
    pub fn new(ctx: &egui::Context, cache: usize) -> Self {
        let jobs = Arc::new(Latest::<PreviewJob>::new());
        let done = Arc::new(Mutex::new(None));
        let busy = Arc::new(AtomicBool::new(false));
        let (j, d, b, ctx) = (Arc::clone(&jobs), Arc::clone(&done), Arc::clone(&busy), ctx.clone());
        let spawned = thread::Builder::new().name("neoset-preview".into()).spawn(move || {
            let patience = Arc::new(Mutex::new(Patience::Until(Instant::now())));
            let (p, newer) = (Arc::clone(&patience), Arc::clone(&j.newer));
            let mut renderer = Renderer::new(cache).stopped_by(move || match *lock(&p) {
                Patience::Until(t) => Instant::now() > t,
                Patience::WhileWanted => newer.load(Ordering::Acquire),
            });
            let mut drafts = Drafts { renderer: Renderer::new(cache / 8), source: None };
            // How long the picture takes at the moment.
            let mut takes = Duration::ZERO;
            loop {
                let job = j.take();
                b.store(true, Ordering::Release);
                let put = |image: Result<Arc<Image>, String>, took, draft| {
                    *lock(&d) = Some(PreviewResult { key: job.key, image, took, draft });
                    ctx.request_repaint();
                };
                let mut draft = |takes| {
                    let t = Instant::now();
                    if let Some(img) = drafts.make(&job, takes) {
                        put(Ok(img), t.elapsed(), true);
                    }
                };
                // A draft is always finished, so there is something new to see however fast the
                // requests come. After it, a newer request ends the work on this one.
                let slow = takes > AT_ONCE;
                if slow {
                    draft(takes);
                }
                *lock(&patience) = if slow { Patience::WhileWanted } else { Patience::Until(Instant::now() + AT_ONCE) };
                let t = Instant::now();
                let mut image = picture_of(&mut renderer, &job, &job.source, job.scale);
                if !slow && matches!(image, Err(RenderError::Stopped)) {
                    // It takes longer than the last one did: a draft now, and on from here.
                    draft(AT_ONCE * 10);
                    *lock(&patience) = Patience::WhileWanted;
                    image = picture_of(&mut renderer, &job, &job.source, job.scale);
                }
                match image {
                    Err(RenderError::Stopped) => takes = takes.max(t.elapsed()),
                    image => {
                        takes = t.elapsed();
                        put(image.map_err(|e| e.to_string()), takes, false);
                    }
                }
                b.store(false, Ordering::Release);
                ctx.request_repaint();
            }
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start the preview thread: {e}");
        }
        Self { jobs, done, busy }
    }

    pub fn request(&self, job: PreviewJob) {
        self.busy.store(true, Ordering::Release);
        self.jobs.put(job);
    }

    pub fn take(&self) -> Option<PreviewResult> {
        lock(&self.done).take()
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }
}

/// How far apart two colours look, 0 to 1.
fn apart(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let [r, g, b] = [0, 1, 2].map(|i| (a[i] - b[i]).abs());
    // The largest channel counts most: a change of hue at the same brightness is still a change.
    (0.6 * r.max(g).max(b) + 0.4 * (r + g + b) / 3.0).min(1.0)
}

/// `with` where it differs from `without`; the rest dark and grey.
fn lit(with: &Image, without: &Image) -> Image {
    if with.width != without.width || with.height != without.height {
        return with.clone();
    }
    let data = with
        .data
        .iter()
        .zip(&without.data)
        .map(|(a, b)| {
            let k = ((apart(a, b) - 0.012) / 0.09).clamp(0.0, 1.0);
            let k = k * k * (3.0 - 2.0 * k);
            let grey = (0.2126 * a[0] + 0.7152 * a[1] + 0.0722 * a[2]) * 0.22 + 0.015;
            [grey + (a[0] - grey) * k, grey + (a[1] - grey) * k, grey + (a[2] - grey) * k, a[3]]
        })
        .collect();
    with.with_data(data)
}

/// How much of the picture differs between two renders, 0 (nothing) to 1 (everything, fully).
pub fn difference(a: &Image, b: &Image) -> f32 {
    if a.data.len() != b.data.len() || a.data.is_empty() {
        return 0.0;
    }
    a.data.iter().zip(&b.data).map(|(a, b)| f64::from(apart(a, b))).sum::<f64>() as f32 / a.data.len() as f32
}

/// A request for a small picture.
#[derive(Clone, Debug)]
pub struct ThumbJob {
    pub graph: Arc<Graph>,
    pub node: NodeId,
    /// What the finished picture is filed under.
    pub key: ThumbKey,
    pub source: Arc<Image>,
    /// Thumbnail pixels per length unit (see `neofx::look_scale`).
    pub scale: f32,
    /// What the picture shows (the node's structure and the source picture).
    pub hash: u64,
}

/// A finished small picture.
#[derive(Debug)]
pub struct Thumb {
    pub key: ThumbKey,
    pub hash: u64,
    /// `None` when it could not be rendered.
    pub image: Option<Image>,
}

/// Small pictures, made in the background, newest requests first.
#[derive(Debug)]
pub struct Thumbnailer {
    queue: Arc<(Mutex<VecDeque<ThumbJob>>, Condvar)>,
    done: Arc<Mutex<Vec<Thumb>>>,
}

/// Requests kept waiting at most (older ones scrolled out of view long ago).
const THUMB_QUEUE: usize = 128;

impl Thumbnailer {
    pub fn new(ctx: &egui::Context) -> Self {
        let queue = Arc::new((Mutex::new(VecDeque::<ThumbJob>::new()), Condvar::new()));
        let done = Arc::new(Mutex::new(Vec::new()));
        let workers = thread::available_parallelism().map_or(1, |n| (n.get() / 4).clamp(1, 3));
        for i in 0..workers {
            let (q, d, ctx) = (Arc::clone(&queue), Arc::clone(&done), ctx.clone());
            let spawned = thread::Builder::new().name(format!("neoset-thumbnails-{i}")).spawn(move || {
                let mut renderer = Renderer::new(96 << 20);
                loop {
                    let job = {
                        let (m, cv) = &*q;
                        let mut queue = lock(m);
                        loop {
                            if let Some(j) = queue.pop_back() {
                                break j;
                            }
                            queue = cv.wait(queue).unwrap_or_else(PoisonError::into_inner);
                        }
                    };
                    let rctx = Ctx::preview(&job.source, job.scale);
                    let image = background(|| renderer.render_safely(&job.graph, &job.node, &Params::default(), &job.source, &rctx))
                        .ok()
                        .map(|i| (*i).clone());
                    lock(&d).push(Thumb { key: job.key, hash: job.hash, image });
                    ctx.request_repaint();
                }
            });
            if let Err(e) = spawned {
                eprintln!("neoset: could not start a thumbnail thread: {e}");
            }
        }
        Self { queue, done }
    }

    /// Asks for a picture; returns the requests given up to make room for it.
    pub fn request(&self, job: ThumbJob) -> Vec<ThumbKey> {
        let (m, cv) = &*self.queue;
        let mut q = lock(m);
        if let Some(i) = q.iter().position(|j| j.key == job.key) {
            q.remove(i);
        }
        q.push_back(job);
        let mut dropped = Vec::new();
        while q.len() > THUMB_QUEUE {
            dropped.extend(q.pop_front().map(|j| j.key));
        }
        cv.notify_one();
        dropped
    }

    pub fn take(&self) -> Vec<Thumb> {
        std::mem::take(&mut *lock(&self.done))
    }
}

/// A request to measure how much each block changes the picture.
#[derive(Clone, Debug)]
pub struct MeterJob {
    pub look: Arc<Graph>,
    pub blocks: Vec<Path>,
    pub source: Arc<Image>,
    pub scale: f32,
    pub key: u64,
}

/// Measures what every block of the look contributes: how far the picture without it is from the
/// picture with it, as a share of all the look does.
#[derive(Debug)]
pub struct Meter {
    jobs: Arc<Latest<MeterJob>>,
    newest: Arc<AtomicU64>,
    done: Arc<Mutex<Vec<(u64, Path, f32)>>>,
    busy: Arc<AtomicBool>,
}

impl Meter {
    pub fn new(ctx: &egui::Context) -> Self {
        let jobs = Arc::new(Latest::<MeterJob>::new());
        let newest = Arc::new(AtomicU64::new(0));
        let done = Arc::new(Mutex::new(Vec::new()));
        let busy = Arc::new(AtomicBool::new(false));
        let (j, n, d, b, ctx) = (Arc::clone(&jobs), Arc::clone(&newest), Arc::clone(&done), Arc::clone(&busy), ctx.clone());
        let spawned = thread::Builder::new().name("neoset-meter".into()).spawn(move || {
            let mut renderer = Renderer::new(64 << 20);
            loop {
                let job = j.take();
                let rctx = Ctx::preview(&job.source, job.scale);
                let mut render = |g: &Graph| background(|| renderer.render_safely(g, OUT, &Params::default(), &job.source, &rctx)).ok();
                if let Some(whole) = render(&job.look) {
                    // Against what the look as a whole does to the picture.
                    let all = difference(&whole, &job.source).max(0.004);
                    for path in job.blocks {
                        // A newer look makes the rest of this one pointless.
                        if n.load(Ordering::Acquire) != job.key {
                            break;
                        }
                        let Some(without) = render(&project::toggled(&job.look, &path)) else { continue };
                        lock(&d).push((job.key, path, (difference(&whole, &without) / all).min(1.0)));
                        ctx.request_repaint();
                    }
                }
                if n.load(Ordering::Acquire) == job.key {
                    b.store(false, Ordering::Release);
                }
                ctx.request_repaint();
            }
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start the measuring thread: {e}");
        }
        Self { jobs, newest, done, busy }
    }

    pub fn request(&self, job: MeterJob) {
        self.busy.store(true, Ordering::Release);
        self.newest.store(job.key, Ordering::Release);
        self.jobs.put(job);
    }

    /// Finished measurements: the request, the block, and how much it changes.
    pub fn take(&self) -> Vec<(u64, Path, f32)> {
        std::mem::take(&mut *lock(&self.done))
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }
}

/// A one-off job (an export): its label while it runs, then its outcome.
#[derive(Debug)]
pub struct Task {
    pub label: String,
    result: Arc<Mutex<Option<Result<String, String>>>>,
}

impl Task {
    /// Runs `work` on a new thread; its `Ok` text or `Err` text is shown when it ends.
    pub fn spawn(ctx: &egui::Context, label: String, work: impl FnOnce() -> Result<String, String> + Send + 'static) -> Self {
        let result = Arc::new(Mutex::new(None));
        let (r, ctx) = (Arc::clone(&result), ctx.clone());
        let spawned = thread::Builder::new().name("neoset-task".into()).spawn(move || {
            let out = work();
            *lock(&r) = Some(out);
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            *lock(&result) = Some(Err(e.to_string()));
        }
        Self { label, result }
    }

    /// The outcome, once.
    pub fn poll(&self) -> Option<Result<String, String>> {
        lock(&self.result).take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_block_changes_is_lit_and_the_rest_is_dark() {
        let before = Image::filled(4, 1, [0.5, 0.5, 0.5, 1.0]);
        let mut data = before.data.clone();
        data[2] = [0.9, 0.2, 0.2, 1.0];
        let after = before.with_data(data);
        let out = lit(&after, &before);
        assert_eq!(out.data[2], after.data[2], "a changed spot shows as it is");
        assert!(out.data[0][0] < 0.2, "an unchanged one goes dark");
        assert!(difference(&after, &before) > 0.05 && difference(&before, &before) == 0.0);
    }

    #[test]
    fn a_draft_is_made_only_when_it_is_worth_it() {
        assert_eq!(draft_side(960, AT_ONCE), None, "a quick picture needs none");
        let slow = draft_side(960, AT_ONCE * 4).expect("a slow one does");
        let slower = draft_side(960, AT_ONCE * 30).expect("a slower one too");
        assert!(slower <= slow && slow < 960, "the slower the picture, the smaller its draft: {slower} and {slow}");
        assert_eq!(draft_side(320, AT_ONCE * 30), None, "a draft of a small picture would take as long");
    }

    #[test]
    fn a_slow_picture_shows_a_draft_first_and_always_arrives() {
        let ctx = egui::Context::default();
        let renderer = Previewer::new(&ctx, 256 << 20);
        let (graph, node) = (Arc::new(neodag::stock::graph().expect("the stock library")), "l.watercolour_journal".to_owned());
        let picture = |v: f32| {
            let data = (0..1800 * 1200).map(|i| [(i % 97) as f32 / 97.0, (i % 1800) as f32 / 1800.0, v, 1.0]).collect();
            Arc::new(Image::from_pixels(1800, 1200, data))
        };
        let ask = |key, v| {
            let (graph, node) = (Arc::clone(&graph), node.clone());
            renderer.request(PreviewJob { graph, node, source: picture(v), scale: 1.8, without: None, key });
        };
        let mut seen = Vec::new();
        let mut wait_for = |key| {
            let t = Instant::now();
            loop {
                assert!(t.elapsed() < Duration::from_secs(120), "nothing came: {seen:?}");
                if let Some(r) = renderer.take() {
                    seen.push((r.key, r.draft, r.image.expect("it renders").width));
                    if r.key == key && !r.draft {
                        return seen.clone();
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
        };
        ask(1, 0.2);
        let first = wait_for(1);
        assert!(first.iter().any(|(_, draft, w)| *draft && *w < 1800), "a draft first: {first:?}");
        assert_eq!(first.last(), Some(&(1, false, 1800)));
        // Two in a row, as while a slider moves: the last one arrives in full.
        ask(2, 0.4);
        ask(3, 0.6);
        assert_eq!(wait_for(3).last(), Some(&(3, false, 1800)));
    }
}
