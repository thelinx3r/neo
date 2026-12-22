//! NeoAgent on a thread of its own, for an app that must never wait for it.
//!
//! The app sends requests and, whenever it is woken, takes what has come of them.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use neodag::project::{self, LOOK, OUT};
use neodag::{EdgeId, Graph, Params};
use neofx::{Ctx, Image, Renderer};

use crate::connect::{Connection, Offer, keys};
use crate::model::{Failure, Model};
use crate::session::{Event, Outcome, Request, Session};

/// Longest side of the pictures in which a look is built up.
const REVEAL_SIDE: usize = 1000;

/// Something that happened.
#[derive(Debug)]
pub enum Note {
    /// The models a connection's key can use, and whether the key is kept for next time.
    Offers(Result<(Vec<Offer>, bool), Failure>),
    /// A connection is ready, or why it is not. `None`: there is no key for it.
    Ready(Option<Failure>),
    /// The key kept for this connection could not be read.
    NoKey,
    /// What is going on with the request under this number.
    Event(u64, Event),
    /// The request under this number is done.
    Done(u64, Result<Box<Outcome>, Failure>),
    /// The photo after another block of a look being built up, and the block.
    Frame(u64, Vec<EdgeId>, Arc<Image>),
    /// A look is built up.
    Built(u64),
}

enum Job {
    Check { to: Connection, keep: bool },
    Open(Connection),
    Use(Box<dyn Model>),
    Ask(u64, Box<Request>),
    Build(u64, Arc<Graph>, Arc<Image>),
    Forget,
    Close,
}

/// NeoAgent's thread. It ends with this.
pub struct Agent {
    jobs: Sender<Job>,
    notes: Arc<Mutex<VecDeque<Note>>>,
    /// Set to give up on whatever is going on.
    stop: Arc<AtomicBool>,
    busy: Arc<AtomicUsize>,
    asked: u64,
}

impl std::fmt::Debug for Agent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agent").field("busy", &self.is_busy()).finish_non_exhaustive()
    }
}

struct Worker {
    notes: Arc<Mutex<VecDeque<Note>>>,
    stop: Arc<AtomicBool>,
    wake: Box<dyn Fn() + Send>,
    model: Option<Box<dyn Model>>,
    session: Session,
    renderer: Renderer,
}

impl Worker {
    fn note(&self, n: Note) {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner).push_back(n);
        (self.wake)();
    }

    fn work(&mut self, job: Job) {
        match job {
            Job::Check { mut to, keep } => {
                if to.key.is_empty() {
                    match keys::load(to.provider) {
                        Some(k) => to.key = k,
                        None => return self.note(Note::NoKey),
                    }
                }
                let stop = Arc::clone(&self.stop);
                let offers = to.offers(&mut |_| !stop.load(Ordering::Acquire));
                let kept = offers.is_ok() && (!keep || keys::save(to.provider, &to.key));
                self.note(Note::Offers(offers.map(|o| (o, kept))));
            }
            Job::Open(mut c) => {
                if c.key.is_empty() {
                    match keys::load(c.provider) {
                        Some(k) => c.key = k,
                        None => return self.note(Note::NoKey),
                    }
                }
                self.session.forget();
                let failed = match c.open() {
                    Ok(m) => {
                        self.model = Some(m);
                        None
                    }
                    Err(e) => Some(e),
                };
                self.note(Note::Ready(failed));
            }
            Job::Use(m) => {
                self.session.forget();
                self.model = Some(m);
                self.note(Note::Ready(None));
            }
            Job::Ask(id, r) => {
                let Some(mut model) = self.model.take() else { return self.note(Note::Done(id, Err(Failure::BadKey))) };
                let stop = Arc::clone(&self.stop);
                let mut session = std::mem::take(&mut self.session);
                let done = session.ask(model.as_mut(), &r, &stop, &mut |e| self.note(Note::Event(id, e)));
                self.session = session;
                self.model = Some(model);
                self.note(Note::Done(id, done.map(Box::new)));
            }
            Job::Build(id, graph, photo) => {
                let small = Arc::new(photo.downscale(REVEAL_SIDE));
                let ctx = Ctx::look(&small);
                let blocks: Vec<EdgeId> =
                    graph.node(LOOK).map(|n| n.inputs().iter().filter(|e| e.enabled).map(|e| e.id).collect()).unwrap_or_default();
                for b in blocks {
                    if self.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let so_far = project::until(&graph, &[b]);
                    if let Ok(img) = self.renderer.render(&so_far, OUT, &Params::default(), &small, &ctx) {
                        self.note(Note::Frame(id, vec![b], img));
                    }
                }
                self.renderer.clear();
                self.note(Note::Built(id));
            }
            Job::Forget => self.session.forget(),
            Job::Close => {
                self.model = None;
                self.session.forget();
            }
        }
    }
}

impl Agent {
    /// Starts the thread; `wake` is called whenever there is something to [`Agent::take`].
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (jobs, inbox) = channel::<Job>();
        let (notes, stop, busy) = (Arc::default(), Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let mut w = Worker {
            notes: Arc::clone(&notes),
            stop: Arc::clone(&stop),
            wake: Box::new(wake),
            model: None,
            session: Session::default(),
            renderer: Renderer::new(192 << 20),
        };
        let b = Arc::clone(&busy);
        let spawned = thread::Builder::new().name("neoagent".into()).spawn(move || {
            while let Ok(job) = inbox.recv() {
                w.work(job);
                b.fetch_sub(1, Ordering::AcqRel);
                (w.wake)();
            }
        });
        if let Err(e) = spawned {
            eprintln!("neoset: could not start NeoAgent's thread: {e}");
        }
        Self { jobs, notes, stop, busy, asked: 0 }
    }

    fn send(&self, job: Job) {
        self.busy.fetch_add(1, Ordering::AcqRel);
        if self.jobs.send(job).is_err() {
            self.busy.fetch_sub(1, Ordering::AcqRel);
        }
    }

    /// Whether anything is going on.
    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire) > 0
    }

    /// Checks a key and asks what it can use. An empty key means the one kept on this computer.
    /// With `keep`, a good key goes into the computer's password store.
    pub fn check(&self, to: Connection, keep: bool) {
        self.stop.store(false, Ordering::Release);
        self.send(Job::Check { to, keep });
    }

    /// Connects, for requests to come. An empty key means the one kept on this computer.
    pub fn open(&self, to: Connection) {
        self.send(Job::Open(to));
    }

    /// Uses this model instead of a connection.
    pub fn use_model(&self, model: Box<dyn Model>) {
        self.send(Job::Use(model));
    }

    /// Sends a request; what becomes of it comes under the number returned.
    pub fn ask(&mut self, r: Request) -> u64 {
        self.stop.store(false, Ordering::Release);
        self.asked += 1;
        self.send(Job::Ask(self.asked, Box::new(r)));
        self.asked
    }

    /// Renders a look on the photo block by block, for showing how it is built.
    pub fn build(&mut self, look: Arc<Graph>, photo: Arc<Image>) -> u64 {
        self.stop.store(false, Ordering::Release);
        self.asked += 1;
        self.send(Job::Build(self.asked, look, photo));
        self.asked
    }

    /// Gives up on what is going on.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    /// Forgets the conversation.
    pub fn forget(&self) {
        self.send(Job::Forget);
    }

    /// Lets go of the connection.
    pub fn close(&self) {
        self.stop();
        self.send(Job::Close);
    }

    /// What has happened since the last time.
    pub fn take(&self) -> Vec<Note> {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner).drain(..).collect()
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.stop();
    }
}
