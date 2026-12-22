//! One conversation with a model about one photo: from a [`Request`] to a [`Card`].
//!
//! The model works in private: it tries library items out, drafts looks, sees what came of them
//! and corrects itself. Only `show`, `apply` and `answer` reach the person, and each of them ends
//! the turn without another call to the model.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use neodag::project::{self, LOOK, OUT};
use neodag::{Command, EdgeId, Graph, Params, Value, controls, diff};
use neofx::{Ctx, Image, Renderer};
use serde_json::Value as Json;

use crate::brief;
use crate::cards::{Answer, Card, Change, Choice, Kind, Options, Version};
use crate::change::{self, Names, Reasons, Step};
use crate::cost::{Price, Usage};
use crate::measure::{self, Readings, Touch};
use crate::menu;
use crate::model::{Call, Failure, Heard, Item, Model, Part};
use crate::outline::{self, Touches};
use crate::panel::{Panel, Plan};
use crate::picture::{self, DRAFT_SIDE, PHOTO_SIDE};
use crate::tools;

/// Most answers of the model in one turn.
const ROUNDS: usize = 12;
/// When it is told to finish.
const FINISH_BY: usize = 3;
/// Most drafts kept.
const DRAFTS: usize = 24;
/// Most blocks of a look whose own effect is measured.
const MEASURED: usize = 40;
/// Most library items tried out at once.
const TRIES: usize = 16;
/// Providers keep a conversation ready for about this long; afterwards a long one is dear to
/// take up again.
const FRESH_FOR: Duration = Duration::from_secs(300);
/// What counts as long, in tokens read by the last call.
const LONG: u64 = 40_000;
/// Longer than this and a new one is begun in any case.
const TOO_LONG: u64 = 150_000;
/// How many earlier requests a new conversation is told of.
const REMEMBERED: usize = 6;

/// What a person wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Three ways the photo could go, perhaps with a hint.
    Directions(String),
    /// A change in plain words, to one block or to the whole look.
    Change { text: String, block: Option<Vec<EdgeId>> },
    /// Three versions of a block or of the whole look.
    Alternatives { text: String, block: Option<Vec<EdgeId>> },
    /// A suggestion nobody asked for in words; only with suggestions switched on.
    Suggest,
}

/// A request with everything the model may know.
#[derive(Clone, Debug)]
pub struct Request {
    pub wish: Wish,
    /// The library and the look as it is.
    pub graph: Arc<Graph>,
    /// The photo, in a size fit for the screen.
    pub photo: Arc<Image>,
    /// Whether the photo, and pictures made from it, may be sent.
    pub show_photo: bool,
    /// A picture whose style to take up.
    pub reference: Option<Arc<Image>>,
    /// What the person did since the last request.
    pub news: Vec<String>,
    /// What is known of their taste.
    pub taste: Vec<String>,
    pub price: Price,
    /// Dollars that may still be spent.
    pub left: Option<f64>,
}

/// What there is to see while the model works.
#[derive(Clone, Debug)]
pub enum Event {
    /// The model is thinking, perhaps about this.
    Thinking(Option<String>),
    /// Library items put on the photo, by name.
    Tried(Vec<(String, Arc<Image>)>),
    /// It looks up settings of these.
    Studying(Vec<String>),
    /// A draft came out like this.
    Drafted(String, Arc<Image>),
    /// Something was learned about the person's taste.
    Learned(String),
    /// Used since the last time this was said.
    Spent(Usage),
}

/// What came of a request.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub card: Card,
    pub usage: Usage,
}

/// A look nobody but the model sees yet.
#[derive(Clone, Debug)]
struct Draft {
    graph: Arc<Graph>,
    names: Names,
    reasons: Reasons,
    panel: Option<Panel>,
    image: Arc<Image>,
    readings: Readings,
    /// What each of its blocks does.
    touches: Touches,
    fresh: bool,
    /// The answer of the model that made it, counted over the conversation. The model sees the
    /// draft only after that.
    made: usize,
}

/// What a call came to.
enum Did {
    /// Something to tell the model.
    Told(Vec<Part>),
    /// The turn is over.
    Done(Card),
}

/// A conversation.
#[derive(Debug)]
pub struct Session {
    renderer: Renderer,
    /// The photo at the size drafts are made in.
    small: Arc<Image>,
    photo: Readings,
    photo_id: u64,
    /// Which outline of its subject the model knows of.
    outline: Option<u64>,
    show_photo: bool,
    drafts: BTreeMap<String, Draft>,
    order: Vec<String>,
    open: bool,
    /// Results the model has yet to hear.
    pending: Vec<Item>,
    /// The look as the model last saw it.
    seen: Option<Version>,
    last: Instant,
    read: u64,
    earlier: Vec<String>,
    /// How many answers the model has given.
    answers: usize,
    /// Whether it was told to finish.
    late: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self::new(256 << 20)
    }
}

fn say(s: impl Into<String>) -> Vec<Part> {
    vec![Part::Text(s.into())]
}

fn words(v: &Json, key: &str, most: usize) -> String {
    let t = v.get(key).and_then(change::text).unwrap_or_default();
    // Models like dashes and quotation marks around titles; people do not need them.
    let t = t.trim().trim_matches('"').replace(" — ", ", ").replace('—', ", ");
    if t.chars().count() <= most { t } else { format!("{}…", t.chars().take(most - 1).collect::<String>().trim_end()) }
}

fn next(v: &Json) -> Vec<String> {
    let all = v.get("next").and_then(Json::as_array).into_iter().flatten();
    let mut out: Vec<String> = Vec::new();
    for t in all.filter_map(change::text) {
        let t: String = t.trim().trim_end_matches('.').chars().take(40).collect();
        if !t.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    }
    out.truncate(4);
    out
}

impl Session {
    /// `cache` is how many bytes of intermediate pictures it may keep.
    pub fn new(cache: usize) -> Self {
        Self {
            renderer: Renderer::new(cache),
            small: Arc::new(Image::filled(1, 1, [0.0, 0.0, 0.0, 1.0])),
            photo: Readings::default(),
            photo_id: 0,
            outline: None,
            show_photo: true,
            drafts: BTreeMap::new(),
            order: Vec::new(),
            open: false,
            pending: Vec::new(),
            seen: None,
            last: Instant::now(),
            read: 0,
            earlier: Vec::new(),
            answers: 0,
            late: false,
        }
    }

    /// Forgets the conversation and everything drafted in it.
    pub fn forget(&mut self) {
        self.close();
        self.earlier.clear();
        self.drafts.clear();
        self.order.clear();
        self.renderer.clear();
    }

    fn close(&mut self) {
        self.open = false;
        self.pending.clear();
        self.seen = None;
        self.read = 0;
    }

    /// Fulfils one request. `stop` can be set at any time to give up.
    pub fn ask(&mut self, model: &mut dyn Model, r: &Request, stop: &AtomicBool, tell: &mut dyn FnMut(Event)) -> Result<Outcome, Failure> {
        let done = self.turn(model, r, stop, tell);
        if done.is_err() {
            // The history now ends in the middle of a turn.
            self.close();
        }
        self.last = Instant::now();
        let what = match &r.wish {
            Wish::Directions(t) if t.is_empty() => "three directions".to_owned(),
            Wish::Directions(t) => format!("three directions, \"{t}\""),
            Wish::Change { text, .. } => format!("\"{text}\""),
            Wish::Alternatives { text, .. } => format!("alternatives {text}"),
            Wish::Suggest => return done,
        };
        if let Ok(o) = &done {
            self.earlier.push(format!("They asked for {}; {}.", what.trim(), o.card.gist()));
            if self.earlier.len() > REMEMBERED {
                self.earlier.remove(0);
            }
        }
        done
    }

    fn turn(&mut self, model: &mut dyn Model, r: &Request, stop: &AtomicBool, tell: &mut dyn FnMut(Event)) -> Result<Outcome, Failure> {
        if r.left.is_some_and(|l| l <= 0.0) {
            return Err(Failure::Limit);
        }
        let base = Version(Arc::clone(&r.graph));
        let mut items = self.begin(model, r, &base)?;
        let mut usage = Usage::default();
        let mut nudged = false;
        for round in 1..=ROUNDS {
            if stop.load(Ordering::Acquire) {
                return Err(Failure::Stopped);
            }
            tell(Event::Thinking(None));
            let mut hear = |h: Heard| {
                match h {
                    Heard::Thought(t) => tell(Event::Thinking(Some(t))),
                    Heard::Writing(_) | Heard::Still => {}
                }
                !stop.load(Ordering::Acquire)
            };
            self.late = round > ROUNDS - FINISH_BY;
            let reply = model.send(std::mem::take(&mut items), &mut hear)?;
            self.answers += 1;
            usage += reply.usage;
            self.read = reply.usage.read() + reply.usage.output;
            tell(Event::Spent(reply.usage));

            let mut done = None;
            for call in &reply.calls {
                if stop.load(Ordering::Acquire) {
                    return Err(Failure::Stopped);
                }
                let (parts, failed) = if done.is_some() {
                    (say("Not done: the turn had already ended."), true)
                } else {
                    match self.carry_out(call, r, &base, tell) {
                        Ok(Did::Told(parts)) => (parts, false),
                        Ok(Did::Done(card)) => {
                            done = Some(card);
                            (say("The person sees it now."), false)
                        }
                        Err(e) => (say(e), true),
                    }
                };
                items.push(Item::Result { call: call.id.clone(), tool: call.tool.clone(), parts, failed });
            }
            if let Some(card) = done {
                self.pending = items;
                if matches!(card, Card::Change(_)) {
                    // What it knows of the look is out of date, even if the person takes this back.
                    self.seen = None;
                }
                return Ok(Outcome { card, usage });
            }
            if reply.calls.is_empty() {
                let text = reply.text.trim();
                if !text.is_empty() && self.drafts.is_empty() && !reply.cut_short {
                    let text = words(&serde_json::json!({ "t": text }), "t", 400);
                    return Ok(Outcome { card: Card::Answer(Answer { text, ..Answer::default() }), usage });
                }
                if nudged {
                    break;
                }
                nudged = true;
                let why = if reply.cut_short {
                    "You ran out of room. Be brief, and call"
                } else {
                    "Nobody sees what you write outside the tools. Call"
                };
                items.push(Item::Say(say(format!("{why} show, apply or answer now."))));
            } else if round == ROUNDS - FINISH_BY {
                items.push(Item::Say(say(
                    "Time is running out for the person. Finish now with show, apply or answer, using the drafts you have.",
                )));
            }
            if let Some(left) = r.left {
                let spent = r.price.of(usage);
                // The next call will cost about as much as this one.
                if spent + r.price.of(reply.usage) * 0.7 > left {
                    return self.wrap_up(r, &base, usage).ok_or(Failure::Limit);
                }
            }
        }
        self.wrap_up(r, &base, usage).ok_or(Failure::NoAnswer)
    }

    /// Makes the best of the drafts when the model did not come to an end by itself.
    fn wrap_up(&mut self, r: &Request, base: &Version, usage: Usage) -> Option<Outcome> {
        self.close();
        let good: Vec<(String, Draft)> = self
            .order
            .iter()
            .filter_map(|n| Some((n.clone(), self.drafts.get(n)?.clone())))
            .filter(|(_, d)| !d.readings.is_broken() && !Version(Arc::clone(&d.graph)).same(base))
            .collect();
        let choice = |(name, d): &(String, Draft)| Choice {
            title: capital(name),
            why: String::new(),
            words: Vec::new(),
            look: Version(Arc::clone(&d.graph)),
            image: Arc::clone(&d.image),
            fresh: d.fresh,
            panel: d.panel.clone(),
            reasons: working(d),
        };
        let was = self.render(&r.graph).unwrap_or_else(|_| Arc::clone(&self.small));
        let card = match (good.as_slice(), &r.wish) {
            ([], _) => return None,
            ([.., one], Wish::Change { .. }) => Card::Change(Box::new(Change::choosing(&choice(one), base.clone(), was, Vec::new()))),
            ([_], _) => return None,
            (all, _) => Card::Options(Options {
                kind: if matches!(r.wish, Wish::Directions(_)) { Kind::Directions } else { Kind::Alternatives },
                title: String::new(),
                base: base.clone(),
                was,
                choices: all[all.len().saturating_sub(3)..].iter().map(choice).collect(),
                next: Vec::new(),
            }),
        };
        Some(Outcome { card, usage })
    }

    /// Everything the model needs to hear before it begins.
    fn begin(&mut self, model: &mut dyn Model, r: &Request, base: &Version) -> Result<Vec<Item>, Failure> {
        let id = r.photo.content_hash();
        if id != self.photo_id {
            self.small = Arc::new(r.photo.downscale(DRAFT_SIDE));
            self.photo = measure::read(&self.small, &self.small);
            self.photo_id = id;
            self.outline = r.photo.subject.as_ref().map(|m| m.fp);
            self.renderer.clear();
            self.earlier.clear();
            self.close();
        }
        // The same photo, with its subject found (or outlined anew) in the meantime.
        let outline = r.photo.subject.as_ref().map(|m| m.fp);
        let outlined = outline != self.outline;
        if outlined {
            self.small = Arc::new(r.photo.downscale(DRAFT_SIDE));
            self.outline = outline;
            self.seen = None;
        }
        let stale = self.last.elapsed() > FRESH_FOR && self.read > LONG;
        if self.show_photo != r.show_photo || stale || self.read > TOO_LONG {
            self.close();
            self.show_photo = r.show_photo;
        }
        self.drafts.clear();
        self.order.clear();

        let mut parts = Vec::new();
        let photo = |img: &Image, side| picture::jpeg(img, side).map(Part::Picture).map_err(Failure::Other);
        if !self.open {
            model.restart(&brief::setup(&r.graph));
            if r.show_photo {
                parts.push(photo(&r.photo, PHOTO_SIDE)?);
            }
            parts.push(Part::Text(brief::opening(r, &self.photo, &self.earlier)));
        }
        if !self.open || outlined {
            let shown = if r.show_photo { picture::outline(&r.photo) } else { None };
            parts.push(Part::Text(brief::subject(&r.photo, shown.is_some())));
            if let Some(img) = shown {
                parts.push(photo(&img, picture::OUTLINE_SIDE)?);
            }
            self.open = true;
        }
        if self.seen.as_ref().is_none_or(|s| !s.same(base)) {
            let blank = r.graph.node(LOOK).is_none_or(|n| n.inputs().is_empty());
            let readings = if blank {
                self.photo.clone()
            } else {
                let img = self.render(&r.graph).map_err(Failure::Other)?;
                if r.show_photo {
                    parts.push(photo(&img, DRAFT_SIDE)?);
                }
                measure::read(&img, &self.small)
            };
            let touches = if blank { Touches::new() } else { self.touches(&r.graph).map_err(Failure::Other)? };
            parts.push(Part::Text(brief::look_now(&r.graph, &readings, &self.photo, &touches)));
            self.seen = Some(base.clone());
        }
        if let Some(reference) = &r.reference {
            let readings = measure::read(reference, reference);
            parts.push(Part::Text(format!("\nA picture the person chose as a reference: {}.", readings.line())));
        }
        parts.push(Part::Text(brief::wish(r)));
        if let (Some(reference), true) = (&r.reference, r.show_photo) {
            parts.push(photo(reference, DRAFT_SIDE)?);
        }
        let mut items = std::mem::take(&mut self.pending);
        items.push(Item::Say(parts));
        Ok(items)
    }

    fn render(&mut self, g: &Graph) -> Result<Arc<Image>, String> {
        let ctx = Ctx::look(&self.small);
        self.renderer.render(g, OUT, &Params::default(), &self.small, &ctx).map_err(|e| e.to_string())
    }

    /// What each block of the look in `g` does to the picture that reaches it. Every step was drawn
    /// for the look itself already, so this costs little.
    fn touches(&mut self, g: &Graph) -> Result<Touches, String> {
        let mut out = Touches::new();
        let mut before = measure::sample(&self.small);
        for e in g.node(LOOK).map_or(&[][..], |n| n.inputs()).iter().take(MEASURED) {
            let after = measure::sample(&*self.render(&project::until(g, &[e.id]))?);
            if e.enabled
                && let Some(t) = measure::touch(&before, &after)
            {
                out.insert(e.id, t);
            }
            before = after;
        }
        Ok(out)
    }

    /// What each dial does to the picture on its way from one end to the other.
    fn reach(&mut self, d: &Draft) -> Result<Vec<(String, Touch)>, String> {
        let mut out = Vec::new();
        for dial in d.panel.iter().flat_map(|p| &p.dials) {
            let mut end = |x: f64| {
                let mut g = (*d.graph).clone();
                let set = Command::BlockValue { path: Vec::new(), setting: Some(dial.key.clone()), value: Some(Value::Num(x)) };
                set.apply(&mut g).map_err(|e| e.to_string())?;
                self.render(&g).map(|i| measure::sample(&i))
            };
            let t = measure::touch(&end(0.0)?, &end(1.0)?).unwrap_or_default();
            out.push((dial.name.clone(), t));
        }
        Ok(out)
    }

    fn carry_out(&mut self, call: &Call, r: &Request, base: &Version, tell: &mut dyn FnMut(Event)) -> Result<Did, String> {
        let v = &call.input;
        match call.tool.as_str() {
            tools::LOOK_CLOSER => self.look_closer(v, r, tell).map(Did::Told),
            tools::TRY_OUT => self.try_out(v, r, tell).map(Did::Told),
            tools::DRAFT => self.draft(v, r, tell).map(Did::Told),
            tools::SHOW => self.show(v, r, base).map(Did::Done),
            tools::APPLY => self.apply(v, r, base).map(Did::Done),
            tools::ANSWER => answer(v, r).map(Did::Done),
            tools::REMEMBER => {
                let note = words(v, "note", 160);
                if note.is_empty() {
                    return Err("\"note\" is empty".into());
                }
                tell(Event::Learned(note));
                Ok(Did::Told(say("Noted.")))
            }
            other => Err(format!("there is no tool {other:?}")),
        }
    }

    /// The graph a tool should work on: a draft, the look, or the bare photo.
    fn source(&self, from: &str, r: &Request) -> Result<(Arc<Graph>, Option<&Draft>), String> {
        let from = from.trim();
        if let Some(d) = self.drafts.get(from) {
            return Ok((Arc::clone(&d.graph), Some(d)));
        }
        match from.to_ascii_lowercase().as_str() {
            "look" | "the look" => Ok((Arc::clone(&r.graph), None)),
            _ => {
                let known: Vec<&str> = self.order.iter().map(String::as_str).collect();
                Err(format!(
                    "there is no draft {from:?}; {}",
                    if known.is_empty() {
                        "none was made for this request yet, and those of earlier requests are gone".into()
                    } else {
                        format!("there are {}", known.join(", "))
                    }
                ))
            }
        }
    }

    fn look_closer(&self, v: &Json, r: &Request, tell: &mut dyn FnMut(Event)) -> Result<Vec<Part>, String> {
        let what: Vec<String> = match v.get("what") {
            Some(Json::Array(a)) => a.iter().filter_map(change::text).collect(),
            Some(x) => change::text(x).into_iter().collect(),
            None => Vec::new(),
        };
        if what.is_empty() {
            return Err("\"what\" is empty: give block handles or library ids".into());
        }
        let draft = v.get("draft").and_then(change::text);
        let (g, d) = self.source(draft.as_deref().unwrap_or("look"), r)?;
        let empty = Names::new();
        let names = d.map_or(&empty, |d| &d.names);
        let (mut out, mut titles, mut found) = (String::new(), Vec::new(), false);
        for w in what.iter().take(24) {
            let handle = w.starts_with('#') || names.contains_key(w) || w.eq_ignore_ascii_case("look");
            let sheet = if handle {
                change::find(&g, names, w).and_then(|p| {
                    titles.extend(project::locate(&g, &p).map(|x| x.name().to_owned()));
                    outline::closer(&g, &p).ok_or_else(|| "that block is gone".into())
                })
            } else {
                change::library_item(&g, w).and_then(|id| {
                    titles.extend(g.node(&id).map(|n| n.name.clone()));
                    menu::sheet(&g, &id).ok_or_else(|| "it has no sheet".into())
                })
            };
            match sheet {
                Ok(s) => {
                    found = true;
                    out.push_str(&s);
                }
                Err(e) => out.push_str(&format!("{w}: {e}\n")),
            }
            out.push('\n');
        }
        tell(Event::Studying(titles));
        if found { Ok(say(out)) } else { Err(out) }
    }

    fn try_out(&mut self, v: &Json, r: &Request, tell: &mut dyn FnMut(Event)) -> Result<Vec<Part>, String> {
        let items: Vec<String> =
            v.get("items").and_then(Json::as_array).into_iter().flatten().filter_map(change::text).take(TRIES).collect();
        if items.is_empty() {
            return Err("\"items\" is empty: give library ids".into());
        }
        let on = v.get("on").and_then(change::text).unwrap_or_else(|| "photo".into());
        let under = if on.eq_ignore_ascii_case("photo") {
            Arc::clone(&self.small)
        } else {
            let (g, _) = self.source(&on, r)?;
            self.render(&g)?
        };
        // Small is enough to compare them, and quick.
        let under = Arc::new(under.downscale(picture::TILE_SIDE));
        let plain = Arc::new(self.small.downscale(picture::TILE_SIDE));
        let mine = measure::read(&plain, &plain);
        let ctx = Ctx::look(&under);
        let (mut lines, mut tiles, mut seen) = (String::new(), Vec::new(), Vec::new());
        for id in &items {
            let done = change::library_item(&r.graph, id).and_then(|id| {
                let img = self.renderer.render(&r.graph, &id, &Params::default(), &under, &ctx).map_err(|e| e.to_string())?;
                Ok((id, img))
            });
            match done {
                Ok((id, img)) if (img.width, img.height) == (under.width, under.height) => {
                    let name = r.graph.node(&id).map(|n| n.name.clone()).unwrap_or_default();
                    let got = measure::read(&img, &plain);
                    lines.push_str(&format!(
                        "{} {id} {name}: change {:.0}%, drawing kept {:.0}%",
                        tiles.len() + 1,
                        got.change * 100.0,
                        got.kept * 100.0
                    ));
                    if !r.show_photo {
                        lines.push_str(&format!(", {}", got.line()));
                    }
                    for w in got.warnings(&mine) {
                        lines.push_str(&format!("; {w}"));
                    }
                    lines.push('\n');
                    tiles.push(Arc::clone(&img));
                    seen.push((name, img));
                }
                Ok((id, _)) => lines.push_str(&format!("{id}: changes the size of the picture, so it cannot be shown here\n")),
                Err(e) => lines.push_str(&format!("{id}: {e}\n")),
            }
        }
        if tiles.is_empty() {
            return Err(lines);
        }
        tell(Event::Tried(seen));
        let mut out = say(lines);
        if r.show_photo
            && let Some(sheet) = picture::sheet(&tiles)
        {
            out.push(Part::Picture(picture::jpeg(&sheet, usize::MAX)?));
        }
        Ok(out)
    }

    /// Applies changes and a panel to a copy of `g`.
    ///
    /// With `keep`, a panel is made to stand where the settings are, so the picture stays as it is.
    fn edit(&self, v: &Json, mut d: Draft, keep: bool) -> Result<Draft, String> {
        let steps = match v.get("changes") {
            None | Some(Json::Null) => Vec::new(),
            Some(c) => Step::read_all(c)?,
        };
        let plan = Plan::read(v.get("panel"))?;
        if steps.is_empty() && plan.is_none() {
            return Ok(d);
        }
        let mut g = (*d.graph).clone();
        change::apply(&mut g, &steps, &mut d.names, &mut d.reasons)?;
        if let Some(mut plan) = plan {
            // A new panel takes the place of the draft's earlier one.
            for dial in d.panel.take().into_iter().flat_map(|p| p.dials) {
                controls::remove(&mut g, &dial.key).map_err(|e| e.to_string())?;
            }
            if keep {
                plan.settle(&g, &d.names);
            }
            let panel = plan.build(&mut g, &d.names).map_err(|e| format!("the panel could not be made, so nothing was changed: {e}"))?;
            d.panel = Some(panel);
        }
        g.validate().map_err(|e| e.to_string())?;
        // The panel may have lost dials whose blocks went.
        if let Some(p) = &mut d.panel {
            let there: Vec<bool> =
                p.dials.iter().map(|x| g.node(LOOK).is_some_and(|n| n.settings().iter().any(|m| m.key == x.key))).collect();
            if there.contains(&false) {
                p.pad = None;
                let mut keep = there.iter();
                p.dials.retain(|_| keep.next().copied().unwrap_or(true));
            }
            if p.dials.is_empty() {
                d.panel = None;
            }
        }
        d.graph = Arc::new(g);
        d.made = self.answers;
        Ok(d)
    }

    fn see(&mut self, mut d: Draft) -> Result<Draft, String> {
        d.image = self.render(&d.graph)?;
        d.readings = measure::read(&d.image, &self.small);
        d.touches = self.touches(&d.graph)?;
        Ok(d)
    }

    fn blank(&self, graph: Arc<Graph>, fresh: bool) -> Draft {
        Draft {
            graph,
            names: Names::new(),
            reasons: Reasons::new(),
            panel: None,
            image: Arc::clone(&self.small),
            readings: self.photo.clone(),
            touches: Touches::new(),
            fresh,
            made: 0,
        }
    }

    fn draft(&mut self, v: &Json, r: &Request, tell: &mut dyn FnMut(Event)) -> Result<Vec<Part>, String> {
        let name = words(v, "name", 40);
        if name.is_empty() {
            return Err("the draft needs a \"name\"".into());
        }
        let from = v.get("from").and_then(change::text).unwrap_or_else(|| "look".into());
        let started = |c: Command| {
            let mut g = (*r.graph).clone();
            c.apply(&mut g).map_err(|e| e.to_string())?;
            Ok::<_, String>(self.blank(Arc::new(g), true))
        };
        let start = match self.source(&from, r) {
            Ok((_, Some(d))) => d.clone(),
            Ok((g, None)) => self.blank(g, false),
            Err(_) if from.eq_ignore_ascii_case("photo") => started(Command::LookNew { name: Some(capital(&name)) })?,
            Err(e) => match change::library_item(&r.graph, &from) {
                Ok(id) => started(Command::LookOpen { id })?,
                Err(_) => return Err(format!("{e}. \"from\" can also be photo, look, or the id of a library item")),
            },
        };
        let mut d = self.edit(v, start, false)?;
        d.made = self.answers;
        let d = self.see(d)?;
        tell(Event::Drafted(name.clone(), Arc::clone(&d.image)));
        let mut text = format!("Draft \"{name}\": {}", d.readings.against(&self.photo));
        if d.readings.is_broken() {
            text.push_str(" There is next to nothing left of the picture; this cannot be shown as it is.");
        }
        if !d.fresh && r.graph.node(LOOK).is_some_and(|n| !n.inputs().is_empty()) {
            let was = self.render(&r.graph)?;
            text.push_str(&format!(" Change from the look as it is now {:.0}%.", measure::apart(&d.image, &was) * 100.0));
        }
        for (id, _) in d.touches.iter().filter(|(_, t)| t.is_nothing()) {
            let name = project::locate(&d.graph, &[*id]).map(|p| p.name().to_owned()).unwrap_or_default();
            text.push_str(&format!(" Careful: #{id} {name} changes nothing anyone can see; make it work or take it out."));
        }
        for (name, t) in self.reach(&d)? {
            let weak = if t.is_weak() { ": too little for a dial, so move more or stronger settings, or leave it out" } else { "" };
            text.push_str(&format!(" From end to end the dial \"{name}\" {}{weak}.", t.line()));
        }
        text.push('\n');
        text.push_str(&outline::look(&d.graph, &d.touches));
        for (n, id) in &d.names {
            text.push_str(&format!("\"{n}\" is #{id}. "));
        }
        let mut out = say(text);
        if r.show_photo {
            out.push(Part::Picture(picture::jpeg(&d.image, DRAFT_SIDE)?));
        }
        self.order.retain(|n| n != &name);
        self.order.push(name.clone());
        self.drafts.insert(name, d);
        if self.order.len() > DRAFTS {
            let old = self.order.remove(0);
            self.drafts.remove(&old);
        }
        Ok(out)
    }

    fn show(&mut self, v: &Json, r: &Request, base: &Version) -> Result<Card, String> {
        let kind = match v.get("kind").and_then(change::text).as_deref() {
            Some("directions") => Kind::Directions,
            Some("question") => Kind::Question,
            Some("alternatives") => Kind::Alternatives,
            _ if matches!(r.wish, Wish::Directions(_)) => Kind::Directions,
            _ => Kind::Alternatives,
        };
        // Directions lie far apart; versions of one block may differ by little.
        let least = if kind == Kind::Directions { 0.035 } else { 0.012 };
        let list = v.get("options").and_then(Json::as_array).ok_or("\"options\" must be a list of 2 or 3")?;
        let mut choices: Vec<Choice> = Vec::new();
        let mut pictures: Vec<(String, Arc<Image>)> = Vec::new();
        let mut unseen: Vec<String> = Vec::new();
        for o in list.iter().take(3) {
            let name = o.get("draft").and_then(change::text).ok_or("every option needs a \"draft\"")?;
            let (graph, d) = self.source(&name, r)?;
            let Some(d) = d else {
                return Err("an option has to be a draft: make one first".into());
            };
            if d.readings.is_broken() {
                return Err(format!("the draft {name:?} has next to nothing left of the picture; fix it first"));
            }
            if let Some((other, _)) = pictures.iter().find(|(_, p)| measure::apart(p, &d.image) < least) {
                return Err(format!("the drafts {other:?} and {name:?} look nearly the same; make them clearly different, then show them"));
            }
            if d.made == self.answers && !self.late {
                unseen.push(format!("{name:?}"));
            }
            pictures.push((name.clone(), Arc::clone(&d.image)));
            let title = words(o, "title", 32);
            choices.push(Choice {
                title: if title.is_empty() { capital(&name) } else { title },
                why: words(o, "why", 140),
                words: o
                    .get("words")
                    .and_then(Json::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(change::text)
                    .filter(|w| w.len() <= 18)
                    .take(3)
                    .collect(),
                look: Version(graph),
                image: Arc::clone(&d.image),
                fresh: d.fresh,
                panel: d.panel.clone(),
                reasons: working(d),
            });
        }
        if choices.len() < 2 {
            return Err("there must be 2 or 3 options".into());
        }
        if !unseen.is_empty() {
            return Err(not_seen(&unseen.join(" and "), "show"));
        }
        let was = self.render(&r.graph)?;
        Ok(Card::Options(Options { kind, title: words(v, "title", 80), base: base.clone(), was, choices, next: next(v) }))
    }

    fn apply(&mut self, v: &Json, r: &Request, base: &Version) -> Result<Card, String> {
        let from = v.get("draft").and_then(change::text);
        let draft = match &from {
            Some(name) => self.source(name, r)?.1.cloned(),
            None => None,
        };
        if let (Some(name), Some(d)) = (&from, &draft)
            && d.made == self.answers
            && !self.late
        {
            return Err(not_seen(&format!("{name:?}"), "apply"));
        }
        // A draft that gets only dials now is to stay as the model saw it.
        let more = v.get("changes").and_then(Json::as_array).is_some_and(|c| !c.is_empty());
        let drafted = draft.as_ref().filter(|_| !more && v.get("panel").is_some_and(|p| !p.is_null())).map(|d| Arc::clone(&d.image));
        let start = draft.unwrap_or_else(|| self.blank(Arc::clone(&r.graph), false));
        let d = self.edit(v, start, drafted.is_some())?;
        let after = Version(Arc::clone(&d.graph));
        if after.same(base) {
            return Err("this changes nothing: give \"changes\", or the name of a draft".into());
        }
        let d = self.see(d)?;
        if d.readings.is_broken() {
            return Err("there would be next to nothing left of the picture, so it was not applied. Change it less.".into());
        }
        let was = self.render(&r.graph)?;
        if d.panel.is_none() && measure::apart(&d.image, &was) < 0.0015 {
            return Err(
                "this changes the settings but nothing anyone can see, so it was not applied. Go further, or change something else.".into(),
            );
        }
        if !self.late {
            if let Some(drafted) = drafted {
                let off = measure::apart(&d.image, &drafted);
                if off > 0.04 {
                    return Err(format!(
                        "with these dials at their starts the picture is {:.0}% off the draft you saw, so it was not applied. Give each move ends \
                         between which the setting's value in the draft lies, at the same place for all moves of a dial.",
                        off * 100.0
                    ));
                }
            }
            let weak: Vec<String> = self.reach(&d)?.into_iter().filter(|(_, t)| t.is_weak()).map(|(n, _)| format!("\"{n}\"")).collect();
            if !weak.is_empty() {
                return Err(format!(
                    "from one end to the other {} would hardly change the picture, so it was not applied. Move more or stronger settings, or leave \
                     that dial out.",
                    weak.join(" and ")
                ));
            }
        }
        let reasons = working(&d);
        let (title, why) = (words(v, "title", 48), words(v, "why", 160));
        Ok(Card::Change(Box::new(Change {
            title: if title.is_empty() { "Changed the look".into() } else { title },
            why,
            before: base.clone(),
            moved: diff::differences(&base.0, &after.0),
            after,
            was,
            image: d.image,
            fresh: d.fresh,
            reasons,
            panel: d.panel,
            next: next(v),
        })))
    }
}

/// What the model said about its blocks, without those that turned out to do nothing.
fn working(d: &Draft) -> Reasons {
    let idle = |id: &EdgeId| d.touches.get(id).is_some_and(Touch::is_nothing);
    d.reasons.iter().filter(|(id, _)| !idle(id)).map(|(id, why)| (*id, why.clone())).collect()
}

fn not_seen(drafts: &str, tool: &str) -> String {
    format!(
        "you asked for this before you could see {drafts}. The picture is in this message: look at it as the person will. If it is right, call \
         {tool} again; if not, put it right first."
    )
}

fn answer(v: &Json, r: &Request) -> Result<Card, String> {
    let text = words(v, "text", 400);
    if text.is_empty() {
        return Err("\"text\" is empty".into());
    }
    let blocks = v.get("blocks").and_then(Json::as_array).into_iter().flatten().filter_map(change::text);
    let blocks = blocks.filter_map(|b| change::find(&r.graph, &Names::new(), &b).ok()).filter(|p| !p.is_empty()).take(6).collect();
    Ok(Card::Answer(Answer { text, blocks, next: next(v) }))
}

fn capital(s: &str) -> String {
    let s = s.replace(['_', '-'], " ");
    let mut c = s.trim().chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}
