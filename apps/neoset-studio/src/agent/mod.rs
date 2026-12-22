//! NeoAgent in the studio: a language model the person brings with their own key, which answers
//! with pictures, controls and changes instead of a chat.
//!
//! [`neoagent`] does the thinking on a thread of its own. This module keeps what there is to
//! show: the [`pane`] with a box to ask in and a card for each result, the pictures that stand
//! large on the [`stage`], and the [`popup`] at a single block. The app carries out every
//! [`Act`] and puts the results on the look, each as one step of the timeline.

pub mod art;
pub mod cards;
pub mod pane;
pub mod popup;
pub mod stage;
pub mod store;

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Pos2, TextureHandle, TextureOptions};
use neoagent::agent::{Agent, Note};
use neoagent::cards::{Answer, Card, Change, Options, Version};
use neoagent::connect::{Connection, Provider, keys};
use neoagent::measure::{self, Readings};
use neoagent::model::{Failure, Model};
use neoagent::session::{Event, Request, Wish};
use neodag::diff;
use neodag::{EdgeId, Graph};
use neofx::{Image, Matte};

use crate::i18n::{tr, trf};
use crate::panels::Path;
use crate::prefs::Home;
use store::Store;

/// The photo as NeoAgent gets it: enough for a screen.
const PHOTO: usize = 1400;
/// Most cards kept.
const CARDS: usize = 40;
/// Most changes by hand it is told of.
const NEWS: usize = 10;

/// A picture that becomes a texture when it is first shown.
pub struct Pic {
    image: Arc<Image>,
    tex: OnceCell<TextureHandle>,
}

impl std::fmt::Debug for Pic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pic").field("width", &self.image.width).field("height", &self.image.height).finish()
    }
}

impl Pic {
    pub fn new(image: Arc<Image>) -> Rc<Self> {
        Rc::new(Self { image, tex: OnceCell::new() })
    }

    pub fn tex(&self, ctx: &egui::Context) -> &TextureHandle {
        self.tex.get_or_init(|| ctx.load_texture("neoagent", crate::app::color_image(&self.image), TextureOptions::LINEAR))
    }

    /// Width over height.
    pub fn aspect(&self) -> f32 {
        self.image.width.max(1) as f32 / self.image.height.max(1) as f32
    }
}

/// Something asked for, and where its result should show.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub wish: Wish,
    /// At the block it is about, not on the picture and in the view.
    pub popup: bool,
}

impl Want {
    pub fn directions(hint: &str) -> Self {
        Self { wish: Wish::Directions(hint.trim().to_owned()), popup: false }
    }

    pub fn change(text: &str, block: Option<Path>) -> Self {
        Self { wish: Wish::Change { text: text.trim().to_owned(), block }, popup: false }
    }

    pub fn alternatives(text: &str, block: Option<Path>) -> Self {
        Self { wish: Wish::Alternatives { text: text.trim().to_owned(), block }, popup: false }
    }

    pub fn at_block(self) -> Self {
        Self { popup: true, ..self }
    }

    pub fn block(&self) -> Option<&Path> {
        match &self.wish {
            Wish::Change { block, .. } | Wish::Alternatives { block, .. } => block.as_ref(),
            Wish::Directions(_) | Wish::Suggest => None,
        }
    }

    /// Whether several pictures will come of it.
    pub fn is_choice(&self) -> bool {
        matches!(self.wish, Wish::Directions(_) | Wish::Alternatives { .. })
    }

    /// What was asked, in the person's words where they used any.
    pub fn said(&self) -> String {
        match &self.wish {
            Wish::Directions(t) if t.is_empty() => tr("Three directions").to_owned(),
            Wish::Directions(t) | Wish::Change { text: t, .. } => t.clone(),
            Wish::Alternatives { text, .. } if text.is_empty() => tr("Three alternatives").to_owned(),
            Wish::Alternatives { text, .. } => text.clone(),
            Wish::Suggest => tr("A suggestion").to_owned(),
        }
    }
}

/// What a person does with NeoAgent that the app has to carry out.
#[derive(Clone, Debug)]
pub enum Act {
    Ask(Want),
    /// Make a choice of a card the look.
    Take(u64, usize),
    /// Take a change back, and later edits not with it; or put it on again.
    Undo(u64),
    Redo(u64),
    /// How much of a change to keep (1: all of it).
    Amount(u64, f64),
    /// Ask about one block, at this place on the screen.
    Block(Path, Pos2),
    /// Choose a picture whose style to take up.
    PickReference,
    /// Check the key in the form and connect.
    Connect,
    /// Forget the connection and its key.
    Disconnect,
    /// Use another of the models the key can use.
    UseModel(String),
    /// Give up on what is going on.
    Stop,
}

/// How things stand with the service.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// There is no key yet.
    #[default]
    None,
    Checking,
    Ready,
}

/// The connect screen's fields.
#[derive(Default)]
pub struct Form {
    pub provider: Provider,
    pub key: String,
    pub url: String,
    pub model: String,
    /// Keep the key on this computer.
    pub forget: bool,
    pub problem: Option<String>,
    /// The Paste button was pressed this many frames ago, and nothing has come yet.
    pub pasting: Option<u8>,
}

impl Form {
    /// Takes a key that was pasted, whatever is around it, and turns to the service it is for.
    pub fn paste(&mut self, text: &str) {
        self.pasting = None;
        let key: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        if key.is_empty() {
            self.problem = Some(tr("There is no key to paste yet. Copy it on the service's page first.").to_owned());
            return;
        }
        self.key = key;
        self.changed();
    }

    /// The key is another one than before.
    pub fn changed(&mut self) {
        self.problem = None;
        // Only where the key says so itself: a key goes to the service it was made for.
        let key = self.key.trim_start();
        if !self.provider.fits(key)
            && let Some(p) = Provider::of(key)
        {
            self.provider = p;
        }
    }
}

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the key.
        f.debug_struct("Form").field("provider", &self.provider).field("url", &self.url).finish_non_exhaustive()
    }
}

/// A key held only until the studio closes.
#[derive(Default)]
struct Secret(Option<String>);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "a key" } else { "no key" })
    }
}

/// The photo on the table.
#[derive(Debug, Default)]
pub struct Photo {
    image: Option<Arc<Image>>,
    pub pic: Option<Rc<Pic>>,
    pub readings: Readings,
    /// Whether it may be sent; `None` until the person was asked.
    pub shared: Option<bool>,
}

/// A request while it is worked on.
#[derive(Debug)]
pub struct Run {
    pub id: u64,
    pub want: Want,
    pub since: Instant,
    /// What it is doing right now.
    pub doing: String,
    /// What was tried out, oldest first.
    pub tried: Vec<(String, Rc<Pic>)>,
    /// Drafts by name, in the order they first came up.
    pub drafts: Vec<(String, Rc<Pic>, Instant)>,
    pub cost: f64,
    learned: Vec<String>,
    stopping: bool,
}

/// A result.
#[derive(Debug)]
pub struct Entry {
    pub id: u64,
    pub want: Want,
    pub body: Body,
    pub cost: f64,
    /// Shown in full.
    pub open: bool,
    /// What it noted about the person's taste.
    pub learned: Vec<String>,
}

#[derive(Debug)]
pub enum Body {
    Options(Box<Choosing>),
    Change(Box<Made>),
    Answer(Answer),
    Problem(Failure),
}

/// Pictures to choose from.
#[derive(Debug)]
pub struct Choosing {
    pub card: Options,
    pub was: Rc<Pic>,
    pub pics: Vec<Rc<Pic>>,
    pub taken: Option<usize>,
}

/// A change to the look.
#[derive(Debug)]
pub struct Made {
    pub card: Change,
    pub was: Rc<Pic>,
    pub pic: Rc<Pic>,
    pub on: bool,
    /// Made to the look that is there now, not to one that was there before it.
    pub here: bool,
    pub amount: f64,
    /// The look right after it last touched it.
    pub last: Version,
}

/// A look being built up on the picture.
#[derive(Debug)]
pub struct Build {
    id: u64,
    look: Arc<Graph>,
    /// The blocks that are up, with the photo after each.
    pub frames: Vec<(Vec<EdgeId>, Rc<Pic>)>,
    pub whole: usize,
    pub complete: bool,
    /// When the frame being shown came on, and which one it is.
    pub at: Option<(usize, Instant)>,
    /// Why each block is there, by its place in `frames`.
    pub title: String,
    pub reasons: neoagent::change::Reasons,
}

impl Build {
    /// The block of frame `i`, and why it is there.
    pub fn block(&self, i: usize) -> Option<(String, String)> {
        let path = &self.frames.get(i)?.0;
        let why = path.last().and_then(|e| self.reasons.get(e)).cloned().unwrap_or_default();
        Some((crate::doc::block_title(&self.look, path), why))
    }
}

/// The small window at a block.
#[derive(Debug)]
pub struct Popup {
    pub path: Path,
    pub at: Pos2,
    pub text: String,
    /// The card with the result.
    pub entry: Option<u64>,
    /// It has just opened: the cursor goes into its box.
    fresh: bool,
    /// For how many frames it has been open.
    age: u32,
}

/// Something finished, for the app to put on the look.
#[derive(Debug)]
pub struct Finished {
    pub want: Want,
    pub cost: f64,
    pub learned: Vec<String>,
    pub result: Result<Card, Failure>,
}

/// NeoAgent as the studio knows it.
#[derive(Debug, Default)]
pub struct AgentState {
    worker: Option<Agent>,
    pub store: Store,
    /// `store` has to be saved.
    pub changed: bool,
    pub link: Link,
    /// The worker holds an open connection.
    opened: bool,
    secret: Secret,
    pub form: Form,
    /// What the person is writing.
    pub text: String,
    /// Ask about the whole look although a block is selected.
    pub whole: bool,
    pub reference: Option<(String, Arc<Image>, Rc<Pic>)>,
    pub entries: Vec<Entry>,
    /// The card being drawn just now, which is out of `entries` meanwhile.
    drawn: Option<(u64, Want)>,
    next: u64,
    pub run: Option<Run>,
    pub build: Option<Build>,
    /// The card whose pictures stand large on the picture.
    pub stage: Option<u64>,
    pub popup: Option<Popup>,
    /// Waits for the person to say whether the photo may be sent.
    pub consent: Option<Want>,
    pub settings: bool,
    pub photo: Photo,
    /// A picture shown on the photo's place while something is pointed at, and the next one.
    pub peek: Option<(Rc<Pic>, String)>,
    pub next_peek: Option<(Rc<Pic>, String)>,
    /// What the person did with its results since the last request.
    news: Vec<String>,
    /// The look when NeoAgent last looked at it or changed it.
    known: Option<Version>,
    /// Put the cursor into the box.
    pub focus: bool,
    /// How many hand edits there were since the last suggestion, for the switch.
    pub edits: usize,
    pub suggested: Option<Instant>,
}

impl AgentState {
    pub fn new(home: &Home) -> Self {
        let store = Store::load(home);
        let link = if store.provider.is_some() && !store.model.is_empty() { Link::Ready } else { Link::None };
        let form = Form { provider: store.provider.unwrap_or_default(), url: store.url.clone(), ..Form::default() };
        Self { store, link, form, ..Self::default() }
    }

    fn worker(&mut self, ctx: &egui::Context) -> &mut Agent {
        self.worker.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Agent::new(move || ctx.request_repaint())
        })
    }

    // ----------------------------------------------------------------------------------------
    // Connecting

    /// Talks to this model from now on: for demonstrations and tests.
    pub fn use_model(&mut self, ctx: &egui::Context, name: &str, id: &str, model: Box<dyn Model>) {
        self.worker(ctx).use_model(model);
        id.clone_into(&mut self.store.model);
        self.store.offers = vec![neoagent::connect::Offer { id: id.into(), name: name.into(), rank: Some(0), price: None }];
        self.link = Link::Ready;
        self.opened = true;
    }

    fn connection(&self) -> Option<Connection> {
        let mut c = self.store.connection()?;
        if let Some(k) = &self.secret.0 {
            c.key.clone_from(k);
        }
        Some(c)
    }

    pub fn connect(&mut self, ctx: &egui::Context) {
        let f = &mut self.form;
        f.problem = None;
        let key: String = f.key.chars().filter(|c| !c.is_whitespace()).collect();
        if key.is_empty() {
            f.problem = Some(tr("Paste your key first").to_owned());
            return;
        }
        if !f.provider.fits(&key) {
            f.problem = Some(
                tr("This looks like a key for another service. Choose that service above, so the key is not sent to the wrong one.")
                    .to_owned(),
            );
            return;
        }
        if f.provider == Provider::Other && f.url.trim().is_empty() {
            f.problem = Some(tr("Enter the address of the service").to_owned());
            return;
        }
        let url = (f.provider == Provider::Other).then(|| f.url.trim().to_owned());
        let c = Connection { provider: f.provider, key, model: f.model.trim().to_owned(), url };
        let keep = !f.forget;
        self.link = Link::Checking;
        self.worker(ctx).check(c, keep);
    }

    pub fn disconnect(&mut self) {
        if let Some(p) = self.store.provider.take() {
            keys::forget(p);
        }
        self.stop();
        if let Some(w) = &self.worker {
            w.close();
        }
        self.secret = Secret::default();
        self.store.model.clear();
        self.store.offers.clear();
        self.opened = false;
        self.link = Link::None;
        self.settings = false;
        self.changed = true;
    }

    pub fn choose_model(&mut self, id: String) {
        self.store.model = id;
        self.opened = false;
        self.changed = true;
    }

    fn connected(&mut self, offers: Vec<neoagent::connect::Offer>, kept: bool) -> Option<String> {
        let typed = self.form.model.trim().to_owned();
        let model = if typed.is_empty() { offers.first().map(|o| o.id.clone()) } else { Some(typed) };
        let Some(model) = model else {
            self.link = Link::None;
            self.form.problem =
                Some(tr("The key works, but it cannot use any model yet. Look at its settings with the service.").to_owned());
            return None;
        };
        let key: String = self.form.key.chars().filter(|c| !c.is_whitespace()).collect();
        let in_memory = self.form.forget || !kept;
        self.secret = Secret(in_memory.then_some(key));
        self.form.key.clear();
        self.store.provider = Some(self.form.provider);
        self.store.url = self.form.url.trim().to_owned();
        self.store.model = model;
        self.store.offers = offers;
        self.store.offers.truncate(40);
        self.changed = true;
        self.opened = false;
        self.link = Link::Ready;
        self.focus = true;
        (!kept && !self.form.forget)
            .then(|| tr("This computer has no password store NeoSet can use, so the key is forgotten when you close it.").to_owned())
    }

    // ----------------------------------------------------------------------------------------
    // The photo

    /// Another photo is on the table. `ours` came with the studio, so there is nothing to ask.
    pub fn set_photo(&mut self, image: &Image, ours: bool) {
        let small = Arc::new(image.downscale(PHOTO));
        let tiny = small.downscale(192);
        self.photo = Photo {
            readings: measure::read(&tiny, &tiny),
            pic: Some(Pic::new(Arc::clone(&small))),
            image: Some(small),
            shared: ours.then_some(true),
        };
        self.stop();
        self.build = None;
        self.stage = None;
        self.popup = None;
        self.news.clear();
        // Cards about another photo would show the wrong pictures.
        self.entries.clear();
    }

    /// The photo's subject was found, put right or lost. The conversation goes on where it was.
    pub fn set_subject(&mut self, subject: Option<Arc<Matte>>) {
        if let Some(photo) = &mut self.photo.image {
            *photo = Arc::new((**photo).clone().with_subject(subject));
        }
    }

    // ----------------------------------------------------------------------------------------
    // Asking

    pub fn is_busy(&self) -> bool {
        self.run.is_some()
    }

    /// Whether nothing is going on or on its way.
    pub fn is_settled(&self) -> bool {
        self.run.is_none() && self.build.is_none() && self.link != Link::Checking
    }

    pub fn stop(&mut self) {
        if let Some(w) = &self.worker {
            w.stop();
        }
        if let Some(r) = &mut self.run {
            r.stopping = true;
        }
    }

    /// Whether the person has to say first if the photo may be sent.
    pub fn needs_consent(&self) -> bool {
        self.photo.shared.is_none() && !self.store.photos
    }

    /// Sends a request about the look in `graph`.
    pub fn ask(&mut self, ctx: &egui::Context, want: Want, graph: Arc<Graph>) {
        let Some(photo) = self.photo.image.clone() else { return };
        if !self.opened {
            if let Some(c) = self.connection() {
                self.worker(ctx).open(c);
            }
            self.opened = true;
        }
        let now = Version(Arc::clone(&graph));
        self.tell_edits(&now);
        self.known = Some(now);
        let reference = if want.popup { None } else { self.reference.take().map(|(_, image, _)| image) };
        let request = Request {
            wish: want.wish.clone(),
            graph,
            photo,
            show_photo: self.photo.shared.unwrap_or(self.store.photos),
            reference,
            news: std::mem::take(&mut self.news),
            taste: self.store.taste.clone(),
            price: self.store.price(),
            left: self.store.left(),
        };
        let id = self.worker(ctx).ask(request);
        self.store.ledger.count(&store::this_month());
        self.changed = true;
        self.edits = 0;
        for e in &mut self.entries {
            e.open = false;
        }
        if let Some(p) = self.popup.as_mut().filter(|_| want.popup) {
            p.entry = None;
            p.text.clear();
        }
        self.stage = None;
        self.build = None;
        self.settings = false;
        self.run = Some(Run {
            id,
            want,
            since: Instant::now(),
            doing: tr("Looking at your photo").to_owned(),
            tried: Vec::new(),
            drafts: Vec::new(),
            cost: 0.0,
            learned: Vec::new(),
            stopping: false,
        });
    }

    /// Notes what the person changed by hand since the last request.
    fn tell_edits(&mut self, now: &Version) {
        let Some(before) = self.known.as_ref().filter(|k| !k.same(now)) else { return };
        let all = diff::differences(&before.0, &now.0);
        let more = all.len().saturating_sub(NEWS);
        for d in all.iter().take(NEWS) {
            let m = cards::moved(d);
            self.news.push(format!("by hand: {}: {}", m.block, m.plain()));
        }
        if more > 0 {
            self.news.push(format!("by hand: {more} more changes"));
        }
    }

    pub fn tell(&mut self, news: String) {
        self.news.push(news);
        if self.news.len() > 2 * NEWS {
            self.news.remove(0);
        }
    }

    /// The same, in place of what was last told with this `start`.
    pub fn tell_again(&mut self, start: &str, rest: &str) {
        self.news.retain(|n| !n.starts_with(start));
        self.tell(format!("{start} {rest}"));
    }

    /// The look is now as NeoAgent left it.
    pub fn knows(&mut self, graph: Arc<Graph>) {
        self.known = Some(Version(graph));
        self.tell_apart();
    }

    // ----------------------------------------------------------------------------------------
    // What comes back

    /// Takes in what has happened. Returns what is finished, and notices for the person.
    pub fn poll(&mut self) -> (Vec<Finished>, Vec<String>) {
        let (mut done, mut notices) = (Vec::new(), Vec::new());
        let notes = self.worker.as_ref().map(Agent::take).unwrap_or_default();
        for n in notes {
            match n {
                Note::Offers(Ok((offers, kept))) => notices.extend(self.connected(offers, kept)),
                Note::Offers(Err(e)) => {
                    self.link = Link::None;
                    if e != Failure::Stopped {
                        self.form.problem = Some(tr(&e.to_string()).to_owned());
                    }
                }
                Note::Ready(None) => {}
                Note::Ready(Some(e)) => {
                    self.opened = false;
                    notices.push(tr(&e.to_string()).to_owned());
                }
                Note::NoKey => {
                    self.link = Link::None;
                    self.opened = false;
                    self.run = None;
                    self.form.problem = Some(tr("The key is no longer kept on this computer. Paste it again.").to_owned());
                }
                Note::Event(id, e) => self.hear(id, e),
                Note::Done(id, result) => {
                    let Some(run) = self.run.take_if(|r| r.id == id) else { continue };
                    if matches!(result, Err(Failure::BadKey | Failure::NoModel | Failure::NotAllowed)) {
                        // The next try starts with a fresh connection.
                        self.opened = false;
                    }
                    done.push(Finished { want: run.want, cost: run.cost, learned: run.learned, result: result.map(|o| o.card) });
                }
                Note::Frame(id, path, image) => {
                    if let Some(b) = self.build.as_mut().filter(|b| b.id == id) {
                        b.frames.push((path, Pic::new(image)));
                    }
                }
                Note::Built(id) => {
                    if let Some(b) = self.build.as_mut().filter(|b| b.id == id) {
                        b.complete = true;
                    }
                }
            }
        }
        (done, notices)
    }

    fn hear(&mut self, id: u64, e: Event) {
        if let Event::Spent(u) = &e {
            let cost = self.store.price().of(*u);
            self.store.ledger.add(&store::this_month(), cost);
            self.changed = true;
            if let Some(r) = self.run.as_mut().filter(|r| r.id == id) {
                r.cost += cost;
            }
            return;
        }
        let Some(r) = self.run.as_mut().filter(|r| r.id == id) else { return };
        match e {
            Event::Thinking(Some(t)) => r.doing = t,
            Event::Thinking(None) => {
                if !r.tried.is_empty() || !r.drafts.is_empty() {
                    tr("Comparing what came out").clone_into(&mut r.doing);
                }
            }
            Event::Tried(items) => {
                r.doing = match items.as_slice() {
                    [(one, _)] => trf("Trying {name} on your photo", &[("name", tr(one))]),
                    many => trf("Trying {n} effects on your photo", &[("n", &many.len().to_string())]),
                };
                r.tried.extend(items.into_iter().map(|(n, i)| (n, Pic::new(i))));
            }
            Event::Studying(names) => {
                if let Some(first) = names.first() {
                    r.doing = trf("Studying {name}", &[("name", tr(first))]);
                }
            }
            Event::Drafted(name, image) => {
                r.doing = trf("Sketching {name}", &[("name", &name)]);
                let pic = Pic::new(image);
                match r.drafts.iter_mut().find(|(n, ..)| *n == name) {
                    Some(d) => *d = (name, pic, Instant::now()),
                    None => r.drafts.push((name, pic, Instant::now())),
                }
            }
            Event::Learned(note) => {
                r.learned.push(note.clone());
                self.store.learn(note);
                self.changed = true;
            }
            Event::Spent(_) => {}
        }
    }

    /// Adds a card, in front of the others.
    pub fn add(&mut self, want: Want, body: Body, cost: f64, learned: Vec<String>) -> u64 {
        for e in &mut self.entries {
            e.open = false;
        }
        self.next += 1;
        let id = self.next;
        if let Some(p) = self.popup.as_mut().filter(|_| want.popup) {
            p.entry = Some(id);
        }
        self.entries.insert(0, Entry { id, want, body, cost, open: true, learned });
        self.entries.truncate(CARDS);
        id
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn entry_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// Whether it shows something over the whole picture view.
    pub fn covers(&self) -> bool {
        self.on_stage().is_some() || self.run.as_ref().is_some_and(|r| !r.want.popup && r.want.is_choice())
    }

    /// Whether something of its own is open that Escape closes.
    pub fn takes_escape(&self) -> bool {
        self.popup.is_some() || self.on_stage().is_some()
    }

    /// The pictures standing on the stage.
    pub fn on_stage(&self) -> Option<(u64, &Choosing)> {
        let e = self.entry(self.stage?)?;
        match &e.body {
            Body::Options(c) => Some((e.id, c)),
            _ => None,
        }
    }

    /// Shows how `change` comes about, block by block.
    pub fn show_building(&mut self, ctx: &egui::Context, change: &Change) {
        let Some(photo) = self.photo.image.clone() else { return };
        let look = Arc::clone(&change.after.0);
        let whole = look.node(neodag::project::LOOK).map_or(0, |n| n.inputs().iter().filter(|e| e.enabled).count());
        if whole < 2 {
            return;
        }
        let id = self.worker(ctx).build(Arc::clone(&look), photo);
        self.build = Some(Build {
            id,
            look,
            frames: Vec::new(),
            whole,
            complete: false,
            at: None,
            title: change.title.clone(),
            reasons: change.reasons.clone(),
        });
    }

    /// Opens the small window at a block.
    pub fn open_popup(&mut self, path: Path, at: Pos2) {
        self.popup = Some(Popup { path, at, text: String::new(), entry: None, fresh: true, age: 0 });
    }

    /// The look changed: cards follow when the timeline took their change back or put it on.
    pub fn follow(&mut self, now: &Arc<Graph>) {
        let now = Version(Arc::clone(now));
        // Only the newest change can be what the timeline went over.
        let newest = self.entries.iter_mut().find_map(|e| match &mut e.body {
            Body::Change(m) => Some(m),
            _ => None,
        });
        if let Some(m) = newest {
            if m.on && now.same(&m.card.before) {
                m.on = false;
            } else if !m.on && now.same(&m.last) {
                m.on = true;
            }
        }
        if self.known.as_ref().is_none_or(|k| !k.same(&now)) {
            self.edits += usize::from(self.known.is_some());
            self.known = Some(now);
        }
        self.tell_apart();
    }

    /// Finds out which changes were made to the look that is there now: they share blocks with it,
    /// and no new look was put on after them.
    fn tell_apart(&mut self) {
        let blocks = |v: &Version| -> Vec<EdgeId> {
            v.0.node(neodag::project::LOOK).map(|n| n.inputs().iter().map(|e| e.id).collect()).unwrap_or_default()
        };
        let Some(now) = self.known.as_ref().map(blocks) else { return };
        let mut covered = false;
        for e in &mut self.entries {
            let Body::Change(m) = &mut e.body else { continue };
            let left = blocks(if m.on { &m.last } else { &m.card.before });
            m.here = !covered && (left.is_empty() || left.iter().any(|b| now.contains(b)));
            covered |= m.here && m.on && m.card.fresh;
        }
    }
}

/// Things worth asking for with this photo and this look, to start from.
pub fn ideas(photo: &Readings, blank: bool) -> Vec<&'static str> {
    if !blank {
        return vec![tr("Softer"), tr("Bolder"), tr("Warmer light"), tr("More mystery"), tr("What makes this look work?")];
    }
    let light = if photo.light < 0.42 {
        tr("Moonlit and mysterious")
    } else if photo.light > 0.68 {
        tr("Airy and washed in sun")
    } else {
        tr("Make it feel like late summer")
    };
    let colour = if photo.colour > 0.09 { tr("Bold, like a screen print") } else { tr("Quiet drama in black and white") };
    vec![light, colour, tr("A page from an old storybook"), tr("Neon night in the rain")]
}
