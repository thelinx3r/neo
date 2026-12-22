//! Explore by picture: a grid of nine versions of a photo. Pick the best one and nine more grow
//! around it, so a look is found by pointing, not by knowing what any effect is called.
//!
//! A fresh photo starts with nine presets that suit it and look nothing like each other. From
//! there on every grid has the current look in its middle and eight variations around it. A
//! variation is a real change to the look, and says so in a few words: *More grain*, *Colours of
//! Neon Night*, *Oil Paint instead of Halftone*, *With Torn Edge*. More are tried than are shown:
//! each is rendered small and looked at, and the grid is filled with those that keep the picture
//! readable, sit as far from the current look as was asked for, and differ from one another.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use neodag::graph::{Binding, Edge, EdgeId, Graph, Mode, Node, NodeId, Origin, resolve_opacity};
use neodag::param::ParamKind;
use neodag::project::{self, LOOK, Save};
use neodag::{Category, ParamSpec, Params, Value, controls};
use neofx::{Image, Renderer};

use crate::blend::{At, Blend, STYLE, Side, forget_missing};
use crate::dice::Dice;
use crate::sight::{self, Palette, Sight};
use crate::{Count, Error, Result, Rough, Watch, each, is_frame, picture, picture_of, presets, words};

/// Pictures in a grid.
pub const TILES: usize = 9;
/// The place of the current look in a grid that grew around one.
pub const MIDDLE: usize = TILES / 2;

/// Looks are judged on pictures of this size (their long side).
const SIDE: usize = 160;
/// Variations tried for each one shown.
const TRIES: usize = 5;
/// How far each of the variations goes, as a share of what was asked for.
const STRIDES: [f32; TILES - 1] = [1.0, 1.5, 0.8, 1.2, 1.9, 0.6, 1.0, 1.3];
/// A look with more blocks than this is not crossed with yet another preset.
const CROWDED: usize = 40;
/// A preset whose colours follow from its tones at least this well has a palette to lend.
const PALETTE_FIT: f32 = 0.6;
/// What the block that recolours a look is called, before the name of the palette's preset.
const COLOURS_OF: &str = "Colors of";
/// What the block that turns all its hues is called.
const TURNED: &str = "Turned colors";

/// A preset, seen on the photo.
#[derive(Clone, Debug)]
pub struct Seen {
    pub id: NodeId,
    pub name: String,
    pub sight: Sight,
    pub palette: Palette,
    /// How well the photo can still be recognised, `0..=1`.
    pub likeness: f32,
    /// How far it is from the untouched photo.
    pub boldness: f32,
    /// The picture all this was read from.
    pub rough: Arc<Rough>,
}

impl Seen {
    /// How well the preset suits this photo.
    fn suits(&self) -> f32 {
        let bold = neofx::color::smoothstep(0.2, 1.1, self.boldness);
        let colourful = neofx::color::smoothstep(0.02, 0.1, self.sight.colourfulness());
        self.sight.presence * (0.3 + 0.7 * self.likeness) * (0.4 + 0.6 * bold) * (0.7 + 0.3 * colourful)
    }
}

/// Every preset of the library, tried on one photo. Made once for a photo and used by every grid.
#[derive(Clone, Debug)]
pub struct Survey {
    pub presets: Vec<Seen>,
    photo: Arc<Image>,
}

impl Survey {
    /// Tries every preset on `photo` (a small copy of it is made).
    pub fn new(library: &Graph, photo: &Image, watch: Watch<'_>) -> Result<Self> {
        let photo = Arc::new(photo.downscale(SIDE));
        let plain = Sight::of(&photo);
        let nodes: Vec<&Node> = presets(library).collect();
        if nodes.is_empty() {
            return Err(Error::Nothing("The library has no presets."));
        }
        let count = Count::new(watch, nodes.len());
        let look_at = |r: &mut Renderer, n: &&Node| {
            // A preset that fails on this photo is no reason to show none.
            let p = picture_of(library, &n.id, &photo, r).ok();
            count.one(p.as_deref());
            let p = p?;
            let sight = Sight::of(&p);
            let (likeness, boldness) = (sight::likeness(&photo, &p), sight.distance(&plain));
            let rough = Arc::new(Rough::from(&*p));
            Some(Seen { id: n.id.clone(), name: n.name.clone(), palette: sight::palette(&p), likeness, boldness, sight, rough })
        };
        let presets = each(&nodes, watch.stop, look_at)?.into_iter().flatten().collect();
        Ok(Self { presets, photo })
    }
}

/// Something a variation may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// The look's controls.
    Settings,
    /// Its palette.
    Colours,
    /// Its blocks: another one instead, one more, one less.
    Effects,
    /// Crossings with other presets.
    Mixes,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Settings, Kind::Colours, Kind::Effects, Kind::Mixes];

    /// The label shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Settings => "Settings",
            Kind::Colours => "Colors",
            Kind::Effects => "Effects",
            Kind::Mixes => "Mixes",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Kind::Settings => "Turn the look's controls up and down",
            Kind::Colours => "Try other palettes",
            Kind::Effects => "Swap, add and leave out blocks",
            Kind::Mixes => "Cross the look with other presets",
        }
    }
}

/// One change to a look.
#[derive(Clone, Debug, PartialEq)]
enum Change {
    /// A control goes to another position (`0..=1` of its travel).
    Turn {
        key: String,
        to: f64,
        up: bool,
    },
    /// A control with named options gets another one.
    Choose {
        key: String,
        option: String,
    },
    /// A palette laid over everything, from the darkest tone to the lightest.
    Paint {
        label: String,
        stops: [[f32; 3]; 5],
    },
    /// All colours turned around the wheel.
    Hue {
        degrees: f64,
    },
    Swap {
        path: Vec<EdgeId>,
        source: NodeId,
    },
    Add {
        source: NodeId,
    },
    Remove {
        path: Vec<EdgeId>,
    },
    Cross {
        preset: NodeId,
        at: At,
    },
}

impl Change {
    fn kind(&self) -> Kind {
        match self {
            Change::Turn { .. } | Change::Choose { .. } => Kind::Settings,
            Change::Paint { .. } | Change::Hue { .. } => Kind::Colours,
            Change::Swap { .. } | Change::Add { .. } | Change::Remove { .. } => Kind::Effects,
            Change::Cross { .. } => Kind::Mixes,
        }
    }
}

/// One picture of a grid: a look, and what it is.
#[derive(Clone, Debug)]
pub struct Tile {
    /// The look, as a project of its own (see [`project::extract`]).
    pub look: Arc<Graph>,
    /// What changed, each in a few words; a preset's name on a first grid; empty for the look in
    /// the middle.
    pub words: Vec<String>,
    /// The preset this tile is, on a first grid.
    pub preset: Option<NodeId>,
    /// The small picture it was chosen by.
    pub rough: Option<Arc<Rough>>,
    changes: Vec<Change>,
}

impl Ask {
    fn may(&self, k: Kind) -> bool {
        self.kinds.is_empty() || self.kinds.contains(&k)
    }
}

impl Tile {
    /// The kinds of change in it.
    pub fn kinds(&self) -> BTreeSet<Kind> {
        self.changes.iter().map(Change::kind).collect()
    }
}

/// What the next grid should be.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The look to grow around; `None` for nine different presets.
    pub around: Option<Arc<Graph>>,
    /// How different the variations are: 0 barely, 1 wildly.
    pub spread: f32,
    /// What may change.
    pub kinds: BTreeSet<Kind>,
    /// Picks the variations: another number, another grid.
    pub seed: u64,
    taste: Taste,
    shown: BTreeSet<NodeId>,
}

/// What a person's picks say about what they like to see change.
#[derive(Clone, Debug, Default, PartialEq)]
struct Taste {
    kinds: BTreeMap<Kind, f32>,
    /// The controls turned by the last pick, and which way: more of the same is worth a try.
    turning: Vec<(String, bool)>,
}

impl Taste {
    fn weight(&self, k: Kind) -> f32 {
        self.kinds.get(&k).copied().unwrap_or(1.0)
    }

    fn picked(&mut self, t: &Tile) {
        for k in Kind::ALL {
            let w = self.weight(k) * if t.kinds().contains(&k) { 1.35 } else { 0.92 };
            self.kinds.insert(k, w.clamp(0.5, 2.5));
        }
        self.turning =
            t.changes.iter().filter_map(|c| if let Change::Turn { key, up, .. } = c { Some((key.clone(), *up)) } else { None }).collect();
    }
}

/// Makes the grid `ask` describes.
pub fn grid(library: &Graph, survey: &Survey, ask: &Ask, watch: Watch<'_>) -> Result<Vec<Tile>> {
    let mut dice = Dice::new(ask.seed);
    match &ask.around {
        None => first(library, survey, ask, &mut dice),
        Some(look) => around(library, survey, ask, look, &mut dice, watch),
    }
}

/// Nine presets that suit the photo and look nothing like each other.
fn first(library: &Graph, survey: &Survey, ask: &Ask, dice: &mut Dice) -> Result<Vec<Tile>> {
    let mut left: Vec<(&Seen, f32)> = survey
        .presets
        .iter()
        .map(|s| {
            let again = if ask.shown.contains(&s.id) { 0.05 } else { 1.0 };
            (s, s.suits() * again * dice.between(0.6, 1.4))
        })
        .collect();
    let mut chosen: Vec<&Seen> = Vec::new();
    while chosen.len() < TILES && !left.is_empty() {
        let score = |(s, w): &(&Seen, f32)| {
            let near = chosen.iter().map(|c| c.sight.distance(&s.sight)).fold(1.2f32, f32::min);
            w * near * near
        };
        let best = (0..left.len()).max_by(|a, b| score(&left[*a]).total_cmp(&score(&left[*b])));
        let Some(best) = best else { break };
        chosen.push(left.swap_remove(best).0);
    }
    chosen
        .into_iter()
        .map(|s| {
            let mut g = project::library(library);
            project::open(&mut g, &s.id)?;
            let look = Arc::new(project::extract(&g));
            Ok(Tile {
                look,
                words: vec![s.name.clone()],
                preset: Some(s.id.clone()),
                rough: Some(Arc::clone(&s.rough)),
                changes: Vec::new(),
            })
        })
        .collect()
}

/// How far from the current look variations should be, for a spread of 0 to 1 (see
/// [`Sight::distance`]).
fn reach(spread: f32) -> f32 {
    0.18 + 1.0 * spread.clamp(0.0, 1.0).powf(1.2)
}

struct Tried {
    tile: Tile,
    sight: Sight,
    /// How well the picture can be read, compared with the current look.
    clear: f32,
}

fn around(library: &Graph, survey: &Survey, ask: &Ask, look: &Arc<Graph>, dice: &mut Dice, watch: Watch<'_>) -> Result<Vec<Tile>> {
    let mut r = Renderer::default();
    let photo = &survey.photo;
    let now = picture(look, photo, &mut r)?;
    let (sight, likeness, plain) = (Sight::of(&now), sight::likeness(photo, &now), Sight::of(photo));
    let bold = sight.distance(&plain).min(1.0);
    let full = project::combine(library, look);
    let mut maker = Maker { library, survey, ask, base: &full, dials: Vec::new(), side: None };
    let turns = if ask.may(Kind::Settings) { maker.turns() } else { Vec::new() };
    let count = Count::new(watch, turns.len() + (TILES - 1) * TRIES);
    maker.dials = maker.measure(&turns, &now, &count, watch)?;
    if ask.may(Kind::Mixes) && project::places(&full, LOOK).len() <= CROWDED {
        maker.side = maker.side(&mut r).ok();
    }
    let plans: Vec<Vec<Change>> = maker.plans((TILES - 1) * TRIES, dice);
    let tried = each(&plans, watch.stop, |r, plan| {
        let made = maker.make(plan, r).ok().flatten().and_then(|t| Some((picture(&t.look, photo, r).ok()?, t)));
        count.one(made.as_ref().map(|(p, _)| &**p));
        let (p, mut tile) = made?;
        tile.rough = Some(Arc::new(Rough::from(&*p)));
        let sight = Sight::of(&p);
        let clear = sight.presence * (0.25 + sight::likeness(photo, &p)) / (0.25 + likeness);
        // Falling back to the untouched photo is no variation of a look.
        let made = neofx::color::smoothstep(0.1, 0.5, sight.distance(&plain) / bold.max(0.1));
        Some(Tried { tile, sight, clear: clear.min(1.1) * made })
    })?;
    let mut left: Vec<Tried> = tried.into_iter().flatten().collect();
    let target = reach(ask.spread);
    let mut chosen: Vec<Tried> = Vec::new();
    while chosen.len() < TILES - 1 && !left.is_empty() {
        // Some stay close, a few go further than asked: a way out when nothing near is right.
        let target = target * STRIDES[chosen.len() % STRIDES.len()];
        let score = |t: &Tried| {
            let d = t.sight.distance(&sight);
            let far = ((d / target).ln() / 0.7).powi(2);
            let near = chosen.iter().map(|c| c.sight.distance(&t.sight)).fold(1.3 * target, f32::min) / target;
            let main = |t: &Tried| t.tile.changes.first().map(Change::kind);
            let same = chosen.iter().filter(|c| main(c) == main(t)).count();
            let said = chosen.iter().any(|c| c.tile.words == t.tile.words);
            t.clear.powf(1.5) * (-far).exp() * (0.05 + near) * 0.62f32.powi(same as i32) * if said { 0.1 } else { 1.0 }
        };
        let best = (0..left.len()).max_by(|a, b| score(&left[*a]).total_cmp(&score(&left[*b])));
        let Some(best) = best else { break };
        chosen.push(left.swap_remove(best));
    }
    let mut tiles: Vec<Tile> = chosen.into_iter().map(|t| t.tile).collect();
    dice.shuffle(&mut tiles);
    let rough = Some(Arc::new(Rough::from(&*now)));
    let middle = Tile { look: Arc::clone(look), words: Vec::new(), preset: None, rough, changes: Vec::new() };
    tiles.insert(MIDDLE.min(tiles.len()), middle);
    Ok(tiles)
}

/// Thinks up variations of one look and carries them out.
struct Maker<'a> {
    library: &'a Graph,
    survey: &'a Survey,
    ask: &'a Ask,
    /// The library with the look in it.
    base: &'a Graph,
    /// The controls that change the picture, and how much each does either way.
    dials: Vec<Dial>,
    /// The library with the look saved in it, and the look as one side of a crossing.
    side: Option<(Graph, Side)>,
}

/// What a control does to the picture when it is turned as far as the spread allows.
struct Dial {
    key: String,
    /// How far the picture moves (see [`Sight::distance`]) when it goes down, and up.
    moves: [f32; 2],
}

/// A block a variation can take away or replace.
struct Spot {
    path: Vec<EdgeId>,
    source: NodeId,
    family: String,
    category: Option<Category>,
    frame: bool,
    /// One that an earlier grid added to change the colours: another palette replaces it.
    recolours: bool,
}

impl Maker<'_> {
    /// `count` variations to try. Each is one change, or a few when the spread is wide.
    fn plans(&self, count: usize, dice: &mut Dice) -> Vec<Vec<Change>> {
        let spots = self.spots();
        let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|k| self.ask.may(*k)).collect();
        let mut plans: Vec<Vec<Change>> = Vec::new();
        // More of what was liked comes first.
        if kinds.contains(&Kind::Settings) {
            for (key, up) in &self.ask.taste.turning {
                plans.extend(self.turn(key, Some(*up), dice).map(|c| vec![c]));
            }
        }
        // Close by, settings are what makes the difference; far away, other effects and presets.
        let far = self.ask.spread;
        let usual = |k: &Kind| match k {
            Kind::Settings => 1.8 - 1.4 * far,
            Kind::Colours => 0.9,
            Kind::Effects | Kind::Mixes => 0.6 + 0.8 * far,
        };
        let weights: Vec<f32> = kinds.iter().map(|k| usual(k) * self.ask.taste.weight(*k)).collect();
        for _ in 0..count * 4 {
            if plans.len() >= count {
                break;
            }
            let Some(kind) = dice.weighted(&weights).map(|i| kinds[i]) else { break };
            let Some(first) = self.change(kind, &spots, dice) else { continue };
            let mut plan = vec![first];
            // A crossing is change enough.
            let more = if kind == Kind::Mixes { 0.0 } else { (self.ask.spread * 2.2 - 0.6).clamp(0.0, 1.5) };
            for chance in [more, more - 0.8] {
                if dice.unit() < chance
                    && let Some(k) = dice.weighted(&weights).map(|i| kinds[i]).filter(|k| *k != Kind::Mixes)
                    && let Some(c) = self.change(k, &spots, dice)
                    && plan.iter().all(|p| compatible(p, &c))
                {
                    plan.push(c);
                }
            }
            if !plans.contains(&plan) {
                plans.push(plan);
            }
        }
        plans
    }

    fn change(&self, kind: Kind, spots: &[Spot], dice: &mut Dice) -> Option<Change> {
        match kind {
            Kind::Settings => {
                let strength: Vec<f32> = self.dials.iter().map(|d| d.moves[0].max(d.moves[1])).collect();
                let d = &self.dials[dice.weighted(&strength)?];
                self.turn(&d.key, dice.weighted(&d.moves).map(|i| i == 1), dice)
            }
            Kind::Colours => {
                if dice.unit() < 0.2 {
                    let degrees = *dice.pick(&[-150.0, -100.0, -60.0, -30.0, 30.0, 60.0, 100.0, 150.0, 180.0])?;
                    return Some(Change::Hue { degrees });
                }
                if dice.unit() < 0.5 {
                    let (label, stops) = harmony(dice);
                    return Some(Change::Paint { label, stops });
                }
                let palettes: Vec<&Seen> =
                    self.survey.presets.iter().filter(|s| s.palette.fit >= PALETTE_FIT && s.sight.presence > 0.6).collect();
                let s = dice.pick(&palettes)?;
                Some(Change::Paint { label: format!("{COLOURS_OF} {}", s.name), stops: s.palette.stops })
            }
            Kind::Effects => {
                let roll = dice.unit();
                if roll < 0.45
                    && let Some(s) = dice.pick(&spots.iter().filter(|s| !s.recolours).collect::<Vec<_>>())
                {
                    let like = |n: &&Node| {
                        n.id != s.source
                            && is_frame(self.library, &n.id) == s.frame
                            && (n.family == s.family || self.library.category_of(&n.id) == s.category)
                    };
                    let source = dice.pick(&self.blocks().filter(like).collect::<Vec<_>>())?.id.clone();
                    return Some(Change::Swap { path: s.path.clone(), source });
                }
                if roll < 0.62 && spots.len() > 1 {
                    return Some(Change::Remove { path: dice.pick(spots)?.path.clone() });
                }
                let framed = spots.iter().any(|s| s.frame);
                let new = |n: &&Node| spots.iter().all(|s| s.source != n.id) && !(framed && is_frame(self.library, &n.id));
                Some(Change::Add { source: dice.pick(&self.blocks().filter(new).collect::<Vec<_>>())?.id.clone() })
            }
            Kind::Mixes => {
                self.side.as_ref()?;
                let weights: Vec<f32> = self.survey.presets.iter().map(Seen::suits).collect();
                let preset = self.survey.presets[dice.weighted(&weights)?].id.clone();
                let at = if self.ask.spread < 0.3 {
                    At { style: 0.2, colours: *dice.pick(&[0.0, 0.5])? }
                } else {
                    *dice.pick(&[At::MIDDLE, At::FIRST_RECOLOURED, At::SECOND_RECOLOURED, At { style: 0.6, colours: 0.0 }])?
                };
                Some(Change::Cross { preset, at })
            }
        }
    }

    /// Turns the control `key`, as far as the spread allows.
    fn turn(&self, key: &str, up: Option<bool>, dice: &mut Dice) -> Option<Change> {
        let spec = self.base.node(LOOK)?.settings().iter().find(|m| m.key == key)?;
        if let ParamKind::Choice { options, default } = &spec.kind {
            let others: Vec<&String> = options.iter().filter(|o| *o != default).collect();
            return Some(Change::Choose { key: key.to_owned(), option: (*dice.pick(&others)?).clone() });
        }
        let now = spec.to_unit(spec.default_value().as_f64()?)?;
        let step = f64::from(dice.between(0.7, 1.3)) * self.step();
        // There must be room on the side it goes to.
        let room = |up: bool| if up { 1.0 - now } else { now };
        let up = up.unwrap_or_else(|| dice.unit() < 0.5);
        let up = if room(up) < 0.1 { !up } else { up };
        let to = if up { now + step } else { now - step }.clamp(0.0, 1.0);
        ((to - now).abs() > 0.04).then(|| Change::Turn { key: key.to_owned(), to, up })
    }

    /// How far a control turns, as a share of its travel.
    fn step(&self) -> f64 {
        0.12 + 0.55 * f64::from(self.ask.spread)
    }

    /// Every control of the look that can be turned, down and up, and how far.
    fn turns(&self) -> Vec<(&ParamSpec, f64)> {
        let settings = self.base.node(LOOK).map(Node::settings).unwrap_or_default();
        let turned = settings.iter().filter(|m| m.key != "seed" && !matches!(m.kind, ParamKind::Color { .. }));
        turned.flat_map(|m| [(m, -self.step()), (m, self.step())]).collect()
    }

    /// Finds the controls that change the picture (`now`), by trying the `turns`.
    fn measure(&self, turns: &[(&ParamSpec, f64)], now: &Image, count: &Count<'_>, watch: Watch<'_>) -> Result<Vec<Dial>> {
        let small = Arc::new(self.survey.photo.downscale(SIDE * 2 / 3));
        let now = Sight::of(&now.downscale(SIDE * 2 / 3));
        let project = project::extract(self.base);
        let moves = each(turns, watch.stop, |r, (m, step)| {
            count.one(None);
            let mut g = project.clone();
            let v = match &m.kind {
                ParamKind::Choice { options, default } => options.iter().find(|o| *o != default).map(|o| Value::Text(o.clone())),
                _ => m
                    .default_value()
                    .as_f64()
                    .and_then(|v| m.to_unit(v))
                    .and_then(|t| m.from_unit((t + step).clamp(0.0, 1.0)))
                    .map(Value::Num),
            };
            project::set_macro_value(&mut g, LOOK, &m.key, &v?).ok()?;
            Some(Sight::of(&*picture(&g, &small, r).ok()?).distance(&now))
        })?;
        let least = 0.12 * reach(self.ask.spread);
        Ok(turns
            .chunks(2)
            .zip(moves.chunks(2))
            .map(|(t, d)| Dial { key: t[0].0.key.clone(), moves: [0, 1].map(|i| d[i].filter(|d| *d > least).unwrap_or(0.0)) })
            .filter(|d| d.moves != [0.0, 0.0])
            .collect())
    }

    /// The look as one side of a crossing.
    fn side(&self, r: &mut Renderer) -> Result<(Graph, Side)> {
        let mut lib = self.base.clone();
        let name = lib.node(LOOK).map(|n| n.name.clone()).unwrap_or_default();
        let own = project::save(&mut lib, &[], &Save { name, ..Save::default() })?;
        let lib = project::library(&lib);
        let side = Side::first(&lib, &own, &self.survey.photo, r)?;
        Ok((lib, side))
    }

    /// The library's blocks: what a look is put together from.
    fn blocks(&self) -> impl Iterator<Item = &Node> {
        self.library.composites().into_iter().filter(|n| {
            n.part_of.is_none() && n.origin != Origin::User && n.family != "Blend" && (1..=2).contains(&self.library.level(&n.id))
        })
    }

    /// The blocks people see first when they open the look: its own, or those inside when it only
    /// holds one.
    fn spots(&self) -> Vec<Spot> {
        let g = self.base;
        let mut path: Vec<EdgeId> = Vec::new();
        loop {
            let Some(n) = project::node_at(g, &path) else { return Vec::new() };
            let live: Vec<_> = n.inputs().iter().filter(|e| e.enabled).collect();
            if let [only] = live.as_slice()
                && g.node(&only.source).is_some_and(|s| !project::is_single(g, s))
            {
                path.push(only.id);
                continue;
            }
            let values = project::locate(g, &path).map_or_else(|| Params::defaults(n.settings()), |p| inner_values(&p));
            return live
                .into_iter()
                .filter(|e| resolve_opacity(e, n.settings(), &values) > 0.05)
                .filter_map(|e| {
                    let s = g.node(&e.source)?;
                    let home = s.based_on.clone().unwrap_or_else(|| s.id.clone());
                    Some(Spot {
                        path: [path.as_slice(), &[e.id]].concat(),
                        source: home,
                        family: s.family.clone(),
                        category: g.category_of(&s.id),
                        frame: is_frame(g, &s.id),
                        recolours: recolours(e),
                    })
                })
                .collect();
        }
    }

    /// Carries a plan out. `None` when nothing would come of it.
    fn make(&self, plan: &[Change], r: &mut Renderer) -> Result<Option<Tile>> {
        let mut g = self.base.clone();
        let mut words = Vec::new();
        for c in plan {
            let Some(said) = self.apply(&mut g, c, r)? else { return Ok(None) };
            words.push(said);
        }
        settle(&mut g)?;
        let mut look = project::extract(&g);
        forget_missing(&mut look, self.library);
        let look = Arc::new(look);
        Ok(Some(Tile { look, words, preset: None, rough: None, changes: plan.to_vec() }))
    }

    /// Makes one change to the project in `g` and says what it did.
    fn apply(&self, g: &mut Graph, change: &Change, r: &mut Renderer) -> Result<Option<String>> {
        let name = |g: &Graph, path: &[EdgeId]| project::locate(g, path).map(|p| p.name().to_owned());
        Ok(match change {
            Change::Turn { key, to, up } => {
                let Some(spec) = setting(g, key) else { return Ok(None) };
                let Some(v) = spec.from_unit(*to) else { return Ok(None) };
                let v = if matches!(spec.kind, ParamKind::Int { .. }) { Value::Num(v.round()) } else { Value::Num(v) };
                if v == spec.default_value() {
                    return Ok(None);
                }
                project::set_macro_value(g, LOOK, key, &v)?;
                let names = g.node(LOOK).filter(|n| n.family == "Blend" && key == STYLE).and_then(|n| n.name.split_once(" × "));
                Some(match names {
                    Some((a, b)) => format!("More like {}", if *up { b } else { a }),
                    // A control named after its block is that block's strength.
                    None if controls::targets(g, key).iter().any(|t| name(g, &t.path).is_some_and(|n| n == spec.name)) => {
                        format!("{} {}", if *up { "Stronger" } else { "Fainter" }, spec.name)
                    }
                    None => words::turned(&spec, *up),
                })
            }
            Change::Choose { key, option } => {
                let Some(spec) = setting(g, key) else { return Ok(None) };
                project::set_macro_value(g, LOOK, key, &Value::Text(option.clone()))?;
                Some(format!("{}: {}", spec.name, words::plain(option)))
            }
            Change::Paint { label, stops } => {
                let edge = colour_block(g, "g.ramp")?;
                g.update_edge(LOOK, edge, |e| {
                    e.label = Some(label.clone());
                    for (i, c) in stops.iter().enumerate() {
                        e.values.insert(format!("c{}", i + 1), Binding::Const(Value::Color(*c)));
                    }
                    // What came before may be flat; the palette should show from end to end.
                    e.values.insert("contrast".into(), Binding::num(0.25));
                })?;
                Some(label.clone())
            }
            Change::Hue { degrees } => {
                let edge = colour_block(g, "g.hue_shift")?;
                g.update_edge(LOOK, edge, |e| {
                    e.label = Some(TURNED.into());
                    e.values.insert("degrees".into(), Binding::num(*degrees));
                })?;
                Some(words::hue(*degrees).to_owned())
            }
            Change::Swap { path, source } => {
                let Some(old) = name(g, path) else { return Ok(None) };
                let Some((parent, edge)) = project::edge_at(g, path) else { return Ok(None) };
                project::replace(g, &parent, edge, source)?;
                let new = name(g, path).unwrap_or_default();
                (new != old).then(|| format!("{new} instead of {old}"))
            }
            Change::Add { source } => {
                let at = place_for(g, source)?;
                let edge = project::add(g, LOOK, source, Some(at))?;
                name(g, &[edge]).map(|n| format!("With {n}"))
            }
            Change::Remove { path } => {
                let Some(old) = name(g, path) else { return Ok(None) };
                let Some((parent, edge)) = project::edge_at(g, path) else { return Ok(None) };
                project::remove(g, &parent, edge)?;
                Some(format!("Without {old}"))
            }
            Change::Cross { preset, at } => {
                let Some((lib, side)) = &self.side else { return Ok(None) };
                let blend = Blend::between(side.clone(), Side::second(lib, preset, &self.survey.photo, r)?);
                let look = blend.look(lib, *at)?;
                *g = project::combine(&project::library(g), &look);
                Some(words::crossed(blend.names().1, *at))
            }
        })
    }
}

/// Whether two changes can go together: not two to the same thing.
fn compatible(a: &Change, b: &Change) -> bool {
    match (a, b) {
        (Change::Turn { key: x, .. } | Change::Choose { key: x, .. }, Change::Turn { key: y, .. } | Change::Choose { key: y, .. }) => {
            x != y
        }
        (Change::Swap { path: x, .. } | Change::Remove { path: x }, Change::Swap { path: y, .. } | Change::Remove { path: y }) => x != y,
        // Taking a block out takes its controls along.
        (Change::Swap { .. } | Change::Remove { .. }, Change::Turn { .. } | Change::Choose { .. })
        | (Change::Turn { .. } | Change::Choose { .. }, Change::Swap { .. } | Change::Remove { .. }) => false,
        _ => a.kind() != b.kind() || a.kind() == Kind::Effects,
    }
}

fn setting(g: &Graph, key: &str) -> Option<ParamSpec> {
    g.node(LOOK)?.settings().iter().find(|m| m.key == key).cloned()
}

/// The values the block at a place hands to its own blocks.
fn inner_values(p: &project::Place<'_>) -> Params {
    neodag::graph::resolve(p.node, p.edge, p.parent.settings(), &p.parent_values)
}

/// Makes sure the look works in sequence, so a block added at its end works on all of it.
fn in_sequence(g: &mut Graph) -> Result<()> {
    let Some(look) = g.node(LOOK) else { return Err(Error::Nothing("There is no look yet.")) };
    if look.mode() == Mode::Chain {
        return Ok(());
    }
    let (name, edges): (String, Vec<EdgeId>) = (look.name.clone(), look.inputs().iter().map(|e| e.id).collect());
    project::group(g, LOOK, &edges, &name, Mode::Mix)?;
    if let Some(neodag::graph::NodeKind::Composite { mode, .. }) = g.node_mut(LOOK).map(|n| &mut n.kind) {
        *mode = Mode::Chain;
    }
    Ok(())
}

/// Where a new block goes: the end, but before a frame.
fn before_frames(g: &Graph) -> usize {
    let Some(look) = g.node(LOOK) else { return 0 };
    let frames = look.inputs().iter().rev().take_while(|e| is_frame(g, &e.source)).count();
    look.inputs().len() - frames
}

/// Where `source` goes: a frame last, what moves the picture first, the rest after what is there.
fn place_for(g: &mut Graph, source: &str) -> Result<usize> {
    in_sequence(g)?;
    if is_frame(g, source) {
        return Ok(g.node(LOOK).map_or(0, |n| n.inputs().len()));
    }
    Ok(before_frames(g))
}

/// Whether a block is one that a grid added to change the look's colours.
fn recolours(e: &Edge) -> bool {
    let label = e.label.as_deref().unwrap_or_default();
    (e.source == "g.ramp" || e.source == "g.hue_shift") && (label.starts_with(COLOURS_OF) || label.ends_with(" colors"))
}

/// A palette of its own: a deep dark, a rich middle and a pale light that go together, and its name.
fn harmony(dice: &mut Dice) -> (String, [[f32; 3]; 5]) {
    let dark = dice.between(0.0, 360.0);
    let turn = |dice: &mut Dice, by: &[f32]| dice.pick(by).copied().unwrap_or(60.0) + dice.between(-12.0, 12.0);
    let middle = dark + turn(dice, &[60.0, 100.0, 140.0, 180.0, -60.0, -100.0, -140.0]);
    let light = middle + turn(dice, &[50.0, 80.0, 120.0, -50.0, -80.0, -120.0]);
    let colour = |l: f32, chroma: f32, hue: f32| [l, chroma * hue.to_radians().cos(), chroma * hue.to_radians().sin()];
    let anchors = [
        colour(dice.between(0.16, 0.26), dice.between(0.06, 0.11), dark),
        colour(dice.between(0.55, 0.68), dice.between(0.15, 0.22), middle),
        colour(dice.between(0.92, 0.97), dice.between(0.04, 0.09), light),
    ];
    let stops = std::array::from_fn(|i| {
        let (k, t) = (i / 2, (i % 2) as f32 / 2.0);
        let (a, b) = (anchors[k], anchors[(k + 1).min(2)]);
        let c = neofx::color::oklab_to_rgb([0, 1, 2].map(|n| a[n] + (b[n] - a[n]) * t), 1.0);
        [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]
    });
    let (a, b) = (words::hue_name(dark), words::hue_name(middle));
    (if a == b { format!("{a} colors") } else { format!("{a} and {} colors", b.to_lowercase()) }, stops)
}

/// The block that recolours the whole look with `op`: the one an earlier grid added, or a new one.
fn colour_block(g: &mut Graph, op: &str) -> Result<EdgeId> {
    in_sequence(g)?;
    let old: Vec<(EdgeId, bool)> =
        g.node(LOOK).iter().flat_map(|n| n.inputs()).filter(|e| recolours(e)).map(|e| (e.id, e.source == op)).collect();
    // Painting over turned colours would hide them: only the last word on colour stays.
    for (id, same) in old {
        if same {
            return Ok(id);
        }
        if op == "g.ramp" {
            project::remove(g, LOOK, id)?;
        }
    }
    Ok(project::add(g, LOOK, op, Some(before_frames(g)))?)
}

/// Tidies a changed look: controls that no longer move anything go, and blocks that came without a
/// control get one.
fn settle(g: &mut Graph) -> Result<()> {
    let keys: Vec<String> = g.node(LOOK).iter().flat_map(|n| n.settings()).map(|m| m.key.clone()).collect();
    for k in keys {
        if controls::targets(g, &k).is_empty() {
            controls::remove(g, &k)?;
        }
    }
    let edges: Vec<EdgeId> = g.node(LOOK).iter().flat_map(|n| n.inputs()).map(|e| e.id).collect();
    for id in edges {
        let reached = g
            .node(LOOK)
            .iter()
            .flat_map(|n| n.settings())
            .any(|m| controls::targets(g, &m.key).iter().any(|t| t.path.first() == Some(&id)));
        if reached {
            continue;
        }
        let Some(p) = project::locate(g, &[id]) else { continue };
        // Its own amount says more than its strength.
        let amount = p.node.settings().iter().find(|m| m.is_linkable() && !p.node.is_genesis() && m.key != "seed").map(|m| m.key.clone());
        let name = p.name().to_owned();
        controls::expose(g, &[id], amount.as_deref(), &name, controls::BLOCKS)?;
    }
    controls::enrich(g)?;
    Ok(())
}

/// A person's way through the grids: every grid they saw, what they picked, and what that says
/// about their taste.
#[derive(Clone, Debug)]
pub struct Trail {
    rounds: Vec<Round>,
    at: usize,
    /// How different the variations are: 0 barely, 1 wildly. Closes in a little with every pick.
    pub spread: f32,
    /// What may change.
    pub kinds: BTreeSet<Kind>,
    taste: Taste,
    seed: u64,
}

/// One grid of a [`Trail`].
#[derive(Clone, Debug)]
pub struct Round {
    pub tiles: Vec<Tile>,
    pub picked: Option<usize>,
    /// The look it grew around; `None` for a grid of presets.
    pub around: Option<Arc<Graph>>,
}

impl Default for Trail {
    fn default() -> Self {
        Self { rounds: Vec::new(), at: 0, spread: 0.6, kinds: Kind::ALL.into(), taste: Taste::default(), seed: 1 }
    }
}

impl Trail {
    /// Starts at another `seed`, so two photos do not get the same grids.
    pub fn new(seed: u64) -> Self {
        Self { seed, ..Self::default() }
    }

    /// A new trail with the same settings, for another photo.
    pub fn restart(&self, seed: u64) -> Self {
        Self { spread: self.spread, kinds: self.kinds.clone(), ..Self::new(seed) }
    }

    /// The grid on show.
    pub fn round(&self) -> Option<&Round> {
        self.rounds.get(self.at)
    }

    /// Every grid so far, and which one is on show.
    pub fn rounds(&self) -> (&[Round], usize) {
        (&self.rounds, self.at)
    }

    /// What to ask for to get a grid around `look` (nine different presets for `None`). Every ask
    /// is another grid.
    pub fn ask(&mut self, around: Option<Arc<Graph>>) -> Ask {
        self.seed = self.seed.wrapping_add(1);
        let shown = self.rounds.iter().flat_map(|r| &r.tiles).filter_map(|t| t.preset.clone()).collect();
        Ask { around, spread: self.spread, kinds: self.kinds.clone(), seed: self.seed, taste: self.taste.clone(), shown }
    }

    /// Adds the finished grid. One made around the same look takes the place of the one on show;
    /// otherwise grids that came after the one on show are forgotten.
    pub fn show(&mut self, ask: &Ask, tiles: Vec<Tile>) {
        let round = Round { tiles, picked: None, around: ask.around.clone() };
        let same = self.round().is_some_and(|r| match (&r.around, &ask.around) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        });
        if same {
            self.rounds.truncate(self.at + 1);
            self.rounds[self.at] = round;
        } else {
            self.rounds.truncate(if self.rounds.is_empty() { 0 } else { self.at + 1 });
            self.rounds.push(round);
            self.at = self.rounds.len() - 1;
        }
    }

    /// Picks tile `i` of the grid on show. Returns the look to grow the next grid around.
    pub fn pick(&mut self, i: usize) -> Option<Arc<Graph>> {
        let r = self.rounds.get_mut(self.at)?;
        let t = r.tiles.get(i)?;
        r.picked = Some(i);
        if !t.changes.is_empty() {
            self.taste.picked(t);
            self.spread = (self.spread * 0.92).max(self.spread.min(0.25));
        }
        Some(Arc::clone(&t.look))
    }

    /// Goes back (or forward) to grid `i`.
    pub fn go(&mut self, i: usize) {
        self.at = i.min(self.rounds.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::photo;
    use std::sync::atomic::AtomicBool;

    fn setup() -> (Graph, Survey, AtomicBool) {
        let g = neodag::stock::graph().expect("stock");
        let go = AtomicBool::new(false);
        let s = Survey::new(&g, &photo(200), Watch::quiet(&go)).expect("survey");
        (g, s, go)
    }

    #[test]
    fn a_first_grid_is_nine_different_presets_and_the_next_one_brings_others() {
        let (g, survey, go) = setup();
        let mut trail = Trail::new(5);
        let ask = trail.ask(None);
        let tiles = grid(&g, &survey, &ask, Watch::quiet(&go)).expect("grid");
        let ids: BTreeSet<NodeId> = tiles.iter().filter_map(|t| t.preset.clone()).collect();
        assert_eq!(ids.len(), TILES, "nine different ones");
        // Any two of them look clearly different.
        let sights: Vec<&Sight> = ids.iter().filter_map(|id| survey.presets.iter().find(|s| s.id == *id)).map(|s| &s.sight).collect();
        for (i, a) in sights.iter().enumerate() {
            assert!(sights[..i].iter().all(|b| a.distance(b) > 0.4));
        }
        let again = grid(&g, &survey, &ask, Watch::quiet(&go)).expect("grid");
        assert!(again.iter().zip(&tiles).all(|(a, b)| a.preset == b.preset), "the same question has the same answer");
        trail.show(&ask, tiles);
        let next = trail.ask(None);
        let more = grid(&g, &survey, &next, Watch::quiet(&go)).expect("grid");
        let same = more.iter().filter(|t| t.preset.as_ref().is_some_and(|id| ids.contains(id))).count();
        assert!(same <= 1, "{same} came back");
    }

    #[test]
    fn a_grid_around_a_look_keeps_it_in_the_middle_and_goes_as_far_as_asked() {
        let (g, survey, go) = setup();
        let mut lib = g.clone();
        let id = survey.presets[7].id.clone();
        project::open(&mut lib, &id).expect("open");
        let look = Arc::new(project::extract(&lib));
        let mut r = Renderer::default();
        let mut mean = |spread: f32| {
            let mut trail = Trail { spread, ..Trail::new(9) };
            let tiles = grid(&g, &survey, &trail.ask(Some(Arc::clone(&look))), Watch::quiet(&go)).expect("grid");
            assert_eq!(tiles.len(), TILES);
            assert!(Arc::ptr_eq(&tiles[MIDDLE].look, &look) && tiles[MIDDLE].words.is_empty());
            let now = Sight::of(&picture(&look, &survey.photo, &mut r).expect("render"));
            let mut sum = 0.0;
            for t in tiles.iter().filter(|t| !t.words.is_empty()) {
                t.look.validate().expect("a sound look");
                let mut whole = project::combine(&g, &t.look);
                project::tidy(&mut whole);
                for m in whole.node(LOOK).expect("look").settings() {
                    assert!(!controls::targets(&whole, &m.key).is_empty(), "{:?}: {} moves nothing", t.words, m.name);
                }
                let d = Sight::of(&picture(&t.look, &survey.photo, &mut r).expect("render")).distance(&now);
                assert!(d > 0.02, "{:?} changes nothing", t.words);
                sum += d;
            }
            sum / (TILES - 1) as f32
        };
        let (near, far) = (mean(0.05), mean(0.95));
        assert!(far > near * 1.5, "near {near}, far {far}");
    }

    #[test]
    fn only_what_may_change_does() {
        let (g, survey, go) = setup();
        let mut lib = g.clone();
        project::open(&mut lib, &survey.presets[3].id).expect("open");
        let look = Arc::new(project::extract(&lib));
        for kind in Kind::ALL {
            let mut trail = Trail { kinds: [kind].into(), ..Trail::new(3) };
            let tiles = grid(&g, &survey, &trail.ask(Some(Arc::clone(&look))), Watch::quiet(&go)).expect("grid");
            assert!(tiles.len() > 1, "{kind:?} gives nothing");
            assert!(tiles.iter().all(|t| t.kinds().iter().all(|k| *k == kind)));
        }
    }

    #[test]
    fn a_trail_remembers_goes_back_and_closes_in() {
        let (g, survey, go) = setup();
        let mut trail = Trail::new(2);
        let ask = trail.ask(None);
        trail.show(&ask, grid(&g, &survey, &ask, Watch::quiet(&go)).expect("grid"));
        let look = trail.pick(4).expect("a look");
        assert_eq!(trail.spread, Trail::default().spread, "choosing a preset says nothing about how far to go");
        for _ in 0..2 {
            let ask = trail.ask(Some(Arc::clone(&look)));
            trail.show(&ask, grid(&g, &survey, &ask, Watch::quiet(&go)).expect("grid"));
        }
        assert_eq!(trail.rounds().0.len(), 2, "another grid around the same look takes the old one's place");
        let before = trail.spread;
        trail.pick(0).expect("a look");
        assert!(trail.spread < before);
        trail.go(0);
        assert_eq!(trail.round().and_then(|r| r.picked), Some(4));
        let ask = trail.ask(Some(look));
        trail.show(&ask, Vec::new());
        assert_eq!(trail.rounds().0.len(), 2, "going another way forgets what came after");
    }

    #[test]
    fn those_who_wait_see_how_far_it_is_and_what_is_tried() {
        let (g, survey, go) = setup();
        let told = std::sync::Mutex::new((Vec::new(), 0));
        let tell = |share: f32, tried: Option<&Image>| {
            let mut told = told.lock().expect("told");
            told.0.push(share);
            told.1 += usize::from(tried.is_some_and(|p| p.width == SIDE));
        };
        let mut lib = g.clone();
        project::open(&mut lib, &survey.presets[3].id).expect("open");
        let ask = Trail::new(2).ask(Some(Arc::new(project::extract(&lib))));
        let tiles = grid(&g, &survey, &ask, Watch { stop: &go, tell: &tell }).expect("grid");
        let (shares, tried) = told.into_inner().expect("told");
        assert!(shares.iter().all(|s| (0.0..=1.0).contains(s)));
        assert!(shares.iter().any(|s| *s < 0.1) && shares.iter().any(|s| *s > 0.9));
        assert!(tried >= TILES, "{tried} pictures were shown");
        // Whatever is on the grid can be shown at once.
        assert!(tiles.iter().all(|t| t.rough.as_ref().is_some_and(|r| r.rgba.len() == r.width * r.height * 4)));
    }

    #[test]
    fn it_stops_when_asked() {
        let g = neodag::stock::graph().expect("stock");
        assert_eq!(Survey::new(&g, &photo(64), Watch::quiet(&AtomicBool::new(true))).err(), Some(Error::Stopped));
    }
}
