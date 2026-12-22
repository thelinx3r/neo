//! Carries out what a person does with NeoAgent, and puts its results on the look: each one a
//! step of the timeline that can be taken back by itself.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Sense, vec2};
use neoagent::cards::{Card, Change, Version};
use neoagent::connect::Provider;
use neoagent::model::{Failure, Model};
use neoagent::session::Wish;
use neodag::project::{self, LOOK};
use neodag::{Command, Node, merge};

use super::{FileQuestion, Studio, Tone, dialogs, files, view};
use crate::agent::{Act, Body, Choosing, Finished, Link, Made, Pic, Want, art, popup};
use crate::i18n::{tr, trf};
use crate::panels::Intent;
use crate::theme::tokens;
use crate::widgets;
use crate::workspace::{self, Pane};

/// After this many changes by hand, and this long a pause, it may suggest something.
const EDITS: usize = 4;
const PAUSE: Duration = Duration::from_secs(8);
/// The shortest time between two suggestions.
const REST: Duration = Duration::from_secs(150);

impl Studio {
    /// Lets NeoAgent think with this model instead of a service: for demonstrations and tests.
    /// `id` says whose prices to reckon with.
    pub fn use_model(&mut self, ctx: &egui::Context, name: &str, id: &str, model: Box<dyn Model>) {
        self.panels.agent.use_model(ctx, name, id, model);
    }

    /// NeoAgent as the studio knows it.
    pub fn neoagent(&self) -> &crate::agent::AgentState {
        &self.panels.agent
    }

    pub(super) fn agent(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Ask(w) => self.ask_agent(ctx, w),
            Act::Take(id, i) => self.take(ctx, id, i),
            Act::Undo(id) => self.switch_change(id, false),
            Act::Redo(id) => self.switch_change(id, true),
            Act::Amount(id, k) => self.set_amount(id, k),
            Act::Block(path, at) => {
                self.select(path.clone());
                self.panels.agent.open_popup(path, at);
            }
            Act::PickReference => self.pick_reference(),
            Act::Connect => self.panels.agent.connect(ctx),
            Act::Disconnect => {
                self.panels.agent.disconnect();
                self.notify(Tone::Done, tr("Disconnected. The key is gone from this computer."));
            }
            Act::UseModel(id) => self.panels.agent.choose_model(id),
            Act::Stop => self.panels.agent.stop(),
        }
    }

    fn pick_reference(&mut self) {
        let window = rfd::FileDialog::new().add_filter(tr("Pictures"), &files::PICTURES);
        self.ask_file(FileQuestion::Open, window, |s, _, p| match files::read_picture(&p) {
            Ok(img) => {
                let img = Arc::new(img.downscale(900));
                s.panels.agent.reference = Some((files::file_name(&p), Arc::clone(&img), Pic::new(img)));
            }
            Err(e) => s.notify(Tone::Problem, e),
        });
    }

    fn ask_agent(&mut self, ctx: &egui::Context, want: Want) {
        let a = &mut self.panels.agent;
        self.dialogs.welcome = false;
        if !want.popup {
            workspace::show(&mut self.layout, Pane::Agent);
        }
        if a.link != Link::Ready {
            workspace::show(&mut self.layout, Pane::Agent);
            return;
        }
        if a.is_busy() {
            self.notify(Tone::Info, tr("NeoAgent is still at work on your last request"));
            return;
        }
        if a.needs_consent() {
            a.consent = Some(want);
            return;
        }
        // The large pictures come where the photo is.
        if !want.popup && want.is_choice() {
            workspace::show(&mut self.layout, Pane::Picture);
            workspace::show(&mut self.layout, Pane::Agent);
        }
        a.ask(ctx, want, self.doc.snapshot());
    }

    // ----------------------------------------------------------------------------------------
    // What comes back

    pub(super) fn poll_agent(&mut self, ctx: &egui::Context) {
        let a = &mut self.panels.agent;
        let next = a.next_peek.take();
        if a.peek.is_some() != next.is_some() {
            ctx.request_repaint();
        }
        a.peek = next;
        let (done, notices) = a.poll();
        for n in notices {
            self.notify(Tone::Info, n);
        }
        for f in done {
            self.finished(ctx, f);
        }
        if self.agent_rev != self.doc.look_rev() {
            self.agent_rev = self.doc.look_rev();
            self.agent_quiet = Instant::now();
            self.panels.agent.follow(&self.doc.snapshot());
        }
        self.suggest(ctx);
        if std::mem::take(&mut self.panels.agent.changed)
            && let Err(e) = self.panels.agent.store.save(&self.home)
        {
            self.notify(Tone::Problem, e);
        }
    }

    /// With the switch on, asks for an idea once the person pauses.
    fn suggest(&mut self, ctx: &egui::Context) {
        let a = &mut self.panels.agent;
        let rested = a.suggested.is_none_or(|t| t.elapsed() > REST);
        let may = a.store.suggests && a.link == Link::Ready && !a.is_busy() && a.stage.is_none() && a.popup.is_none();
        if !may || a.edits < EDITS || !rested || a.needs_consent() || self.doc.is_blank() || self.dialogs.is_open() {
            return;
        }
        let quiet = self.agent_quiet.elapsed();
        if quiet < PAUSE {
            ctx.request_repaint_after(PAUSE - quiet);
            return;
        }
        a.suggested = Some(Instant::now());
        a.ask(ctx, Want { wish: Wish::Suggest, popup: false }, self.doc.snapshot());
    }

    fn finished(&mut self, ctx: &egui::Context, f: Finished) {
        let Finished { want, cost, learned, result } = f;
        match result {
            Ok(Card::Options(card)) => {
                let large = !want.popup;
                let pics = card.choices.iter().map(|c| Pic::new(Arc::clone(&c.image))).collect();
                let was = Pic::new(Arc::clone(&card.was));
                let id = self.panels.agent.add(want, Body::Options(Box::new(Choosing { card, was, pics, taken: None })), cost, learned);
                if large {
                    self.panels.agent.stage = Some(id);
                }
            }
            Ok(Card::Change(card)) => {
                self.make(ctx, want, *card, cost, learned);
            }
            Ok(Card::Answer(a)) => {
                self.panels.agent.add(want, Body::Answer(a), cost, learned);
            }
            // The person stopped it, and knows; a suggestion nobody waited for fails quietly.
            Err(Failure::Stopped) => {}
            Err(_) if want.wish == Wish::Suggest => {}
            Err(e) => {
                self.panels.agent.add(want, Body::Problem(e), cost, learned);
            }
        }
    }

    /// Makes choice `i` of card `id` the look.
    fn take(&mut self, ctx: &egui::Context, id: u64, i: usize) {
        let now = Version(self.doc.snapshot());
        let Some(e) = self.panels.agent.entry_mut(id) else { return };
        let want = e.want.clone();
        let Body::Options(c) = &mut e.body else { return };
        let Some(choice) = c.card.choices.get(i) else { return };
        let again = c.taken.is_some();
        c.taken = Some(i);
        let mut change = Change::choosing(choice, c.card.base.clone(), Arc::clone(&c.card.was), c.card.next.clone());
        let others: Vec<&str> = c.card.choices.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, x)| x.title.as_str()).collect();
        let news = format!("chose \"{}\" over {}", choice.title, others.join(" and "));
        if again && !choice.fresh {
            // A second choice from the same card takes the place of the first.
            if let Some(last) = self.panels.agent.entries.iter().find_map(|e| match &e.body {
                Body::Change(m) if m.on && now.same(&m.last) => Some(m.card.before.clone()),
                _ => None,
            }) {
                change.before = last;
            }
        }
        self.panels.agent.tell(news);
        self.panels.agent.stage = None;
        let build = !want.popup && change.fresh;
        self.make(ctx, want, change, 0.0, Vec::new());
        if build && let Some(Body::Change(m)) = self.panels.agent.entries.first().map(|e| &e.body) {
            let change = m.card.clone();
            self.panels.agent.show_building(ctx, &change);
        }
    }

    /// Puts a change on the look and adds its card.
    fn make(&mut self, ctx: &egui::Context, want: Want, mut card: Change, cost: f64, learned: Vec<String>) {
        let now = Version(self.doc.snapshot());
        let base = card.before.clone();
        let wanted = card.after.nodes();
        // What the person did meanwhile stays, unless this is a look of its own.
        let first = base.0.node(LOOK).is_none_or(|n| n.inputs().is_empty()) && now.same(&base);
        let nodes = if card.fresh || first {
            // A new look goes by the name it was shown under.
            let named = |mut n: Node| {
                if n.id == LOOK {
                    n.name.clone_from(&card.title);
                }
                n
            };
            wanted.into_iter().map(named).collect()
        } else if now.same(&base) {
            wanted
        } else {
            merge::merge(&base.nodes(), &now.nodes(), &wanted).unwrap_or(wanted)
        };
        let why = if card.why.is_empty() { want.said() } else { card.why.clone() };
        if let Err(e) = self.doc.adopt(nodes, &card.title, &why) {
            self.notify(Tone::Problem, super::sentence(&e.to_string()));
            return;
        }
        if card.fresh {
            self.fresh_look();
            workspace::show(&mut self.layout, Pane::Agent);
        }
        self.after_change();
        card.after = Version(self.doc.snapshot());
        if !now.same(&base) {
            card.before = now;
            card.moved = neodag::diff::differences(&card.before.0, &card.after.0);
        }
        let made = Made {
            was: Pic::new(Arc::clone(&card.was)),
            pic: Pic::new(Arc::clone(&card.image)),
            on: true,
            here: true,
            amount: 1.0,
            last: card.after.clone(),
            card,
        };
        self.panels.agent.add(want, Body::Change(Box::new(made)), cost, learned);
        self.panels.agent.knows(self.doc.snapshot());
        self.agent_rev = self.doc.look_rev();
        ctx.request_repaint();
    }

    /// Replaces the look by `nodes` as one step, or as part of the last one with the same `merge`.
    fn put(&mut self, title: &str, why: &str, nodes: Vec<Node>, merge: Option<&str>) -> bool {
        let cmd = Command::LookReplace { nodes, title: title.to_owned() };
        if !self.run_group(title, &[cmd], merge) {
            return false;
        }
        self.doc.explain(why);
        self.panels.agent.knows(self.doc.snapshot());
        self.agent_rev = self.doc.look_rev();
        true
    }

    /// Takes one change back, or puts it on again; everything done since stays.
    fn switch_change(&mut self, id: u64, on: bool) {
        let now = Version(self.doc.snapshot());
        let Some(Body::Change(m)) = self.panels.agent.entry(id).map(|e| &e.body) else { return };
        if m.on == on || !m.here {
            return;
        }
        let title = m.card.title.clone();
        let last = if on { m.last.clone() } else { with_dials(m, &now) };
        // Taking back goes from the look as it left it to the look before; putting on, the other way.
        let (from, to) = if on { (&m.card.before, &last) } else { (&last, &m.card.before) };
        let nodes = if now.same(from) { Ok(to.nodes()) } else { merge::merge(&from.nodes(), &now.nodes(), &to.nodes()) };
        let nodes = match nodes {
            Ok(n) => n,
            Err(_) => {
                self.notify(Tone::Problem, tr("Too much has changed since then: go back on the timeline instead"));
                return;
            }
        };
        let label = trf(if on { "Put back: {name}" } else { "Took back: {name}" }, &[("name", &title)]);
        if !self.put(&label, "", nodes, None) {
            return;
        }
        if let Some(Body::Change(m)) = self.panels.agent.entry_mut(id).map(|e| &mut e.body) {
            (m.on, m.last) = (on, last);
        }
        self.panels.agent.knows(self.doc.snapshot());
        self.panels.agent.build = None;
        self.panels.agent.tell(if on { format!("put \"{title}\" on again") } else { format!("took back \"{title}\"") });
    }

    /// Keeps only part of a change, or goes further with it.
    fn set_amount(&mut self, id: u64, k: f64) {
        let now = Version(self.doc.snapshot());
        let Some(Body::Change(m)) = self.panels.agent.entry(id).map(|e| &e.body) else { return };
        if !m.on || !m.here {
            return;
        }
        let Ok(part) = merge::between(&m.card.before.nodes(), &m.card.after.nodes(), k) else { return };
        let nodes = if now.same(&m.last) {
            part.clone()
        } else {
            merge::merge(&m.last.nodes(), &now.nodes(), &part).unwrap_or_else(|_| part.clone())
        };
        let title = trf("{name} at {n}%", &[("name", &m.card.title), ("n", &format!("{:.0}", k * 100.0))]);
        let why = m.card.why.clone();
        if !self.put(&title, &why, nodes, Some(&format!("agent-amount:{id}"))) {
            return;
        }
        let snapshot = self.doc.snapshot();
        let mut news = None;
        if let Some(Body::Change(m)) = self.panels.agent.entry_mut(id).map(|e| &mut e.body) {
            m.amount = k;
            m.last = Version(snapshot);
            news = Some(format!("turned \"{}\" to", m.card.title));
        }
        if let Some(start) = news {
            // Only where the drag ended counts.
            self.panels.agent.tell_again(&start, &format!("{:.0}%", k * 100.0));
        }
    }

    // ----------------------------------------------------------------------------------------
    // Windows

    pub(super) fn agent_windows(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let view = view!(self);
        popup::show(ctx, &mut self.panels.agent, &view, out);
        self.consent(ctx, out);
    }

    /// Asks before a photo leaves the computer for the first time.
    fn consent(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let a = &mut self.panels.agent;
        let Some(want) = a.consent.clone() else { return };
        let t = tokens();
        let who = match a.store.provider {
            Some(Provider::Gemini) => tr("Google's Gemini").to_owned(),
            Some(Provider::Other) => a.store.url.clone(),
            _ => tr("Anthropic's Claude").to_owned(),
        };
        let mut answer = None;
        let mut always = false;
        let close = dialogs::modal(ctx, "agent-consent", tr("Show NeoAgent this photo?"), 520.0, |ui| {
            ui.horizontal_top(|ui| {
                if let Some(pic) = &a.photo.pic {
                    let h = 116.0;
                    let (r, _) = ui.allocate_exact_size(vec2((h * pic.aspect()).min(190.0), h), Sense::hover());
                    widgets::cover(ui.painter(), pic.tex(ui.ctx()), r, 8, Color32::WHITE);
                    ui.add_space(8.0);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let text = trf(
                        "A small copy (about 1,000 pixels wide) goes to {who} with your request, so NeoAgent can see what it works on. It never gets the file, its name or where it was taken.",
                        &[("who", &who)],
                    );
                    ui.add(egui::Label::new(RichText::new(text)).wrap());
                    if a.store.provider == Some(Provider::Gemini) {
                        let text = tr("With a free Gemini key, Google may use it to improve its products, and people may see it. With a paid key it does not.");
                        ui.add(egui::Label::new(RichText::new(text).color(t.warning)).wrap());
                    }
                });
            });
            ui.add_space(6.0);
            let id = egui::Id::unique("agent-consent-always");
            always = ui.data(|d| d.get_temp(id)).unwrap_or(false);
            if ui.checkbox(&mut always, tr("Always show it my photos, without asking")).changed() {
                ui.data_mut(|d| d.insert_temp(id, always));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if art::button(ui, tr("Show It"), None, true).clicked() {
                    answer = Some(true);
                }
                let tip = tr("NeoAgent works from measurements such as light, contrast and colors. It will be less apt.");
                if widgets::pill(ui, tr("Without the Photo")).on_hover_text(tip).clicked() {
                    answer = Some(false);
                }
            });
            false
        });
        if let Some(yes) = answer {
            a.consent = None;
            a.photo.shared = Some(yes);
            if yes && always {
                a.store.photos = true;
                a.changed = true;
            }
            out.push(Intent::Agent(Act::Ask(want)));
        } else if close {
            a.consent = None;
        }
    }
}

/// The look as the change left it, with the controls it made where they stand in `now`.
fn with_dials(m: &Made, now: &Version) -> Version {
    let mut g = (*m.last.0).clone();
    for d in m.card.panel.iter().flat_map(|p| &p.dials) {
        let setting = Some(d.key.clone());
        if let Some(value) = project::value_at(&now.0, &[], setting.as_deref()) {
            // A control that is gone by now has no place to go to.
            let _ = Command::BlockValue { path: Vec::new(), setting, value: Some(value) }.apply(&mut g);
        }
    }
    Version(Arc::new(g))
}
