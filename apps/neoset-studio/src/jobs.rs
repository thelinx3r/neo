//! Work done away from the interface thread: the live preview, library thumbnails, NeoAgent,
//! and exports. The interface never waits on any of it; each worker keeps only the newest
//! request, so dragging a slider renders the latest value, not a queue of old ones.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use neoagent::{Agent, Proposal};
use neodag::{Graph, NodeId, Params};
use neofx::{Ctx, Image, Renderer};

/// Locks a mutex, carrying on with the data if a worker panicked while holding it.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A slot that holds the newest request, and a signal for the worker.
#[derive(Debug)]
struct Latest<T> {
    slot: Mutex<Option<T>>,
    ready: Condvar,
}

impl<T> Latest<T> {
    fn new() -> Self {
        Self { slot: Mutex::new(None), ready: Condvar::new() }
    }

    fn put(&self, v: T) {
        *lock(&self.slot) = Some(v);
        self.ready.notify_one();
    }

    fn take(&self) -> T {
        let mut slot = lock(&self.slot);
        loop {
            if let Some(v) = slot.take() {
                return v;
            }
            slot = self.ready.wait(slot).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// What to render for the preview.
#[derive(Clone, Debug)]
pub struct PreviewJob {
    pub graph: Arc<Graph>,
    pub node: NodeId,
    pub source: Arc<Image>,
    /// Preview pixels per length unit (see `neofx::look_scale`).
    pub scale: f32,
    /// Identifies the request, so a finished render can be matched to what is on screen.
    pub key: u64,
}

/// A finished preview.
#[derive(Debug)]
pub struct PreviewResult {
    pub key: u64,
    pub node: NodeId,
    pub image: Result<Arc<Image>, String>,
    pub took: Duration,
}

/// The live preview's renderer, on its own thread with a cache, so a change to a high node
/// re-renders only what changed below it.
#[derive(Debug)]
pub struct Previewer {
    jobs: Arc<Latest<PreviewJob>>,
    done: Arc<Mutex<Option<PreviewResult>>>,
    busy: Arc<AtomicBool>,
}

impl Previewer {
    pub fn new(ctx: &egui::Context) -> Self {
        let jobs = Arc::new(Latest::<PreviewJob>::new());
        let done = Arc::new(Mutex::new(None));
        let busy = Arc::new(AtomicBool::new(false));
        let (j, d, b, ctx) = (Arc::clone(&jobs), Arc::clone(&done), Arc::clone(&busy), ctx.clone());
        let spawned = thread::Builder::new().name("neoset-preview".into()).spawn(move || {
            let mut renderer = Renderer::new(768 << 20);
            loop {
                let job = j.take();
                b.store(true, Ordering::Release);
                let t = Instant::now();
                let rctx = Ctx::preview(&job.source, job.scale);
                let image = renderer.render(&job.graph, &job.node, &Params::default(), &job.source, &rctx).map_err(|e| e.to_string());
                *lock(&d) = Some(PreviewResult { key: job.key, node: job.node, image, took: t.elapsed() });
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

/// A thumbnail request: a node and the picture to show it on.
#[derive(Clone, Debug)]
pub struct ThumbJob {
    pub graph: Arc<Graph>,
    pub node: NodeId,
    /// What the finished thumbnail is filed under (the node's id for library rows).
    pub key: String,
    pub source: Arc<Image>,
    /// Thumbnail pixels per length unit (see `neofx::look_scale`).
    pub scale: f32,
    /// What the thumbnail shows (the node's structure and the source picture).
    pub hash: u64,
}

/// Small renders of library nodes, made one at a time in the background, newest requests first.
#[derive(Debug)]
pub struct Thumbnailer {
    queue: Arc<(Mutex<VecDeque<ThumbJob>>, Condvar)>,
    done: Arc<Mutex<Vec<(NodeId, u64, Image)>>>,
}

/// Requests kept waiting at most (older ones scrolled out of view long ago).
const THUMB_QUEUE: usize = 96;

impl Thumbnailer {
    pub fn new(ctx: &egui::Context) -> Self {
        let queue = Arc::new((Mutex::new(VecDeque::<ThumbJob>::new()), Condvar::new()));
        let done = Arc::new(Mutex::new(Vec::new()));
        let (q, d, ctx) = (Arc::clone(&queue), Arc::clone(&done), ctx.clone());
        let spawned = thread::Builder::new().name("neoset-thumbnails".into()).spawn(move || {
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
                if let Ok(img) = renderer.render(&job.graph, &job.node, &Params::default(), &job.source, &rctx) {
                    lock(&d).push((job.key, job.hash, (*img).clone()));
                    ctx.request_repaint();
                }
            }
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start the thumbnail thread: {e}");
        }
        Self { queue, done }
    }

    pub fn request(&self, job: ThumbJob) {
        let (m, cv) = &*self.queue;
        let mut q = lock(m);
        if let Some(i) = q.iter().position(|j| j.key == job.key) {
            q.remove(i);
        }
        q.push_back(job);
        while q.len() > THUMB_QUEUE {
            q.pop_front();
        }
        cv.notify_one();
    }

    pub fn take(&self) -> Vec<(NodeId, u64, Image)> {
        std::mem::take(&mut *lock(&self.done))
    }
}

/// What NeoAgent is asked.
#[derive(Clone, Debug)]
pub enum AgentAsk {
    Prompt(String),
    Reference(Arc<Image>),
}

#[derive(Clone, Debug)]
struct AgentJob {
    graph: Arc<Graph>,
    ask: AgentAsk,
    picture: Option<Arc<Image>>,
    key: u64,
}

/// How far NeoAgent is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentStatus {
    /// Library nodes measured so far, and in all.
    pub measured: usize,
    pub total: usize,
    pub thinking: bool,
}

/// An answer from NeoAgent.
#[derive(Debug)]
pub struct AgentAnswer {
    pub key: u64,
    pub graph: Arc<Graph>,
    pub proposals: Result<Vec<Proposal>, String>,
    pub took: Duration,
}

/// NeoAgent on its own thread: it measures the library once (and every changed node after), then
/// answers prompts and reference images.
#[derive(Debug)]
pub struct AgentWorker {
    jobs: Arc<Latest<Option<AgentJob>>>,
    status: Arc<Mutex<AgentStatus>>,
    done: Arc<Mutex<Option<AgentAnswer>>>,
}

impl AgentWorker {
    pub fn new(ctx: &egui::Context, graph: Arc<Graph>) -> Self {
        let jobs = Arc::new(Latest::<Option<AgentJob>>::new());
        let status = Arc::new(Mutex::new(AgentStatus::default()));
        let done = Arc::new(Mutex::new(None));
        let (j, s, d, ctx) = (Arc::clone(&jobs), Arc::clone(&status), Arc::clone(&done), ctx.clone());
        let spawned = thread::Builder::new().name("neoset-agent".into()).spawn(move || {
            let mut agent = Agent::new();
            measure(&mut agent, &graph, &s, &ctx);
            loop {
                let Some(job) = j.take() else { continue };
                lock(&s).thinking = true;
                ctx.request_repaint();
                measure(&mut agent, &job.graph, &s, &ctx);
                let t = Instant::now();
                let picture = job.picture.as_deref();
                let proposals = match &job.ask {
                    AgentAsk::Prompt(p) => agent.from_prompt(&job.graph, p, picture),
                    AgentAsk::Reference(r) => agent.from_reference(&job.graph, r, picture),
                }
                .map_err(|e| e.to_string());
                *lock(&d) = Some(AgentAnswer { key: job.key, graph: job.graph, proposals, took: t.elapsed() });
                lock(&s).thinking = false;
                ctx.request_repaint();
            }
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start NeoAgent: {e}");
        }
        Self { jobs, status, done }
    }

    pub fn ask(&self, graph: Arc<Graph>, ask: AgentAsk, picture: Option<Arc<Image>>, key: u64) {
        lock(&self.status).thinking = true;
        self.jobs.put(Some(AgentJob { graph, ask, picture, key }));
    }

    pub fn status(&self) -> AgentStatus {
        lock(&self.status).clone()
    }

    pub fn take(&self) -> Option<AgentAnswer> {
        lock(&self.done).take()
    }
}

/// Measures what is new in the library, a few nodes at a time, reporting progress.
fn measure(agent: &mut Agent, g: &Graph, status: &Mutex<AgentStatus>, ctx: &egui::Context) {
    agent.library.sync(g);
    let total = agent.library.pending();
    {
        let mut s = lock(status);
        s.total = total;
        s.measured = 0;
    }
    loop {
        match agent.prepare_some(g, 6) {
            Ok(left) => {
                lock(status).measured = total.saturating_sub(left);
                ctx.request_repaint();
                if left == 0 {
                    break;
                }
            }
            Err(e) => {
                eprintln!("neoset: NeoAgent could not measure the library: {e}");
                break;
            }
        }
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
