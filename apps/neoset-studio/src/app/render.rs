//! Everything shown that has to be rendered first: the picture through the look, what is pointed
//! at, the version compared with, the small pictures and how much each block changes.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, TextureHandle, TextureOptions};
use neodag::project::{self, LOOK, OUT};
use neodag::{Graph, MaskSource, NodeId};
use neofx::{Image, Matte};

use super::Studio;
use crate::i18n::{tr, trf};
use crate::jobs::{Meter, MeterJob, PreviewJob, Previewer, ThumbJob, Thumbnailer};
use crate::panels::picture::Quality;
use crate::panels::{Against, Path, Peek, Stage, ThumbKey};

/// Long side of the small pictures, in pixels.
const THUMB_SIDE: usize = 256;
/// Long side of the larger ones, on the start screen.
const BIG_SIDE: usize = 560;
/// Long side of the pictures blocks are measured on.
const METER_SIDE: usize = 128;
/// Blocks measured at most (the outermost first).
const METER_BLOCKS: usize = 96;
/// How long the pointer rests on something before it is rendered: passing over a shelf of
/// presets must not render them all.
const REST: Duration = Duration::from_millis(70);
/// Pictures of graphs of the views' own kept.
const OWN: usize = 160;
/// Pictures of things pointed at kept ready.
const PEEKS: usize = 16;

/// What a render of the picture shows.
#[derive(Clone, Debug, PartialEq)]
enum Scene {
    /// The look, or part of it: `path` when only some of it, or when one block is lit.
    Look {
        rev: u64,
        stage: Stage,
        path: Path,
        lit: bool,
    },
    Peek {
        rev: u64,
        at: Path,
        peek: Peek,
    },
    Before {
        rev: u64,
        version: u32,
        touched: u32,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Want {
    scene: Scene,
    picture: u64,
    quality: Quality,
}

/// The renderers and what they are working on.
pub(super) struct Render {
    main: Previewer,
    side: Previewer,
    thumbnailer: Thumbnailer,
    meter: Meter,
    key: u64,
    /// Asked of the main renderer and not back yet.
    out: HashMap<u64, Want>,
    look: Option<Want>,
    look_key: u64,
    before: Option<Want>,
    before_out: Option<(u64, Want)>,
    /// What was pointed at, and whether it is only a draft so far.
    peeks: Vec<(Want, TextureHandle, bool)>,
    /// Since when this has been pointed at.
    resting: Option<(Peek, Instant)>,
    /// The picture at the size it is shown.
    small: Option<(u64, Quality, Arc<Image>)>,
    thumb_picture: Arc<Image>,
    big_picture: Arc<Image>,
    meter_picture: Arc<Image>,
    /// What each small picture shows now.
    hashes: HashMap<ThumbKey, u64>,
    pending: HashMap<ThumbKey, u64>,
    /// What each block's and version's small picture should show, worked out once per change.
    /// With it, whether that works on the picture's subject.
    idents: HashMap<ThumbKey, (u64, bool)>,
    idents_rev: u64,
    /// Pictures of graphs of the views' own, the last asked for last.
    own: Vec<ThumbKey>,
    measured: Option<(u64, u64)>,
    changed_at: Instant,
    seen_rev: u64,
}

impl Render {
    pub(super) fn new(ctx: &egui::Context) -> Self {
        let blank = Arc::new(Image::filled(4, 4, [0.0, 0.0, 0.0, 1.0]));
        Self {
            main: Previewer::new(ctx, 768 << 20),
            side: Previewer::new(ctx, 64 << 20),
            thumbnailer: Thumbnailer::new(ctx),
            meter: Meter::new(ctx),
            key: 0,
            out: HashMap::new(),
            look: None,
            look_key: 0,
            before: None,
            before_out: None,
            peeks: Vec::new(),
            resting: None,
            small: None,
            thumb_picture: Arc::clone(&blank),
            big_picture: Arc::clone(&blank),
            meter_picture: blank,
            hashes: HashMap::new(),
            pending: HashMap::new(),
            idents: HashMap::new(),
            idents_rev: 0,
            own: Vec::new(),
            measured: None,
            changed_at: Instant::now(),
            seen_rev: 0,
        }
    }

    pub(super) fn set_picture(&mut self, picture: &Image) {
        self.thumb_picture = Arc::new(picture.downscale(THUMB_SIDE));
        self.big_picture = Arc::new(picture.downscale(BIG_SIDE));
        self.meter_picture = Arc::new(picture.downscale(METER_SIDE));
        self.small = None;
        self.hashes.clear();
        self.pending.clear();
        self.measured = None;
    }

    /// Another subject for the same picture (a matte of any size).
    pub(super) fn set_subject(&mut self, subject: Option<Arc<Matte>>) {
        for p in [&mut self.thumb_picture, &mut self.big_picture, &mut self.meter_picture] {
            *p = Arc::new((**p).clone().with_subject(subject.clone()));
        }
        if let Some((_, _, small)) = &mut self.small {
            *small = Arc::new((**small).clone().with_subject(subject));
        }
    }

    /// The identity of the picture the small ones are made from, for something that works on its
    /// subject or not.
    fn thumb_id(&self, needs_subject: bool) -> u64 {
        let p = &self.thumb_picture;
        if needs_subject { p.fp } else { p.pixels() }.rotate_left(17)
    }

    /// Lets go of the picture itself where it is shown at full size, so that changing it needs no
    /// copy.
    pub(super) fn let_go(&mut self) {
        self.small.take_if(|(_, q, _)| q.max_side().is_none());
    }

    /// A smaller copy of the picture.
    pub(super) fn small_copy(&self) -> Arc<Image> {
        Arc::clone(&self.big_picture)
    }

    pub(super) fn is_busy(&self) -> bool {
        self.main.is_busy()
    }

    /// Whether everything asked for has arrived.
    pub(super) fn is_settled(&self) -> bool {
        self.look.is_some()
            && self.out.is_empty()
            && !self.main.is_busy()
            && self.before_out.is_none()
            && self.pending.is_empty()
            && !self.meter.is_busy()
    }
}

/// Render pixels per length unit for `small`, a smaller copy of `picture`: lengths follow the
/// picture's size, so a small render shows the look in proportion.
fn scale_of(small: &Image, picture: &Image) -> f32 {
    small.width as f32 / picture.width.max(1) as f32 * neofx::look_scale(picture.width, picture.height)
}

pub(crate) fn color_image(img: &Image) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.to_rgba8())
}

fn put(ctx: &egui::Context, slot: &mut Option<TextureHandle>, name: &str, img: &Image) {
    let data = color_image(img);
    match slot {
        Some(t) => t.set(data, TextureOptions::LINEAR),
        None => *slot = Some(ctx.load_texture(name, data, TextureOptions::LINEAR)),
    }
}

impl Studio {
    /// Asks for what should be on screen, and takes what has finished.
    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        self.poll_picture(ctx);
        self.poll_before(ctx);
        self.poll_thumbs(ctx);
        self.poll_meter(ctx);
        self.poll_tasks();
    }

    /// The identity of the picture as something shown sees it: another subject changes only what
    /// works on it.
    fn seen(&self, needs_subject: bool) -> u64 {
        if needs_subject { self.picture.fp } else { self.picture.pixels() }
    }

    fn poll_picture(&mut self, ctx: &egui::Context) {
        let quality = self.panels.picture.render_quality();
        let pixels = self.picture.pixels();
        if self.render.small.as_ref().is_none_or(|(f, q, _)| *f != pixels || *q != quality) {
            let small = match quality.max_side() {
                Some(side) => Arc::new(self.picture.downscale(side)),
                None => Arc::clone(&self.picture),
            };
            put(ctx, &mut self.panels.picture.original, "original", &small);
            self.panels.picture.size = [self.picture.width, self.picture.height];
            self.render.small = Some((pixels, quality, small));
        }
        // What finished.
        if let Some(r) = self.render.main.take()
            && let Some(want) = self.render.out.remove(&r.key)
        {
            // Anything older was dropped for it.
            self.render.out.retain(|k, _| *k > r.key);
            if r.draft {
                // Something to look at; the picture itself is on its way.
                self.render.out.insert(r.key, want.clone());
            }
            match r.image {
                Ok(img) => match &want.scene {
                    Scene::Peek { .. } => {
                        let tex = ctx.load_texture("peek", color_image(&img), TextureOptions::LINEAR);
                        self.render.peeks.retain(|(w, _, _)| *w != want);
                        self.render.peeks.push((want, tex, r.draft));
                        if self.render.peeks.len() > PEEKS {
                            drop(self.render.peeks.remove(0));
                        }
                    }
                    _ if r.draft => {
                        if r.key > self.render.look_key {
                            put(ctx, &mut self.panels.picture.look, "look", &img);
                            self.panels.picture.error = None;
                        }
                    }
                    _ => {
                        if r.key > self.render.look_key {
                            put(ctx, &mut self.panels.picture.look, "look", &img);
                            self.render.look_key = r.key;
                            self.render.look = Some(want);
                            self.panels.picture.took = Some(r.took);
                            self.panels.picture.error = None;
                        }
                    }
                },
                Err(e) => {
                    self.panels.picture.error = Some(e);
                    if !matches!(want.scene, Scene::Peek { .. }) {
                        self.render.look = Some(want);
                    }
                }
            }
        }
        // What is pointed at comes first, once the pointer has rested there.
        self.panels.picture.peek = None;
        let peek = self.peek.clone();
        if self.render.resting.as_ref().map(|(p, _)| p) != peek.as_ref() {
            self.render.resting = peek.clone().map(|p| (p, Instant::now()));
        }
        if let (Some(p), Some((_, since))) = (peek, &self.render.resting) {
            let rested = since.elapsed();
            if p == Peek::Original {
                if let Some(t) = &self.panels.picture.original {
                    self.panels.picture.peek = Some((t.clone(), tr("Your picture without the look").to_owned()));
                }
            } else {
                let rev = if matches!(p, Peek::Item(_)) { self.doc.library_rev() } else { self.doc.look_rev() };
                // Where a new block would go depends on what is selected.
                let at = if matches!(p, Peek::Adding(_)) { self.sel.path.clone() } else { Path::new() };
                let needs = self.peek_needs_subject(&p);
                let want = Want { scene: Scene::Peek { rev, at, peek: p.clone() }, picture: self.seen(needs), quality };
                let shown = self.render.peeks.iter().find(|(w, _, _)| *w == want).map(|(_, tex, draft)| (tex.clone(), *draft));
                let whole = shown.as_ref().is_some_and(|(_, draft)| !draft);
                if let Some((tex, _)) = shown {
                    self.panels.picture.peek = Some((tex, self.peek_caption(&p)));
                }
                if whole {
                    // Nothing left to ask for.
                } else if rested < REST {
                    ctx.request_repaint_after(REST - rested);
                } else if needs && self.awaits_subject() {
                    // Shown as soon as there is a subject to show it with.
                    self.finder.need();
                    self.panels.picture.peek =
                        self.panels.picture.original.clone().map(|t| (t, tr("Finding the subject of your picture…").to_owned()));
                } else if !self.render.out.values().any(|w| *w == want)
                    && let Some((graph, node, without)) = self.peek_graph(&p)
                {
                    self.request(want, graph, node, without);
                    return;
                }
                if !whole {
                    // Let it finish before anything else is asked.
                    if self.render.out.values().any(|w| matches!(w.scene, Scene::Peek { .. })) {
                        return;
                    }
                }
            }
        }
        // The look itself.
        let (stage, path) = match self.stage {
            Stage::Whole => (Stage::Whole, Path::new()),
            _ if self.sel.path.is_empty() => (Stage::Whole, Path::new()),
            s => (s, self.sel.path.clone()),
        };
        let (stage, path, lit) = match &self.lit {
            Some(l) => (Stage::Whole, l.clone(), true),
            None => (stage, path, false),
        };
        let needs = lit || self.look_facts.1.subject.contains(OUT);
        if needs && self.awaits_subject() {
            self.finder.need();
            return;
        }
        let want =
            Want { scene: Scene::Look { rev: self.doc.look_rev(), stage, path: path.clone(), lit }, picture: self.seen(needs), quality };
        if self.render.look.as_ref() == Some(&want) || self.render.out.values().any(|w| *w == want) {
            return;
        }
        let look = self.doc.look();
        let (graph, without) = match (stage, lit) {
            (_, true) => (Arc::clone(look), Some(Arc::new(project::toggled(look, &path)))),
            (Stage::UpTo, _) => (Arc::new(project::until(look, &path)), None),
            (Stage::Only, _) => (Arc::new(project::alone(look, &path)), None),
            _ => (Arc::clone(look), None),
        };
        self.request(want, graph, OUT.to_owned(), without);
    }

    fn request(&mut self, want: Want, graph: Arc<Graph>, node: NodeId, without: Option<Arc<Graph>>) {
        let Some((_, _, small)) = &self.render.small else { return };
        self.render.key += 1;
        let key = self.render.key;
        let scale = scale_of(small, &self.picture);
        self.render.main.request(PreviewJob { graph, node, source: Arc::clone(small), scale, without, key });
        self.render.out.insert(key, want);
    }

    /// Whether what is pointed at works on the picture's subject.
    fn peek_needs_subject(&self, p: &Peek) -> bool {
        let look = || self.look_facts.1.subject.contains(OUT);
        let item = |id: &str| self.library_facts.1.subject.contains(id);
        let block = |path: &Path| {
            project::locate(self.doc.graph(), path).is_some_and(|x| {
                x.edge.mask.is_some_and(|m| m.source == MaskSource::Subject)
                    || self.look_facts.1.subject.contains(&x.node.id)
                    || item(&x.node.id)
            })
        };
        match p {
            Peek::Original => false,
            Peek::Item(id) => item(id),
            Peek::Adding(id) => look() || item(id),
            Peek::Version(_) => true,
            Peek::Without(path) | Peek::Lit(path) => look() || block(path),
            Peek::Look(s) => s.look.needs_subject(OUT),
        }
    }

    /// The graph and node to render for what is pointed at.
    fn peek_graph(&self, p: &Peek) -> Option<(Arc<Graph>, NodeId, Option<Arc<Graph>>)> {
        let look = self.doc.look();
        Some(match p {
            Peek::Original => return None,
            Peek::Item(id) => (Arc::clone(self.doc.library()), id.clone(), None),
            Peek::Adding(id) => {
                let mut g = self.doc.graph().clone();
                self.add_command(id).apply(&mut g).ok()?;
                (Arc::new(g), OUT.to_owned(), None)
            }
            Peek::Version(v) => (Arc::new(self.doc.version_graph(*v)?), OUT.to_owned(), None),
            Peek::Without(path) => (Arc::new(project::toggled(look, path)), OUT.to_owned(), None),
            Peek::Look(s) => (Arc::clone(&s.look), OUT.to_owned(), None),
            Peek::Lit(path) => (Arc::clone(look), OUT.to_owned(), Some(Arc::new(project::toggled(look, path)))),
        })
    }

    fn peek_caption(&self, p: &Peek) -> String {
        let g = self.doc.graph();
        match p {
            Peek::Original => String::new(),
            Peek::Item(id) => g.node(id).map(|n| tr(&n.name).to_owned()).unwrap_or_default(),
            Peek::Adding(id) => g.node(id).map(|n| trf("With {name} added", &[("name", tr(&n.name))])).unwrap_or_default(),
            Peek::Version(v) => self.doc.history.get(*v).map(crate::history::Version::title).unwrap_or_default(),
            Peek::Without(path) => {
                let on = project::locate(g, path).is_some_and(|x| x.edge.enabled);
                let name = crate::doc::block_title(g, path);
                if on { trf("Without {name}", &[("name", &name)]) } else { trf("With {name}", &[("name", &name)]) }
            }
            Peek::Look(s) => s.name.clone(),
            Peek::Lit(path) => trf("What {name} changes", &[("name", &crate::doc::block_title(g, path))]),
        }
    }

    /// The version compared with, on a renderer of its own so it never holds up the look.
    fn poll_before(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.render.side.take()
            && let Some((key, want)) = self.render.before_out.take()
        {
            if key == r.key {
                if let Ok(img) = r.image {
                    put(ctx, &mut self.panels.picture.version, "before", &img);
                }
                if r.draft {
                    self.render.before_out = Some((key, want));
                } else {
                    self.render.before = Some(want);
                }
            } else {
                self.render.before_out = Some((key, want));
            }
        }
        let Against::Version(id) = self.panels.picture.against else { return };
        if !self.panels.picture.compare {
            return;
        }
        let (Some(v), Some((_, quality, small))) = (self.doc.history.get(id), &self.render.small) else { return };
        let scene = Scene::Before { rev: self.doc.library_rev(), version: id, touched: v.touched };
        let want = Want { scene, picture: self.picture.fp, quality: *quality };
        if self.render.before.as_ref() == Some(&want) || self.render.before_out.as_ref().is_some_and(|(_, w)| *w == want) {
            return;
        }
        let Some(graph) = self.doc.version_graph(id) else { return };
        self.render.key += 1;
        let key = self.render.key;
        let scale = scale_of(small, &self.picture);
        self.render.side.request(PreviewJob {
            graph: Arc::new(graph),
            node: OUT.to_owned(),
            source: Arc::clone(small),
            scale,
            without: None,
            key,
        });
        self.render.before_out = Some((key, want));
    }

    // ----------------------------------------------------------------------------------------
    // Small pictures

    /// Whether the picture `key` has is of the picture open now.
    pub(super) fn is_fresh(&self, key: &ThumbKey) -> bool {
        self.render.hashes.contains_key(key)
    }

    /// The graph and node a small picture shows.
    fn thumb_graph(&self, key: &ThumbKey) -> Option<(Arc<Graph>, NodeId)> {
        Some(match key {
            ThumbKey::Item(id) | ThumbKey::Big(id) => (Arc::clone(self.doc.library()), id.clone()),
            ThumbKey::Block(path) if path.is_empty() => (Arc::clone(self.doc.look()), OUT.to_owned()),
            ThumbKey::Block(path) => (Arc::new(project::until(self.doc.look(), path)), OUT.to_owned()),
            ThumbKey::Version(v) => (Arc::new(self.doc.version_graph(*v)?), OUT.to_owned()),
            ThumbKey::Own(_) => return None,
        })
    }

    pub(super) fn want_thumb(&mut self, ctx: &egui::Context, key: &ThumbKey) {
        let current = matches!(key, ThumbKey::Version(v) if self.doc.history.current().is_some_and(|c| c.id == *v));
        let moving = matches!(key, ThumbKey::Block(_)) || current;
        if self.render.idents_rev != self.doc.look_rev() {
            self.render.idents_rev = self.doc.look_rev();
            let now = self.doc.history.current().map(|v| v.id);
            self.render.idents.retain(|k, _| matches!(k, ThumbKey::Version(v) if Some(*v) != now));
        }
        // While a slider moves, the picture comes first; the small ones follow when it rests.
        if moving && self.thumbs.contains_key(key) && ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }
        let mut made = None;
        let (ident, needs) = match key {
            ThumbKey::Item(id) | ThumbKey::Big(id) => match self.library_facts.1.hashes.get(id) {
                Some(h) => (*h, self.library_facts.1.subject.contains(id)),
                None => return,
            },
            _ => match self.render.idents.get(key) {
                Some(h) => *h,
                None => {
                    let Some((g, node)) = self.thumb_graph(key) else { return };
                    let h = neofx::render::structure_hashes_of(&g, &node).get(&node).copied().unwrap_or(0);
                    let ident = (h, g.needs_subject(&node));
                    self.render.idents.insert(key.clone(), ident);
                    made = Some((g, node));
                    ident
                }
            },
        };
        if needs && self.awaits_subject() {
            self.finder.need();
            return;
        }
        let hash = ident ^ self.render.thumb_id(needs);
        if self.render.hashes.get(key) == Some(&hash) || self.render.pending.get(key) == Some(&hash) {
            return;
        }
        let Some((graph, node)) = made.or_else(|| self.thumb_graph(key)) else { return };
        self.render.pending.insert(key.clone(), hash);
        // The whole look is shown large where it is about to be saved.
        let big = match key {
            ThumbKey::Big(_) => true,
            ThumbKey::Block(path) => path.is_empty(),
            _ => false,
        };
        let source = Arc::clone(if big { &self.render.big_picture } else { &self.render.thumb_picture });
        let scale = scale_of(&source, &self.picture);
        for dropped in self.render.thumbnailer.request(ThumbJob { graph, node, key: key.clone(), source, scale, hash }) {
            self.render.pending.remove(&dropped);
        }
    }

    /// A small picture of any graph. Its key says what it shows, so it is made once.
    pub(super) fn want_picture(&mut self, key: u64, graph: Arc<Graph>, node: NodeId) {
        let needs = graph.needs_subject(&node);
        if needs && self.awaits_subject() {
            self.finder.need();
            return;
        }
        let hash = key ^ self.render.thumb_id(needs);
        let key = ThumbKey::Own(key);
        // The ones asked for last are kept.
        if let Some(i) = self.render.own.iter().position(|k| *k == key) {
            self.render.own.remove(i);
        }
        self.render.own.push(key.clone());
        if self.render.own.len() > OWN {
            let old = self.render.own.remove(0);
            self.thumbs.remove(&old);
            self.render.hashes.remove(&old);
            self.render.pending.remove(&old);
        }
        if self.render.hashes.get(&key) == Some(&hash) || self.render.pending.get(&key) == Some(&hash) {
            return;
        }
        self.render.pending.insert(key.clone(), hash);
        let source = Arc::clone(&self.render.thumb_picture);
        let scale = scale_of(&source, &self.picture);
        for dropped in self.render.thumbnailer.request(ThumbJob { graph, node, key, source, scale, hash }) {
            self.render.pending.remove(&dropped);
        }
    }

    fn poll_thumbs(&mut self, ctx: &egui::Context) {
        for t in self.render.thumbnailer.take() {
            if self.render.pending.get(&t.key) != Some(&t.hash) {
                continue;
            }
            self.render.pending.remove(&t.key);
            self.render.hashes.insert(t.key.clone(), t.hash);
            let Some(img) = t.image else { continue };
            let data = color_image(&img);
            match self.thumbs.get_mut(&t.key) {
                Some(tex) => tex.set(data, TextureOptions::LINEAR),
                None => {
                    let tex = ctx.load_texture("thumb", data, TextureOptions::LINEAR);
                    self.thumbs.insert(t.key, tex);
                }
            }
        }
        // Blocks and versions that are gone take their pictures with them.
        if self.thumbs.len() > 1400 {
            let doc = &self.doc;
            let keep = |k: &ThumbKey| match k {
                ThumbKey::Item(id) | ThumbKey::Big(id) => doc.library().node(id).is_some(),
                ThumbKey::Block(p) => p.is_empty() || project::locate(doc.graph(), p).is_some(),
                ThumbKey::Version(v) => doc.history.get(*v).is_some(),
                ThumbKey::Own(_) => true,
            };
            self.thumbs.retain(|k, _| keep(k));
            self.render.hashes.retain(|k, _| keep(k));
        }
    }

    // ----------------------------------------------------------------------------------------
    // How much each block changes

    fn poll_meter(&mut self, ctx: &egui::Context) {
        let needs = self.look_facts.1.subject.contains(OUT);
        if needs && self.awaits_subject() {
            return;
        }
        let now = (self.doc.look_rev(), self.seen(needs));
        for (key, path, k) in self.render.meter.take() {
            if key == now.0 {
                self.impact.insert(path, k);
            }
        }
        if self.render.seen_rev != now.0 {
            self.render.seen_rev = now.0;
            self.render.changed_at = Instant::now();
        }
        if self.render.measured == Some(now) {
            return;
        }
        // Once things have come to rest.
        let calm = Duration::from_millis(180);
        let since = self.render.changed_at.elapsed();
        if since < calm || ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint_after(calm);
            return;
        }
        self.render.measured = Some(now);
        let mut blocks = project::places(self.doc.graph(), LOOK);
        blocks.retain(|p| project::locate(self.doc.graph(), p).is_some_and(|x| x.edge.enabled));
        blocks.sort_by_key(Vec::len);
        blocks.truncate(METER_BLOCKS);
        self.impact.retain(|p, _| blocks.contains(p));
        let source = Arc::clone(&self.render.meter_picture);
        let scale = scale_of(&source, &self.picture);
        self.render.meter.request(MeterJob { look: Arc::clone(self.doc.look()), blocks, source, scale, key: now.0 });
    }

    fn poll_tasks(&mut self) {
        let mut finished = Vec::new();
        self.tasks.retain(|t| match t.poll() {
            Some(r) => {
                finished.push(r);
                false
            }
            None => true,
        });
        for r in finished {
            match r {
                Ok(text) => self.notify(super::Tone::Done, text),
                Err(e) => self.notify(super::Tone::Problem, e),
            }
        }
    }
}
