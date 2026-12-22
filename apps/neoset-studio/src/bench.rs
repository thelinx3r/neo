//! Work a single view needs done in the background: trying variations, making the pictures of a
//! film. Each view that needs one has a bench of its own. Only the newest request matters (a new
//! one stops the one before it), and results arrive one by one, as they are made.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::thread;

use eframe::egui;

/// Runs `work` on processors of the background's own. Rendering spreads over every processor it is
/// given, and one that is asked for while others are at it waits for its turn: without this, the
/// picture a person is dragging a slider for would stand in line behind the small ones.
pub fn background<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let n = thread::available_parallelism().map_or(1, std::num::NonZero::get).saturating_sub(1).max(1);
        rayon::ThreadPoolBuilder::new().num_threads(n).thread_name(|i| format!("neoset-background-{i}")).build().ok()
    });
    match pool {
        Some(p) => p.install(work),
        None => work(),
    }
}

/// Hands results of `R` back to the view, and says when to stop.
#[derive(Debug)]
pub struct Tray<R> {
    out: Sender<R>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
}

impl<R> Tray<R> {
    pub fn put(&self, r: R) {
        // A view that is gone needs no results.
        if self.out.send(r).is_ok() {
            self.ctx.request_repaint();
        }
    }

    /// Set once a newer request makes this one pointless.
    pub fn stop(&self) -> &AtomicBool {
        &self.stop
    }
}

impl<R> Clone for Tray<R> {
    fn clone(&self) -> Self {
        Self { out: self.out.clone(), stop: Arc::clone(&self.stop), ctx: self.ctx.clone() }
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
                background(|| work(job, tray));
                left.fetch_sub(taken, Ordering::AcqRel);
                tray.ctx.request_repaint();
            }
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start the thread {name}: {e}");
        }
        Self { jobs, done: None, stop: Arc::new(AtomicBool::new(false)), open, ctx: ctx.clone() }
    }

    /// Asks for `job`. Whatever was asked before is dropped.
    pub fn ask(&mut self, job: J) {
        self.stop.store(true, Ordering::Release);
        self.stop = Arc::new(AtomicBool::new(false));
        let (out, done) = mpsc::channel();
        self.done = Some(done);
        self.open.fetch_add(1, Ordering::AcqRel);
        let tray = Tray { out, stop: Arc::clone(&self.stop), ctx: self.ctx.clone() };
        if self.jobs.send(Job { job, tray }).is_err() {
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
}

impl<J, R> Drop for Bench<J, R> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
        while b.is_busy() {
            thread::sleep(Duration::from_millis(5));
        }
        let got = b.take();
        assert_eq!(got.len(), 200);
        assert!(got.iter().all(|r| *r >= 2000));
    }
}
