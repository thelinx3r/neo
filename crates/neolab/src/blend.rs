//! Look blending: two looks on a pad, mixed by dragging.
//!
//! Fading one finished picture over another gives a double exposure. So the two looks are not
//! faded: they are **worked in sequence**, the second drawing over what the first one made, and
//! each keeps its full character through the middle of the pad. And because a look is two things
//! at once, what it does to *form* (dots, brush strokes, glass, tape) and what it does to
//! *colour*, those two travel separately:
//!
//! - along **style** the drawing goes from the first look to the second;
//! - along **colours** the palette does.
//!
//! The four corners are therefore exact pictures: the first look, the second look, the first
//! look's drawing in the second one's colours, and the other way round.
//!
//! A blend is an ordinary look: a block for each side, and two controls (*Style*, *Colours*) that
//! stay when it is opened, so it can be moved between its two parents for ever.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use neodag::graph::{Binding, BlendMode, Edge, EdgeId, Graph, Link, Mode, Node, NodeId, NodeKind, Origin, resolve, resolve_opacity};
use neodag::{Category, ParamSpec, Params, Value, catalog, project};
use neofx::color::smoothstep;
use neofx::{Image, Renderer};

use crate::sight::{self, Palette, Sight};
use crate::{Result, each, is_frame, picture, picture_of};

/// The control that moves a blend's drawing between its two looks.
pub const STYLE: &str = "style";
/// The control that moves a blend's palette between its two looks.
pub const COLOURS: &str = "colours";

/// A look whose colours follow from its tones at least this well hands on a palette; below it,
/// the photo's own colours show through and are what makes the look.
const PALETTE_FIT: f32 = 0.55;
/// The places tried for a start: how far from the first look's drawing to the second's, and the
/// same for the colours.
const STARTS: [f64; 3] = [0.36, 0.5, 0.64];
const COLOUR_STARTS: [f64; 3] = [0.0, 0.5, 1.0];
/// Pictures are measured at this size.
const MEASURE_SIDE: usize = 220;

/// Operations that change colours only, pixel by pixel, so they can be laid over any drawing.
const RECOLOUR: &[&str] = &["hue_band", "color_splash", "ramp", "palette_map"];
/// Operations that move the picture's contents. Half of one is two pictures at once, so these
/// come and go quickly instead of fading.
const MOVES: &[&str] =
    &["mirror", "kaleidoscope", "vortex", "pinch", "polar_wrap", "tiles", "lens_distortion", "wave_warp", "noise_warp", "echo"];

/// One of the two looks.
#[derive(Clone, Debug)]
pub(crate) struct Side {
    id: NodeId,
    name: String,
    /// The look without the frame at its end, when it has one.
    body: Node,
    /// Blocks of the body that had to be changed to take the frame off, innermost first.
    parts: Vec<Node>,
    /// Whether `body` is the look itself.
    whole: bool,
    frame: Vec<Edge>,
    /// Its colours, as something to lay over another drawing.
    colours: Colours,
    moves: bool,
    /// How late in a pipeline it works: the later one draws on top.
    lateness: f32,
}

#[derive(Clone, Debug)]
enum Colours {
    /// Each tone has its colour.
    Palette(Palette),
    /// What the look does to the photo's own colours (nothing, when empty).
    Photo(Vec<Edge>),
}

/// Two looks, ready to be mixed.
#[derive(Clone, Debug)]
pub struct Blend {
    a: Side,
    b: Side,
    /// Whether the second look draws over the first.
    b_on_top: bool,
    start: At,
}

/// Where a blend stands between its looks, `0..=1` each way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At {
    pub style: f64,
    pub colours: f64,
}

impl At {
    /// The first look exactly.
    pub const FIRST: At = At { style: 0.0, colours: 0.0 };
    /// The second look exactly.
    pub const SECOND: At = At { style: 1.0, colours: 1.0 };
    /// The first look's drawing in the second one's colours.
    pub const FIRST_RECOLOURED: At = At { style: 0.0, colours: 1.0 };
    /// The second look's drawing in the first one's colours.
    pub const SECOND_RECOLOURED: At = At { style: 1.0, colours: 0.0 };
    pub const MIDDLE: At = At { style: 0.5, colours: 0.5 };

    /// The place of a point on the pad. The pad has the first look at its left end, the second at
    /// its right, so dragging across (`across` in `0..=1`) goes from one to the other; `up` in
    /// `-1..=1` swaps their colours: at the top the second look's drawing wears the first one's
    /// colours, at the bottom the first look's drawing wears the second one's.
    pub fn on_pad(across: f64, up: f64) -> At {
        let (x, y) = (across.clamp(0.0, 1.0), up.clamp(-1.0, 1.0) / 2.0);
        At { style: (x + y).clamp(0.0, 1.0), colours: (x - y).clamp(0.0, 1.0) }
    }

    /// The point on the pad for this place: the inverse of [`At::on_pad`].
    pub fn pad(self) -> (f64, f64) {
        ((self.style + self.colours) / 2.0, self.style - self.colours)
    }
}

impl Blend {
    /// Prepares the presets `a` and `b` of `library`, measured on `photo` (a small copy is made).
    pub fn new(library: &Graph, a: &str, b: &str, photo: &Image, renderer: &mut Renderer) -> Result<Self> {
        let small = Arc::new(photo.downscale(MEASURE_SIDE));
        let mut blend = Self::between(Side::first(library, a, &small, renderer)?, Side::second(library, b, &small, renderer)?);
        blend.find_start(library, &small)?;
        Ok(blend)
    }

    /// Tries the places around the middle, with either look on top, and starts at the best: some
    /// looks lose the picture when they work on another one's result, and halfway between two
    /// palettes there is sometimes only mud.
    fn find_start(&mut self, library: &Graph, photo: &Arc<Image>) -> Result<()> {
        let mut tries = Vec::new();
        for (usual, style, colours) in
            [true, false].into_iter().flat_map(|o| STARTS.into_iter().flat_map(move |s| COLOUR_STARTS.map(|c| (o, s, c))))
        {
            let b_on_top = self.b_on_top == usual;
            let at = At { style, colours };
            tries.push((at, b_on_top, Self { b_on_top, ..self.clone() }.look(library, at)?));
        }
        let ends = [At::FIRST, At::SECOND].map(|at| self.look(library, at));
        let never = AtomicBool::new(false);
        let see = |r: &mut Renderer, look: &Graph| picture(look, photo, r).ok().map(|p| (sight::likeness(photo, &p), Sight::of(&p)));
        let [a, b] = ends.map(|look| look.ok().and_then(|l| see(&mut Renderer::default(), &l)));
        let seen = each(&tries, &never, |r, (_, _, look)| see(r, look))?;
        let score = |(likeness, s): &(f32, Sight), at: At| {
            // Both looks must be in it, and neither of them alone.
            let apart = [&a, &b].into_iter().flatten().map(|(_, end)| s.distance(end)).fold(1.0f32, f32::min);
            let colourful = smoothstep(0.02, 0.1, s.colourfulness());
            let off = ((at.style - 0.5).abs() + 0.25 * (at.colours - 0.5).abs()) as f32;
            s.presence
                * (0.2 + 0.8 * likeness)
                * (0.35 + 0.65 * smoothstep(0.1, 0.55, apart))
                * (0.75 + 0.25 * colourful)
                * (1.0 - 0.5 * off)
        };
        let best = tries.iter().zip(&seen).filter_map(|((at, top, _), s)| Some((score(s.as_ref()?, *at), *at, *top)));
        if let Some((_, at, top)) = best.max_by(|x, y| x.0.total_cmp(&y.0)) {
            (self.start, self.b_on_top) = (at, top);
        }
        Ok(())
    }

    /// The place on the pad where the two make the best picture.
    pub fn start(&self) -> At {
        self.start
    }

    /// A blend of two prepared sides, in the usual order.
    pub(crate) fn between(a: Side, b: Side) -> Self {
        let b_on_top = b.lateness >= a.lateness;
        Self { a, b, b_on_top, start: At::MIDDLE }
    }

    /// The names of the two looks.
    pub fn names(&self) -> (&str, &str) {
        (&self.a.name, &self.b.name)
    }

    /// Whether the second look draws over the first (chosen by what the looks do; see
    /// [`Blend::swap_order`]).
    pub fn second_on_top(&self) -> bool {
        self.b_on_top
    }

    /// Lets the other look draw on top. The four corners stay the same.
    pub fn swap_order(&mut self) {
        self.b_on_top = !self.b_on_top;
    }

    /// The blend as a look: a project of its own (see [`project::extract`]).
    pub fn look(&self, library: &Graph, at: At) -> Result<Graph> {
        let mut g = project::library(library);
        let id = self.insert(&mut g)?;
        project::open(&mut g, &id)?;
        let mut look = project::extract(&g);
        // The blend was a node only for a moment: nothing may point back at it.
        forget_missing(&mut look, library);
        set(&mut look, at)?;
        Ok(look)
    }

    /// Adds the blend to `g` as a node. Returns its id.
    fn insert(&self, g: &mut Graph) -> Result<NodeId> {
        let (a, b) = (&self.a, &self.b);
        let first = self.group(g, a, b, (0.0, 1.0))?;
        let second = self.group(g, b, a, (1.0, 0.0))?;
        let mut n = Node::composite(&g.fresh_node_id("user", "blend"), &format!("{} × {}", a.name, b.name), Mode::Chain);
        let side = |id: &str, s: &Side, first: bool| {
            // Both are at full strength through the middle; a look that moves things snaps.
            let (off, on) = if s.moves { (-1.0, 9.0) } else { (0.0, MIDDLE_STRENGTH * 2.0) };
            let (from, to) = if first { (on, off) } else { (off, on) };
            let mut e = Edge::to(id);
            e.opacity = follow(STYLE, from, to);
            e.values.insert(COLOURS.into(), Binding::Link(Link::direct(COLOURS)));
            e
        };
        let mut inputs = vec![side(&first, a, true), side(&second, b, false)];
        if !self.b_on_top {
            inputs.reverse();
        }
        // A frame is there or it is not: they change places just past the middle.
        for (s, from, to) in [(a, 17.5, -15.5), (b, -16.5, 16.5)] {
            inputs.extend(s.frame.iter().map(|e| Edge { opacity: follow(STYLE, from, to), ..e.clone() }));
        }
        n.kind = NodeKind::Composite {
            mode: Mode::Chain,
            inputs,
            macros: vec![
                ParamSpec::number(STYLE, "Style", 0.0, 1.0, 0.5)
                    .help(&format!("The drawing: {} at the left, {} at the right", a.name, b.name)),
                ParamSpec::number(COLOURS, "Colours", 0.0, 1.0, 0.5)
                    .help(&format!("The palette: {} at the left, {} at the right", a.name, b.name)),
            ],
        };
        n.family = "Blend".into();
        n.tags = vec!["blend".into()];
        n.description = format!("{} and {}, blended.", a.name, b.name);
        n.origin = Origin::User;
        Ok(g.insert(n)?)
    }

    /// The block of one side: its drawing, with the other side's colours over it as far as the
    /// colours control says (`strength` at the control's two ends).
    fn group(&self, g: &mut Graph, own: &Side, other: &Side, strength: (f64, f64)) -> Result<NodeId> {
        let body = own.insert(g)?;
        let mut n = Node::composite(&g.fresh_node_id("user", &format!("{} side", own.name)), &own.name, Mode::Chain);
        let mut inputs = vec![Edge::to(&body)];
        let mut mode = Mode::Chain;
        let mut colours = Node::composite(&g.fresh_node_id("user", "colours"), &format!("Colours of {}", other.name), Mode::Chain);
        colours.description = format!("The colours of {}, laid over the drawing of {}.", other.name, own.name);
        let mut blend = BlendMode::Normal;
        let over: Vec<Edge> = match &other.colours {
            Colours::Palette(p) => vec![ramp(p)],
            Colours::Photo(steps) if own.moves => steps.clone(),
            Colours::Photo(steps) => {
                // The colours of the picture underneath, on the lights and darks of the drawing.
                (mode, blend) = (Mode::Mix, BlendMode::Color);
                if steps.is_empty() { vec![Edge::to("g.exposure").set("ev", 0.0)] } else { steps.clone() }
            }
        };
        if !over.is_empty() {
            colours.inputs_mut().into_iter().for_each(|v| v.clone_from(&over));
            let id = g.insert(colours)?;
            let mut e = Edge::to(&id).blend(blend);
            e.opacity = follow(COLOURS, strength.0, strength.1);
            inputs.push(e);
        }
        n.kind = NodeKind::Composite {
            mode,
            inputs,
            macros: vec![ParamSpec::number(COLOURS, "Colours", 0.0, 1.0, 0.5).help("Whose colours it wears")],
        };
        n.description = own.body.description.clone();
        n.family.clone_from(&own.body.family);
        Ok(g.insert(n)?)
    }
}

/// Takes out what a look says about nodes that `library` does not have.
pub(crate) fn forget_missing(look: &mut Graph, library: &Graph) {
    let gone: Vec<NodeId> =
        project::nodes(look).filter(|n| n.based_on.as_deref().is_some_and(|b| library.node(b).is_none())).map(|n| n.id.clone()).collect();
    for id in gone {
        if let Some(n) = look.node_mut(&id) {
            n.based_on = None;
        }
    }
}

/// What can be put on the pad.
#[derive(Clone, Debug)]
pub enum Pick {
    /// A node of the library.
    Preset(NodeId),
    /// A look of its own (see [`project::extract`]).
    Look(Arc<Graph>),
}

impl Pick {
    /// What it is called.
    pub fn name(&self, library: &Graph) -> String {
        let (g, id): (&Graph, &str) = match self {
            Pick::Preset(id) => (library, id),
            Pick::Look(look) => (look, project::LOOK),
        };
        g.node(id).map(|n| n.name.clone()).unwrap_or_default()
    }

    /// Its node in `g`, a copy of the library it may be added to.
    fn settle(&self, g: &mut Graph) -> Result<NodeId> {
        let look = match self {
            Pick::Preset(id) => return Ok(id.clone()),
            Pick::Look(look) => look,
        };
        let name = Some(self.name(g)).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Look".into());
        *g = project::combine(g, look);
        let id = project::save(g, &[], &project::Save { name, ..Default::default() })?;
        *g = project::library(g);
        Ok(id)
    }
}

/// Mixes two picks: the look to open, where the two make the best picture (see [`Blend::start`]).
pub fn mix(library: &Graph, first: &Pick, second: &Pick, photo: &Image, renderer: &mut Renderer) -> Result<Graph> {
    let mut lib = project::library(library);
    let (a, b) = (first.settle(&mut lib)?, second.settle(&mut lib)?);
    let blend = Blend::new(&lib, &a, &b, photo, renderer)?;
    let mut look = blend.look(&lib, blend.start())?;
    forget_missing(&mut look, library);
    Ok(look)
}

/// The two looks inside an open blend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    /// The blocks of the first and the second look.
    pub blocks: [EdgeId; 2],
    pub names: [String; 2],
    /// Which of the two draws over the other.
    pub on_top: usize,
}

/// Finds the two looks of an open blend. `None` when it is not one (any more).
pub fn sides(look: &Graph) -> Option<Sides> {
    let root = look.node(project::LOOK).filter(|n| n.family == "Blend")?;
    let mut found: [Option<(usize, &Edge)>; 2] = [None, None];
    for (i, e) in root.inputs().iter().enumerate() {
        // Frames follow the style too, but have no colours of their own.
        let coloured = matches!(e.values.get(COLOURS), Some(Binding::Link(l)) if l.macro_key == COLOURS);
        let Binding::Link(l) = &e.opacity else { continue };
        if coloured && l.macro_key == STYLE {
            let slot = &mut found[usize::from(l.to > l.from)];
            slot.is_none().then(|| *slot = Some((i, e)));
        }
    }
    let [Some((i, a)), Some((j, b))] = found else { return None };
    let name = |e: &Edge| look.node(&e.source).map(|n| project::block_name(e, n).to_owned());
    Some(Sides { blocks: [a.id, b.id], names: [name(a)?, name(b)?], on_top: usize::from(j > i) })
}

/// One of the two looks of an open blend (0 or 1), on its own again.
pub fn side(look: &Graph, which: usize) -> Option<Graph> {
    let name = sides(look)?.names.into_iter().nth(which)?;
    let mut one = look.clone();
    set(&mut one, if which == 0 { At::FIRST } else { At::SECOND }).ok()?;
    let n = one.node_mut(project::LOOK)?;
    n.name = name;
    n.family.clear();
    Some(one)
}

/// The places of `n` × `n` pictures that cover the pad: styles side by side, colours row by row.
pub fn places(n: usize) -> Vec<At> {
    let at = |i: usize| i as f64 / n.saturating_sub(1).max(1) as f64;
    (0..n * n).map(|i| At { style: at(i % n), colours: at(i / n) }).collect()
}

/// One square picture of the whole pad, `side` pixels wide: the middle of the photo, with every
/// point as the pad mixes there. `pictures` are of the [`places`] on the pad, all of one size.
pub fn chart(pictures: &[Arc<Image>], side: usize) -> Option<Image> {
    let n = pictures.len().isqrt();
    let (w, h) = pictures.first().map(|p| (p.width as f32, p.height as f32))?;
    if n < 2 || n * n != pictures.len() || pictures.iter().any(|p| (p.width as f32, p.height as f32) != (w, h)) {
        return None;
    }
    let part = w.min(h);
    let mut data = Vec::with_capacity(side * side);
    for (j, i) in (0..side * side).map(|k| (k / side, k % side)) {
        let (u, v) = ((i as f32 + 0.5) / side as f32, (j as f32 + 0.5) / side as f32);
        let at = At::on_pad(f64::from(u), f64::from(1.0 - 2.0 * v));
        let cell = |x: f64| {
            let x = x as f32 * (n - 1) as f32;
            let i = (x as usize).min(n - 2);
            (i, x - i as f32)
        };
        let ((s, ks), (c, kc)) = (cell(at.style), cell(at.colours));
        let (x, y) = ((w - part) / 2.0 + u * part - 0.5, (h - part) / 2.0 + v * part - 0.5);
        let mut px = [0.0f32; 4];
        for (ds, dc, k) in [(0, 0, (1.0 - ks) * (1.0 - kc)), (1, 0, ks * (1.0 - kc)), (0, 1, (1.0 - ks) * kc), (1, 1, ks * kc)] {
            if k > 0.0 {
                let q = pictures[(c + dc) * n + s + ds].sample(x, y);
                px.iter_mut().zip(q).for_each(|(p, q)| *p += k * q);
            }
        }
        data.push(px);
    }
    Some(Image::from_pixels(side, side, data))
}

/// How strong each side is in the middle of the pad.
const MIDDLE_STRENGTH: f64 = 0.85;

fn follow(key: &str, from: f64, to: f64) -> Binding {
    Binding::Link(Link { macro_key: key.to_owned(), from, to, curve: Default::default() })
}

/// Moves a blend that is open as a look. Fast enough to call while a person drags.
pub fn set(look: &mut Graph, at: At) -> Result<()> {
    project::set_macro_value(look, project::LOOK, STYLE, &Value::Num(at.style.clamp(0.0, 1.0)))?;
    project::set_macro_value(look, project::LOOK, COLOURS, &Value::Num(at.colours.clamp(0.0, 1.0)))?;
    Ok(())
}

/// Where an open look stands on its pad (`None` when it is not a blend).
pub fn place(look: &Graph) -> Option<At> {
    let v = |k| project::value_at(look, &[], Some(k)).and_then(|v| v.as_f64());
    sides(look)?;
    Some(At { style: v(STYLE)?, colours: v(COLOURS)? })
}

fn ramp(p: &Palette) -> Edge {
    p.stops.iter().enumerate().fold(Edge::to("g.ramp"), |e, (i, c)| e.value(&format!("c{}", i + 1), Value::Color(*c)))
}

impl Side {
    pub(crate) fn first(g: &Graph, id: &str, photo: &Arc<Image>, r: &mut Renderer) -> Result<Self> {
        Self::new(g, id, "first", photo, r)
    }

    pub(crate) fn second(g: &Graph, id: &str, photo: &Arc<Image>, r: &mut Renderer) -> Result<Self> {
        Self::new(g, id, "second", photo, r)
    }

    /// `which` names the side in the ids of its private parts.
    fn new(g: &Graph, id: &str, which: &str, photo: &Arc<Image>, r: &mut Renderer) -> Result<Self> {
        let node = g.node(id).cloned().ok_or_else(|| neodag::Error::NoNode(id.to_owned()))?;
        let values = Params::defaults(node.settings());
        let mut body = node.clone();
        let (mut frame, mut parts) = (Vec::new(), Vec::new());
        let part = |n: usize| g.fresh_node_id("user", &format!("{which} part {n}"));
        if node.is_genesis() {
            body = Node::composite("", &node.name, Mode::Chain);
            body.inputs_mut().into_iter().for_each(|v| v.push(Edge::to(id)));
        } else {
            split_frame(g, &mut body, &values, &mut frame, &mut parts, &part);
        }
        let whole = frame.is_empty() && !node.is_genesis();
        if !whole {
            body.id = part(parts.len());
            body.based_on = None;
        }
        let ops = g.genesis_ops(id);
        let stages: Vec<f32> = ops.iter().filter_map(|o| catalog().get(o)).map(|s| lateness(s.category)).collect();
        let lateness = stages.iter().sum::<f32>() / stages.len().max(1) as f32;
        let moves = ops.iter().any(|o| MOVES.contains(&o.as_str()));
        let mut side =
            Self { id: id.to_owned(), name: node.name, body, parts, whole, frame, colours: Colours::Photo(Vec::new()), moves, lateness };
        // The palette is read from the look without its frame: paper is not one of its colours.
        let mut bare = g.clone();
        let drawing = side.insert(&mut bare)?;
        let p = sight::palette(&*picture_of(&bare, &drawing, photo, r)?);
        side.colours = if p.fit >= PALETTE_FIT {
            Colours::Palette(p)
        } else {
            let mut steps = Vec::new();
            recolours(g, &side.body, &values, &mut steps);
            Colours::Photo(steps)
        };
        Ok(side)
    }

    /// Adds the look, without its frame, to `g`. Returns its node.
    fn insert(&self, g: &mut Graph) -> Result<NodeId> {
        if self.whole {
            return Ok(self.id.clone());
        }
        for p in &self.parts {
            g.insert(p.clone())?;
        }
        Ok(g.insert(self.body.clone())?)
    }
}

/// Where a kind of effect belongs when two looks are worked one after the other: what moves the
/// picture first, then paint and ink, then what is cut out of it, then what a screen or a tape does to the result.
fn lateness(c: Category) -> f32 {
    match c {
        Category::Distort => 0.0,
        Category::Light | Category::Color => 2.0,
        Category::Optics | Category::Generate => 2.5,
        Category::Stylize => 3.0,
        Category::Film => 3.5,
        Category::Print => 4.0,
        // What is cut out is the finished picture, paint, ink and all.
        Category::Cutout => 4.25,
        Category::Glitch => 4.5,
    }
}

/// Takes the frame off the end of a chain, however deep it sits. The frame's settings are fixed at
/// the values they have; a block that ended in it is replaced by one of `parts` that does not.
fn split_frame(g: &Graph, node: &mut Node, values: &Params, frame: &mut Vec<Edge>, parts: &mut Vec<Node>, part: &impl Fn(usize) -> NodeId) {
    if node.mode() != Mode::Chain {
        return;
    }
    let macros = node.settings().to_vec();
    while node.inputs().len() > 1 {
        let Some(e) = node.inputs().last().cloned() else { return };
        let plain = e.enabled && e.blend == BlendMode::Normal && e.mask.is_none() && resolve_opacity(&e, &macros, values) > 0.999;
        let Some(source) = g.node(&e.source).filter(|_| plain) else { return };
        let inner = resolve(source, &e, &macros, values);
        if is_frame(g, &e.source) {
            let mut f = Edge::to(&e.source);
            f.values = inner.0.into_iter().map(|(k, v)| (k, Binding::Const(v))).collect();
            frame.insert(0, f);
            node.inputs_mut().into_iter().for_each(|v| {
                v.pop();
            });
            continue;
        }
        let (mut without, before) = (source.clone(), frame.len());
        split_frame(g, &mut without, &inner, frame, parts, part);
        if frame.len() > before {
            without.id = part(parts.len());
            without.based_on = None;
            if let Some(last) = node.inputs_mut().and_then(|v| v.last_mut()) {
                last.source.clone_from(&without.id);
            }
            parts.push(without);
        }
        return;
    }
}

/// The steps of a look that only change colours, in order, with their settings fixed.
fn recolours(g: &Graph, node: &Node, values: &Params, out: &mut Vec<Edge>) {
    let only_colour =
        |id: &str| g.genesis_ops(id).iter().all(|o| neofx::ops::POINTWISE.contains(&o.as_str()) || RECOLOUR.contains(&o.as_str()));
    for e in node.inputs().iter().filter(|e| e.enabled) {
        let Some(source) = g.node(&e.source) else { continue };
        let inner = resolve(source, e, node.settings(), values);
        if only_colour(&e.source) {
            let mut c = e.clone();
            c.id = 0;
            c.opacity = Binding::num(f64::from(resolve_opacity(e, node.settings(), values)));
            c.values = inner.0.into_iter().map(|(k, v)| (k, Binding::Const(v))).collect();
            out.push(c);
        } else if node.mode() == Mode::Chain && e.blend == BlendMode::Normal {
            recolours(g, source, &inner, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{difference, ids, photo};

    /// Pairs from all over the library, whatever presets it holds.
    fn pairs(g: &Graph) -> Vec<(NodeId, NodeId)> {
        let ids = ids(g);
        (0..8).map(|i| (ids[i * 7 % ids.len()].clone(), ids[(i * 11 + 3) % ids.len()].clone())).filter(|(a, b)| a != b).collect()
    }

    #[test]
    fn each_end_of_the_pad_is_exactly_one_of_the_looks() {
        let g = neodag::stock::graph().expect("stock");
        let photo = photo(120);
        let mut r = Renderer::default();
        for (a, b) in pairs(&g) {
            let mut blend = Blend::new(&g, &a, &b, &photo, &mut r).expect("blend");
            for _ in 0..2 {
                for (at, id) in [(At::FIRST, &a), (At::SECOND, &b)] {
                    let look = blend.look(&g, at).expect("look");
                    look.validate().expect("valid");
                    let d = difference(
                        &picture(&look, &photo, &mut r).expect("picture"),
                        &picture_of(&g, id, &photo, &mut r).expect("picture"),
                    );
                    assert!(d < 1e-3, "{a} + {b} at {at:?} is {d} away from {id}");
                }
                blend.swap_order();
            }
        }
    }

    #[test]
    fn colours_travel_apart_from_the_drawing() {
        let g = neodag::stock::graph().expect("stock");
        let photo = photo(120);
        let mut r = Renderer::default();
        // A look all in one palette hands it to any other.
        let ids = ids(&g);
        let mut toned = ids.iter().filter(|id| {
            let p = sight::palette(&picture_of(&g, id, &photo, &mut Renderer::default()).expect("picture"));
            p.fit > 0.9
        });
        let (a, b) = (toned.next().expect("a toned preset").clone(), ids.last().expect("a preset").clone());
        let blend = Blend::new(&g, &a, &b, &photo, &mut r).expect("blend");
        let mut shot = |at| picture(&blend.look(&g, at).expect("look"), &photo, &mut r).expect("picture");
        let (first, second, second_in_first) = (shot(At::FIRST), shot(At::SECOND), shot(At::SECOND_RECOLOURED));
        let own = sight::palette(&first);
        let far = |p: &Image| {
            let q = sight::palette(p);
            (0..5).flat_map(|i| (0..3).map(move |c| (i, c))).map(|(i, c)| (own.stops[i][c] - q.stops[i][c]).abs()).sum::<f32>()
        };
        assert!(far(&second_in_first) < far(&second), "the second look moved towards the first one's palette");
        assert!(difference(&second_in_first, &first) > 0.01, "but kept its own drawing");
    }

    #[test]
    fn a_blend_stays_on_its_pad_after_it_is_opened() {
        let g = neodag::stock::graph().expect("stock");
        let photo = photo(80);
        let ids = ids(&g);
        let blend = Blend::new(&g, &ids[0], &ids[ids.len() / 2], &photo, &mut Renderer::default()).expect("blend");
        let mut look = blend.look(&g, At::MIDDLE).expect("look");
        assert_eq!(place(&look), Some(At::MIDDLE));
        let there = At::on_pad(0.25, 0.5);
        set(&mut look, there).expect("set");
        assert_eq!(place(&look), Some(there));
        assert!(
            project::nodes(&look).all(|n| n.based_on.as_deref().is_none_or(|b| g.node(b).is_some())),
            "nothing points at a node that is gone"
        );
        // Opened in a project beside the library it saves like any look.
        let mut whole = project::combine(&g, &look);
        let how = project::Save { name: "Mine".into(), ..Default::default() };
        let id = project::save(&mut whole, &[], &how).expect("save");
        whole.validate().expect("valid");
        let mut r = Renderer::default();
        let d = difference(&picture_of(&whole, &id, &photo, &mut r).expect("picture"), &picture(&look, &photo, &mut r).expect("picture"));
        assert!(d < 1e-3);
    }

    #[test]
    fn a_look_can_be_mixed_like_a_preset_and_taken_out_again() {
        let g = neodag::stock::graph().expect("stock");
        let photo = photo(120);
        let ids = ids(&g);
        let mut r = Renderer::default();
        let mut open = g.clone();
        project::open(&mut open, &ids[3]).expect("open");
        let own = Arc::new(project::extract(&open));
        let (first, second) = (Pick::Look(Arc::clone(&own)), Pick::Preset(ids[ids.len() - 4].clone()));
        let look = mix(&g, &first, &second, &photo, &mut r).expect("mix");
        look.validate().expect("valid");
        assert!(project::nodes(&look).all(|n| n.based_on.as_deref().is_none_or(|b| g.node(b).is_some())));
        let s = sides(&look).expect("two sides");
        assert_eq!(s.names, [first.name(&g), second.name(&g)]);
        let at = place(&look).expect("a place");
        assert!((0.3..0.7).contains(&at.style), "both looks are in it from the start: {at:?}");
        // Each side comes back as it was, and can be mixed with something else.
        for (i, before) in [picture(&own, &photo, &mut r), picture_of(&g, &ids[ids.len() - 4], &photo, &mut r)].into_iter().enumerate() {
            let one = side(&look, i).expect("a side");
            assert_eq!(one.node(project::LOOK).map(|n| n.name.as_str()), Some(s.names[i].as_str()));
            assert!(sides(&one).is_none(), "it is a look again, not a blend");
            let d = difference(&picture(&one, &photo, &mut r).expect("picture"), &before.expect("picture"));
            assert!(d < 1e-3, "side {i} came back {d} away");
        }
        let again = Pick::Look(Arc::new(side(&look, 1).expect("a side")));
        assert!(sides(&mix(&g, &again, &Pick::Preset(ids[8].clone()), &photo, &mut r).expect("mix")).is_some());
        // Moving a side below the other changes who draws on top, and nothing else.
        let mut turned = look.clone();
        let (top, low) = (s.blocks[s.on_top], usize::from(s.on_top == 0));
        project::relocate(&mut turned, project::LOOK, top, project::LOOK, Some(0)).expect("move");
        let t = sides(&turned).expect("still a blend");
        assert_eq!((t.on_top, t.names), (low, s.names));
    }

    #[test]
    fn the_chart_of_a_pad_shows_each_mix_at_its_place() {
        let shade = |v: f32| Arc::new(Image::filled(30, 20, [v, v, v, 1.0]));
        assert!(chart(&[shade(0.0)], 8).is_none(), "one picture is not a pad");
        // Style makes it bright, colours do nothing.
        let pictures: Vec<_> = places(3).iter().map(|at| shade(at.style as f32)).collect();
        let c = chart(&pictures, 41).expect("a chart");
        let v = |x: isize, y: isize| c.at(x, y)[0];
        assert!(v(0, 20) < 0.05 && v(40, 20) > 0.95, "the first look at the left, the second at the right");
        assert!((v(20, 20) - 0.5).abs() < 0.02);
        assert!(v(20, 0) > 0.95 && v(20, 40) < 0.05, "the second one's drawing at the top");
    }

    #[test]
    fn the_pad_has_a_look_at_each_side_and_swaps_colours_up_and_down() {
        assert_eq!(At::on_pad(0.0, 0.0), At::FIRST);
        assert_eq!(At::on_pad(1.0, 0.0), At::SECOND);
        assert_eq!(At::on_pad(0.5, 1.0), At::SECOND_RECOLOURED);
        assert_eq!(At::on_pad(0.5, -1.0), At::FIRST_RECOLOURED);
        let (x, y) = At::on_pad(0.4, 0.3).pad();
        assert!((x - 0.4).abs() < 1e-9 && (y - 0.3).abs() < 1e-9);
    }
}
