//! Composing a stack: choosing library nodes and their strengths so that, together, they move an
//! image the way a target asks.
//!
//! 1. **Choose** greedily, in Look Space: each candidate is scored by how much of the remaining
//!    target it covers at its best strength, plus how well its names and tags answer the prompt,
//!    minus overlap with nodes already chosen and a little for complexity. Nodes the prompt names
//!    strongly are *anchors*: they are used for what they are, so their side effects on dimensions
//!    the prompt does not mention are accepted rather than corrected.
//! 2. **Solve** all strengths together (bounded least squares on the linear model).
//! 3. **Order** the blocks: whole looks first, then adjustments in pipeline order (tone, colour,
//!    stylise, optics, glitch, film).
//! 4. **Refine** by analysis-by-synthesis: render the real stack on the probe, measure it, and
//!    adjust strengths by coordinate search until the measured result is closest to the target.

use std::collections::{BTreeMap, BTreeSet};

use neodag::{Category, Graph, NodeId, catalog};
use neofx::{RenderError, Renderer};

use crate::descriptor::{Descriptor, Dim};
use crate::lexicon::Kind;
use crate::library::{Library, Profile};
use crate::probe::{Probe, Step};
use crate::retrieval::{Index, Relevance};
use crate::text::{Hit, Intent, stem};

const N: usize = Dim::COUNT;
/// Relevance from which a node is used for what it is (an anchor).
pub const ANCHOR: f32 = 0.45;
/// Lowest strength of an anchor.
const ANCHOR_MIN: f32 = 0.35;

/// Where a stack should take an image, in typical units.
#[derive(Clone, Debug)]
pub struct Target {
    pub delta: [f32; N],
    pub weight: [f32; N],
    pub mentioned: [bool; N],
    /// Directions that must not be taken: `(dimension, sign)`.
    pub forbid: Vec<(Dim, f32)>,
}

impl Target {
    /// What a prompt asks for.
    pub fn from_intent(intent: &Intent) -> Self {
        Self::from_hits(intent.hits.iter())
    }

    /// What some of a prompt's concepts ask for.
    pub fn from_hits<'a>(hits: impl Iterator<Item = &'a Hit>) -> Self {
        let mut delta = [0.0f32; N];
        let mut forbid = Vec::new();
        for h in hits {
            for (d, v) in h.concept.look {
                if h.forbid {
                    if v.abs() >= 0.5 {
                        forbid.push((*d, v.signum()));
                    }
                } else {
                    // A named aesthetic is a loose description; an attribute is a precise one.
                    let k = if h.concept.kind == Kind::Look { 0.7 } else { 1.0 };
                    delta[d.index()] += v * h.weight * h.sign * k;
                }
            }
        }
        let mut t = Self { delta: delta.map(|v| v.clamp(-2.5, 2.5)), weight: [0.0; N], mentioned: [false; N], forbid };
        t.set_weights();
        t
    }

    /// The change from `from` to `goal`, over `dims`.
    pub fn from_difference(lib: &Library, goal: &Descriptor, from: &Descriptor, dims: &[Dim]) -> Self {
        let n = lib.normalized(&goal.minus(from));
        let mut delta = [0.0f32; N];
        for d in dims {
            delta[d.index()] = n[d.index()].clamp(-3.0, 3.0);
        }
        let mut t = Self { delta, weight: [0.0; N], mentioned: [false; N], forbid: Vec::new() };
        t.set_weights();
        // Every listed dimension is part of the goal, even where it should stay as it is.
        for d in dims {
            t.mentioned[d.index()] = true;
            t.weight[d.index()] = d.weight();
        }
        t
    }

    fn set_weights(&mut self) {
        for d in Dim::ALL {
            let i = d.index();
            self.mentioned[i] = self.delta[i].abs() > 0.05;
            let hue = (Dim::HueRed.index()..=Dim::HueMagenta.index()).contains(&i);
            self.weight[i] = if self.mentioned[i] {
                d.weight()
            } else if hue
                || matches!(
                    d,
                    Dim::SatSpread | Dim::Detail | Dim::Sharpness | Dim::Streaks | Dim::Fringe | Dim::Pixelated | Dim::Posterized
                )
            {
                0.08
            } else if d.is_tonal() || d == Dim::Vignette {
                0.25 * d.weight()
            } else {
                0.6 * d.weight()
            };
        }
        for (d, _) in &self.forbid {
            self.weight[d.index()] = self.weight[d.index()].max(2.0);
        }
    }

    /// Whether the target names no dimension at all (a prompt of names only).
    pub fn is_empty(&self) -> bool {
        !self.mentioned.iter().any(|m| *m)
    }
}

/// A node chosen for a stack.
#[derive(Clone, Debug)]
pub struct Choice {
    pub node: NodeId,
    pub strength: f32,
    pub lo: f32,
    pub anchor: bool,
    pub relevance: Relevance,
}

/// How to choose.
#[derive(Clone, Debug)]
pub struct Options {
    pub max_picks: usize,
    /// Only nodes up to this level.
    pub max_level: Option<u32>,
    pub exclude: BTreeSet<NodeId>,
    /// Weight of names and tags against Look Space fit.
    pub relevance_weight: f32,
    /// How many nodes may be chosen for their names alone (before fitting).
    pub max_anchors: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { max_picks: 5, max_level: None, exclude: BTreeSet::new(), relevance_weight: 0.3, max_anchors: 1 }
    }
}

fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f32 {
    let i = a.intersection(b).count() as f32;
    let u = a.union(b).count() as f32;
    if u == 0.0 { 0.0 } else { i / u }
}

fn mask(anchor: bool, t: &Target, d: usize) -> f32 {
    if anchor && !t.mentioned[d] { 0.0 } else { 1.0 }
}

/// Whether a node only adjusts light, colour, the lens or grain, and so can quietly balance a
/// stack without changing what it is.
fn fine_tuner(p: &Profile) -> bool {
    p.ops.iter().all(|op| {
        catalog().get(op).is_some_and(|s| matches!(s.category, Category::Light | Category::Color | Category::Optics | Category::Film))
    })
}

/// The stems a prompt hit stands for: the words that named it and the tags it points at.
fn hit_words(h: &Hit) -> Vec<String> {
    let mut v: Vec<String> = h.words.split(' ').map(stem).chain(h.concept.tags.iter().map(|t| stem(t))).collect();
    v.sort();
    v.dedup();
    v
}

/// Chooses nodes and strengths (steps 1 and 2). Returns them with the target that is left for
/// the strengths to meet: once a named look is in, the loose descriptions it answers are dropped
/// and only the precise requests remain.
pub fn choose(lib: &Library, g: &Graph, target: &Target, search: Option<(&Index, &Intent)>, opts: &Options) -> (Vec<Choice>, Target) {
    let units: BTreeMap<&NodeId, [f32; N]> = lib.profiles.iter().map(|(id, p)| (id, lib.unit(p))).collect();
    let cands: Vec<&NodeId> = lib
        .profiles
        .values()
        .filter(|p| g.node(&p.node).is_some() && !opts.exclude.contains(&p.node))
        .filter(|p| opts.max_level.is_none_or(|m| p.level <= m))
        .filter(|p| !target.forbid.iter().any(|(d, sgn)| units[&p.node][d.index()] * sgn * p.s_ref > 0.35))
        .map(|p| &p.node)
        .collect();
    let mut r = target.delta;
    let mut picked: Vec<Choice> = Vec::new();
    let mut covered = BTreeSet::new();
    let independent = |picked: &[Choice], id: &NodeId| {
        !picked.iter().any(|c| {
            &c.node == id
                || g.depends_on(&c.node, id)
                || g.depends_on(id, &c.node)
                || jaccard(&lib.profiles[&c.node].ops, &lib.profiles[id].ops) > 0.5
        })
    };
    // Phase 1: the nodes the prompt names, used for what they are.
    if let Some((ix, it)) = search {
        // Each further anchor must answer words the ones before it left open ("pencil sketch on
        // rough paper with a torn edge" names three things), so relevance is scored again, with
        // the answered words counting less, after every pick.
        let mut top = 0.0f32;
        while picked.len() < opts.max_anchors {
            let rels = ix.score(&it.terms, &covered, &it.forbidden_terms);
            let mut named: Vec<(&NodeId, &Relevance)> = cands
                .iter()
                .filter_map(|id| rels.get(*id).map(|r| (*id, r)))
                .filter(|(_, r)| r.score >= ANCHOR && r.matched.iter().any(|m| !covered.contains(m)))
                .collect();
            named.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then_with(|| a.0.cmp(b.0)));
            // A node named in the prompt but working against what it was named for ("less
            // contrast" and a contrast boost) is not used. Only what it answers counts: an oil
            // painting is not turned down because the same prompt also asks for warmth, and a
            // node named for a look is taken at its word unless the prompt turned that look
            // around. A node found by a word the vocabulary does not know is held to it all.
            let against = |id: &NodeId, rel: &Relevance| {
                let answers = |h: &&Hit| hit_words(h).iter().any(|w| rel.matched.contains(w));
                let own = if it.hits.iter().any(|h| answers(&h)) {
                    Target::from_hits(it.hits.iter().filter(|h| answers(h) && h.sign < 0.0))
                } else {
                    target.clone()
                };
                let u = &units[id];
                (0..N).filter(|d| own.mentioned[*d]).map(|d| own.weight[d] * u[d] * own.delta[d]).sum::<f32>() < 0.0
            };
            let Some((id, rel)) = named.into_iter().find(|(id, rel)| independent(&picked, id) && !against(id, rel)) else {
                break;
            };
            // The first anchor sets the bar: a second one that only half answers what is left
            // is a guess, not something the prompt asked for.
            if picked.is_empty() {
                top = rel.score;
            } else if rel.score < 0.5 * top {
                break;
            }
            let rel = rel.clone();
            let u = &units[id];
            let p = &lib.profiles[id];
            // The more clearly a node is named, the more of it is kept.
            let lo = (ANCHOR_MIN + 0.9 * (rel.score - ANCHOR)).clamp(ANCHOR_MIN, 0.85).min(p.s_ref);
            let s = p.s_ref.max(lo);
            for d in 0..N {
                r[d] -= s * u[d] * mask(true, target, d);
            }
            covered.extend(rel.matched.iter().cloned());
            // What a node clearly answers is answered as a whole: the other words that describe
            // the same thing no longer make the rest of the prompt look unanswered.
            for h in &it.hits {
                let words = hit_words(h);
                if words.iter().filter(|w| rel.matched.contains(w)).count() >= words.len().min(2) {
                    covered.extend(words);
                }
            }
            picked.push(Choice { node: id.clone(), strength: s, lo, anchor: true, relevance: rel });
        }
    }
    // Phase 2: what the prompt still asks for, fitted in Look Space.
    let mut target = target.clone();
    if let (false, Some((_, it))) = (picked.is_empty(), search) {
        let answered = |h: &Hit| {
            let words = hit_words(h);
            picked.iter().any(|c| c.relevance.matched.iter().any(|m| words.contains(m)))
        };
        target = Target::from_hits(it.hits.iter().filter(|h| h.forbid || h.concept.kind == Kind::Attribute || !answered(h)));
        r = target.delta;
        for c in &picked {
            let u = &units[&c.node];
            for d in 0..N {
                r[d] -= c.strength * u[d] * mask(true, &target, d);
            }
        }
    }
    let target = &target;
    let norm0: f32 = (0..N).map(|d| target.weight[d] * target.delta[d].powi(2)).sum::<f32>() + 0.3;
    for _ in 0..opts.max_picks {
        let rels = search.map(|(ix, it)| ix.score(&it.terms, &covered, &it.forbidden_terms)).unwrap_or_default();
        let mut best: Option<(f32, Choice, [f32; N])> = None;
        for id in &cands {
            if !independent(&picked, id) {
                continue;
            }
            let p = &lib.profiles[*id];
            let u = &units[id];
            let rel = rels.get(*id).cloned().unwrap_or_default();
            // For a prompt, a block that answers none of its words only fine-tunes light,
            // colour, lens and grain: blinds or a melt are never brought in to lower contrast.
            if search.is_some() && rel.score < 0.1 && !fine_tuner(p) {
                continue;
            }
            let anchor = false;
            let (mut num, mut den) = (0.0f32, 0.0f32);
            for d in 0..N {
                let w = target.weight[d] * mask(anchor, target, d);
                num += w * u[d] * r[d];
                den += w * u[d] * u[d];
            }
            let lo = 0.0;
            let s = if den < 1e-6 { 0.0 } else { (num / den).clamp(lo, 1.0) };
            if s < 0.05 {
                continue;
            }
            let (mut gain, mut asked) = (0.0f32, 0.0f32);
            for d in 0..N {
                let w = target.weight[d] * mask(anchor, target, d);
                let g = w * (r[d].powi(2) - (r[d] - s * u[d]).powi(2));
                gain += g;
                if target.mentioned[d] {
                    asked += g;
                }
            }
            // A block must serve the request itself, not only tidy up side effects.
            if !anchor && asked < 0.08 * norm0 {
                continue;
            }
            let mut score = gain / norm0 + opts.relevance_weight * rel.score * (s / ANCHOR_MIN).min(1.0);
            score -= 0.012 * (1.0 + p.ops.len() as f32).log2();
            if best.as_ref().is_none_or(|(b, ..)| score > *b) {
                best = Some((score, Choice { node: (*id).clone(), strength: s, lo, anchor, relevance: rel }, *u));
            }
        }
        let Some((score, choice, u)) = best else { break };
        if score < 0.08 {
            break;
        }
        for d in 0..N {
            r[d] -= choice.strength * u[d] * mask(choice.anchor, target, d);
        }
        covered.extend(choice.relevance.matched.iter().cloned());
        picked.push(choice);
    }
    solve(lib, target, &mut picked, &units);
    picked.retain(|c| c.anchor || c.strength >= 0.06);
    (picked, target.clone())
}

/// Bounded least squares on all strengths together (coordinate descent).
fn solve(lib: &Library, t: &Target, picks: &mut [Choice], units: &BTreeMap<&NodeId, [f32; N]>) {
    if t.is_empty() {
        return;
    }
    for _ in 0..16 {
        for i in 0..picks.len() {
            let mut rest = t.delta;
            for (j, c) in picks.iter().enumerate() {
                if j != i {
                    let u = &units[&c.node];
                    for d in 0..N {
                        rest[d] -= c.strength * u[d] * mask(c.anchor, t, d);
                    }
                }
            }
            let c = &picks[i];
            let u = &units[&c.node];
            let (mut num, mut den) = (0.0f32, 0.0f32);
            for d in 0..N {
                let w = t.weight[d] * mask(c.anchor, t, d);
                num += w * u[d] * rest[d];
                den += w * u[d] * u[d];
            }
            // Anchors are pulled gently towards their designed strength.
            let (k, s_ref) = if c.anchor { (0.3, lib.profiles[&c.node].s_ref) } else { (0.0, 0.0) };
            if den + k > 1e-6 {
                picks[i].strength = ((num + k * s_ref) / (den + k)).clamp(c.lo, 1.0);
            }
        }
    }
}

/// Puts blocks in a sensible order (step 3).
pub fn order(lib: &Library, g: &Graph, picks: &mut [Choice]) {
    let key = |c: &Choice| {
        let p = &lib.profiles[&c.node];
        let cats: BTreeSet<_> = p.ops.iter().filter_map(|op| catalog().get(op)).map(|s| s.category).collect();
        let base = u8::from(!(p.level >= 3 || cats.len() >= 3));
        (base, g.stage_of(&c.node), std::cmp::Reverse(p.level))
    };
    picks.sort_by_key(key);
}

/// The steps that render a stack.
pub fn steps(lib: &Library, picks: &[Choice]) -> Vec<Step> {
    picks.iter().filter_map(|c| lib.profiles.get(&c.node).map(|p| p.knob.step(&c.node, c.strength))).collect()
}

/// How far a measured result is from the target (lower is better).
pub fn error(lib: &Library, probe: &Probe, lib_target: &Target, picks: &[Choice], measured: &Descriptor) -> f32 {
    let n = lib.normalized(&measured.minus(&probe.base));
    let mut goal = lib_target.delta;
    // Where the prompt is silent, an anchor's own effect is the goal.
    for c in picks.iter().filter(|c| c.anchor) {
        let u = lib.unit(&lib.profiles[&c.node]);
        for d in 0..N {
            if !lib_target.mentioned[d] {
                goal[d] += c.strength * u[d];
            }
        }
    }
    (0..N).map(|d| lib_target.weight[d] * (n[d] - goal[d]).powi(2)).sum()
}

/// Refines strengths against real renders (step 4). Returns the measured result and its error.
pub fn refine(
    lib: &Library,
    probe: &Probe,
    r: &mut Renderer,
    g: &Graph,
    picks: &mut [Choice],
    target: &Target,
) -> Result<(Descriptor, f32), RenderError> {
    let hashes = neofx::render::structure_hashes(g);
    let mut m = probe.measure(r, g, &hashes, &steps(lib, picks))?;
    let start: Vec<f32> = picks.iter().map(|c| c.strength).collect();
    let prior = |p: &[Choice]| p.iter().zip(&start).map(|(c, s)| 0.02 * (c.strength - s).powi(2)).sum::<f32>();
    let mut e = error(lib, probe, target, picks, &m) + prior(picks);
    if target.is_empty() || picks.is_empty() {
        return Ok((m, e));
    }
    for step in [0.2f32, 0.1, 0.05] {
        for i in 0..picks.len() {
            for dir in [1.0f32, -1.0] {
                let old = picks[i].strength;
                let new = (old + dir * step).clamp(picks[i].lo, 1.0);
                if (new - old).abs() < 1e-4 {
                    continue;
                }
                picks[i].strength = new;
                let m2 = probe.measure(r, g, &hashes, &steps(lib, picks))?;
                let e2 = error(lib, probe, target, picks, &m2) + prior(picks);
                if e2 + 1e-5 < e {
                    e = e2;
                    m = m2;
                    break;
                }
                picks[i].strength = old;
            }
        }
    }
    let e = error(lib, probe, target, picks, &m);
    Ok((m, e))
}

/// Drops blocks the refinement turned (almost) off.
pub fn prune(picks: &mut Vec<Choice>) {
    picks.retain(|c| c.strength >= 0.04);
}

/// Says in words why a block is there.
pub fn reason(lib: &Library, c: &Choice, target: &Target, display: &BTreeMap<String, String>) -> String {
    let mut parts = Vec::new();
    if c.relevance.score >= 0.2 {
        let mut words: Vec<String> = c.relevance.matched.iter().map(|s| display.get(s).cloned().unwrap_or_else(|| s.clone())).collect();
        words.dedup();
        words.truncate(3);
        if !words.is_empty() {
            parts.push(format!("answers “{}”", words.join("”, “")));
        }
    }
    if let Some(p) = lib.profiles.get(&c.node) {
        let u = lib.unit(p);
        let mut moves: Vec<(f32, Dim)> = Dim::ALL
            .iter()
            .filter(|d| {
                target.mentioned[d.index()] && u[d.index()] * target.delta[d.index()] > 0.0 && (c.strength * u[d.index()]).abs() > 0.1
            })
            .map(|d| ((c.strength * u[d.index()]).abs(), *d))
            .collect();
        moves.sort_by(|a, b| b.0.total_cmp(&a.0));
        let said: Vec<String> =
            moves.iter().take(2).map(|(_, d)| format!("{} {}", if u[d.index()] > 0.0 { "raises" } else { "lowers" }, d.label())).collect();
        if !said.is_empty() {
            parts.push(said.join(" and "));
        }
    }
    if parts.is_empty() {
        parts.push(if c.anchor { "the look you named".to_owned() } else { "fine-tunes the balance".to_owned() });
    }
    let s = parts.join("; ");
    let mut cs = s.chars();
    cs.next().map(|f| f.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
}
