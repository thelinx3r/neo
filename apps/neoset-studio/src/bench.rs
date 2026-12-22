//! Work a single view needs done in the background: trying variations, making the pictures of a
//! film. Each view that needs one has a bench of its own. Only the newest request matters (a new
//! one stops the one before it), and results arrive one by one, as they are made.
//!
//! Whoever waits is never left in the dark: a request says how far it is, when it last gave a sign
//! of life, and whether it ended in a crash.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

/// Without any sign of life for this long, a request is taken for stuck.
const PATIENCE: Duration = Duration::from_secs(20);

/// The processors of the background, once something was asked of them.
static POOL: Mutex<Option<Arc<rayon::ThreadPool>>> = Mutex::new(None);

fn pool() -> Option<Arc<rayon::ThreadPool>> {
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    if pool.is_none() {
        let n = thread::available_parallelism().map_or(1, std::num::NonZero::get).saturating_sub(1).max(1);
        let made = rayon::ThreadPoolBuilder::new().num_threads(n).thread_name(|i| format!("neoset-background-{i}")).build();
        *pool = made.ok().map(Arc::new);
    }
    pool.clone()
}

/// Runs `work` on processors of the background's own. Rendering spreads over every processor it is
/// given, and one that is asked for while others are at it waits for its turn: without this, the
/// picture a person is dragging a slider for would stand in line behind the small ones.
pub fn background<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    match pool() {
        Some(p) => p.install(work),
        None => work(),
    }
}

/// Runs `work` in the [`background`]. `None` if it crashed: the thread that asked goes on with what
/// comes next, instead of leaving everything after it undone.
pub fn guarded<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    catch_unwind(AssertUnwindSafe(|| background(work))).ok()
}

/// All of a request, as [`Pulse::share`] counts it.
const WHOLE: f32 = 10_000.0;

/// How a request is getting on.
#[derive(Debug)]
struct Pulse {
    /// The share done, in parts of [`WHOLE`].
    share: AtomicU32,
    /// The last sign of life.
    last: Mutex<Instant>,
    broke: AtomicBool,
}

impl Pulse {
    fn new() -> Arc<Self> {
        Arc::new(Self { share: AtomicU32::new(0), last: Mutex::new(Instant::now()), broke: AtomicBool::new(false) })
    }

    fn beat(&self) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }
}

/// Hands results of `R` back to the view, and says when to stop.
#[derive(Debug)]
pub struct Tray<R> {
    out: Sender<R>,
    stop: Arc<AtomicBool>,
    pulse: Arc<Pulse>,
    ctx: egui::Context,
}

impl<R> Tray<R> {
    pub fn put(&self, r: R) {
        self.pulse.beat();
        // A view that is gone needs no results.
        if self.out.send(r).is_ok() {
            self.ctx.request_repaint();
        }
    }

    /// Says how much is done, `0..=1`.
    pub fn tell(&self, share: f32) {
        self.pulse.beat();
        // Parts are done on several threads: a late word from one of them is no step back.
        let share = (share.clamp(0.0, 1.0) * WHOLE) as u32;
        if self.pulse.share.fetch_max(share, Ordering::Relaxed) < share {
            self.ctx.request_repaint();
        }
    }

    /// Set once a newer request makes this one pointless.
    pub fn stop(&self) -> &AtomicBool {
        &self.stop
    }
}

struct Job<J, R> {
    job: J,
    tray: Tray<R>,
}

/// A worker for jobs of `J` that makes results of `R`.
pub struct Bench<J, R> {
    jobs: Sender<Job<J, R>>,
    /// The results of the newest request only: each request has a channel of its own.
    done: Option<Receiver<R>>,
    stop: Arc<AtomicBool>,
    pulse: Arc<Pulse>,
    /// Requests not finished yet.
    open: Arc<AtomicUsize>,
    ctx: egui::Context,
}

impl<J, R> std::fmt::Debug for Bench<J, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bench").field("open", &self.open).finish_non_exhaustive()
    }
}

impl<J: Send + 'static, R: Send + 'static> Bench<J, R> {
    /// Starts a worker thread called `name` that does `work` for every request.
    pub fn new(ctx: &egui::Context, name: &str, mut work: impl FnMut(J, &Tray<R>) + Send + 'static) -> Self {
        let (jobs, inbox) = mpsc::channel::<Job<J, R>>();
        let open = Arc::new(AtomicUsize::new(0));
        let left = Arc::clone(&open);
        let spawned = thread::Builder::new().name(name.to_owned()).spawn(move || {
            while let Ok(mut next) = inbox.recv() {
                let mut taken = 1;
                while let Ok(newer) = inbox.try_recv() {
                    next = newer;
                    taken += 1;
                }
                let (job, tray) = (next.job, &next.tray);
                if guarded(|| work(job, tray)).is_none() {
                    tray.pulse.broke.store(true, Ordering::Release);
                }
                left.fetch_sub(taken, Ordering::AcqRel);
                tray.ctx.request_repaint();
            }
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start the thread {name}: {e}");
        }
        Self { jobs, done: None, stop: Arc::new(AtomicBool::new(false)), pulse: Pulse::new(), open, ctx: ctx.clone() }
    }

    /// Asks for `job`. Whatever was asked before is dropped.
    pub fn ask(&mut self, job: J) {
        self.stop.store(true, Ordering::Release);
        self.stop = Arc::new(AtomicBool::new(false));
        self.pulse = Pulse::new();
        let (out, done) = mpsc::channel();
        self.done = Some(done);
        self.open.fetch_add(1, Ordering::AcqRel);
        let tray = Tray { out, stop: Arc::clone(&self.stop), pulse: Arc::clone(&self.pulse), ctx: self.ctx.clone() };
        if self.jobs.send(Job { job, tray }).is_err() {
            self.pulse.broke.store(true, Ordering::Release);
            self.open.store(0, Ordering::Release);
        }
    }

    /// The results that arrived since the last call.
    pub fn take(&self) -> Vec<R> {
        self.done.iter().flat_map(Receiver::try_iter).collect()
    }

    pub fn is_busy(&self) -> bool {
        self.open.load(Ordering::Acquire) > 0
    }

    /// How much of the newest request is done, `0..=1`, if it says so.
    pub fn share(&self) -> f32 {
        self.pulse.share.load(Ordering::Relaxed) as f32 / WHOLE
    }

    /// The newest request crashed: nothing more will come of it.
    pub fn broke(&self) -> bool {
        self.pulse.broke.load(Ordering::Acquire)
    }

    /// The newest request has been silent for so long that something must be wrong.
    pub fn is_stuck(&self) -> bool {
        self.silence() > PATIENCE
    }

    /// How long ago the newest request last gave a sign of life. Nothing while there is none.
    fn silence(&self) -> Duration {
        if !self.is_busy() {
            return Duration::ZERO;
        }
        self.pulse.last.lock().unwrap_or_else(PoisonError::into_inner).elapsed()
    }

    /// Gives up on whatever is going on, stuck or not, for a new worker on new processors.
    pub fn abandon(self) {
        *POOL.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl<J, R> Drop for Bench<J, R> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Waits until `b` is done, or gives up.
    fn finish<J: Send + 'static, R: Send + 'static>(b: &Bench<J, R>) {
        let until = Instant::now() + Duration::from_secs(20);
        while b.is_busy() {
            assert!(Instant::now() < until, "it never ends");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_crash_is_told_and_the_next_request_is_answered() {
        let ctx = egui::Context::default();
        let mut b = Bench::new(&ctx, "test", |job: u32, tray: &Tray<u32>| {
            assert_ne!(job, 1, "a crash on purpose");
            tray.put(job);
        });
        b.ask(1);
        finish(&b);
        assert!(b.broke() && b.take().is_empty());
        b.ask(2);
        assert!(!b.broke());
        finish(&b);
        assert!(!b.broke() && b.take() == [2]);
    }

    #[test]
    fn a_stuck_worker_is_noticed_and_can_be_replaced() {
        let ctx = egui::Context::default();
        let make = || {
            Bench::new(&ctx, "test", |job: u32, tray: &Tray<u32>| {
                tray.tell(0.5);
                tray.tell(0.25);
                if job == 1 {
                    // Every processor of the background is taken.
                    rayon::broadcast(|_| thread::sleep(Duration::from_secs(4)));
                }
                tray.put(job);
            })
        };
        let mut b = make();
        b.ask(1);
        thread::sleep(Duration::from_millis(300));
        assert!(b.is_busy() && b.silence() > Duration::from_millis(100));
        assert_eq!(b.share(), 0.5, "it never goes back");
        b.abandon();
        let mut b = make();
        let asked = Instant::now();
        b.ask(2);
        finish(&b);
        assert!(asked.elapsed() < Duration::from_secs(2), "it waited for the stuck one");
        assert_eq!(b.take(), [2]);
        assert_eq!(b.silence(), Duration::ZERO);
    }

    #[test]
    fn only_the_newest_request_is_answered() {
        let ctx = egui::Context::default();
        let mut b = Bench::new(&ctx, "test", |job: u32, tray: &Tray<u32>| {
            for i in 0..200 {
                if tray.stop().load(Ordering::Acquire) {
                    return;
                }
                tray.put(job * 1000 + i);
                thread::sleep(Duration::from_millis(1));
            }
        });
        b.ask(1);
        thread::sleep(Duration::from_millis(20));
        assert!(b.is_busy() && b.take().iter().all(|r| *r < 2000));
        b.ask(2);
        finish(&b);
        let got = b.take();
        assert_eq!(got.len(), 200);
        assert!(got.iter().all(|r| *r >= 2000));
    }
}
