//! NeoAgent: turns a text prompt or a reference image into a new NeoDAG node.
//!
//! NeoAgent is a *classifier and composer*, not a language model. It runs locally, needs no
//! downloaded weights, is deterministic, and can explain every block it chooses:
//!
//! * **Look Space** ([`descriptor`]): 32 interpretable measurements of how an image looks.
//! * **Library** ([`library`]): every composite node of the graph, measured in Look Space.
//! * **Prompt** ([`text`], [`lexicon`]): a 143-concept vocabulary with intensity, negation and typo
//!   handling turns words into a Look Space target; [`retrieval`] finds nodes by name and tag.
//! * **Reference** ([`reference`]): a reference image is fitted with genesis operations, classified
//!   into concepts, and compared with the library's looks.
//! * **Composer** ([`compose`]): chooses nodes and strengths, orders them, and refines them against
//!   real renders.
//!
//! The result is a [`Proposal`]: a stack of blocks that becomes a new node, connected to the nodes it
//! uses, through ordinary graph commands.

pub mod compose;
pub mod descriptor;
pub mod lexicon;
pub mod library;
pub mod probe;
pub mod reference;
pub mod retrieval;
pub mod text;

use std::collections::{BTreeMap, BTreeSet};

use neodag::{Command, Edge, Graph, Mode, Node, NodeId, Origin, ParamSpec};
use neofx::{Image, RenderError, Renderer};

use crate::compose::{Choice, Options, Target};
use crate::descriptor::{Descriptor, describe};
use crate::library::{Knob, Library};
use crate::probe::{Probe, Step};
use crate::retrieval::Index;
use crate::text::Intent;

/// The macro every agent node gets: how much of the proposed look applies.
pub const INTENSITY: &str = "intensity";
/// Top of the intensity macro (1 is the look as proposed).
pub const INTENSITY_TOP: f64 = 1.5;

/// Why the agent could not help.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("NeoAgent did not understand {unknown:?}; try words like {suggestions:?}")]
    NotUnderstood { unknown: Vec<String>, suggestions: Vec<String> },
    #[error("rendering failed: {0}")]
    Render(String),
    #[error(transparent)]
    Graph(#[from] neodag::Error),
}

impl From<RenderError> for AgentError {
    fn from(e: RenderError) -> Self {
        AgentError::Render(format!("{e:?}"))
    }
}

/// Which kind of proposal this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Looks and adjustments balanced against each other.
    Balanced,
    /// Built only from small nodes (levels 1 and 2), for the most control.
    FineGrained,
    /// A different main ingredient.
    Alternative,
    /// A reference matched with fitted settings.
    Matched,
    /// The closest library look, then fitted to the reference.
    ClosestLook,
    /// A reference approximated with library nodes only.
    FromLibrary,
}

impl Variant {
    pub fn label(self) -> &'static str {
        match self {
            Variant::Balanced => "Balanced",
            Variant::FineGrained => "Fine-grained",
            Variant::Alternative => "Alternative",
            Variant::Matched => "Matched",
            Variant::ClosestLook => "Closest look",
            Variant::FromLibrary => "From your library",
        }
    }
}

/// What a block of a proposal uses.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A node already in the graph.
    Existing(NodeId),
    /// A new helper node of the proposal (index into [`Proposal::helpers`]).
    Helper(usize),
}

/// One block of a proposed stack.
#[derive(Clone, Debug)]
pub struct Block {
    pub source: Source,
    pub name: String,
    pub strength: f32,
    pub knob: Knob,
    pub reason: String,
}

/// A new node the proposal needs (for example the fitted tone of a reference).
#[derive(Clone, Debug)]
pub struct Helper {
    /// Added to the proposal's name.
    pub suffix: String,
    pub description: String,
    pub steps: Vec<Step>,
}

/// A proposed stack.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub name: String,
    pub variant: Variant,
    pub blocks: Vec<Block>,
    pub helpers: Vec<Helper>,
    pub tags: Vec<String>,
    /// What the agent understood and did, in sentences.
    pub notes: Vec<String>,
    /// Concepts recognised, with weights (prompt) or the share of the change they explain
    /// (reference).
    pub concepts: Vec<(String, f32)>,
    /// Library looks close to a reference, with the share of the distance each closes.
    pub similar: Vec<(NodeId, f32)>,
    /// 0..1: how well the proposal answers.
    pub confidence: f32,
    pub before: Descriptor,
    pub after: Descriptor,
}

impl Proposal {
    /// The graph commands that add this proposal as new nodes: helpers first, then the main node,
    /// whose paths connect to the nodes it uses.
    pub fn commands(&self, g: &Graph) -> Vec<Command> {
        let main_id = g.fresh_node_id("agent", &self.name);
        let mut taken: BTreeSet<NodeId> = BTreeSet::from([main_id.clone()]);
        let mut helper_ids = Vec::new();
        let mut out = Vec::new();
        for h in &self.helpers {
            let mut id = g.fresh_node_id("agent", &format!("{} {}", self.name, h.suffix));
            let mut k = 2;
            while taken.contains(&id) {
                id = g.fresh_node_id("agent", &format!("{} {} {k}", self.name, h.suffix));
                k += 1;
            }
            taken.insert(id.clone());
            let mut node = Node::composite(&id, &format!("{} · {}", self.name, h.suffix), Mode::Chain);
            node.origin = Origin::Agent;
            node.family = "Agent".into();
            node.tags = vec!["agent".into(), "match".into()];
            node.description = h.description.clone();
            if let Some(inputs) = node.inputs_mut() {
                for s in &h.steps {
                    let mut e = Edge::to(&s.node);
                    for (k, v) in &s.values.0 {
                        e = e.value(k, v.clone());
                    }
                    inputs.push(e.opacity(f64::from(s.opacity)));
                }
            }
            out.push(Command::NodeInsert { node: Box::new(node) });
            helper_ids.push(id);
        }
        let mut node = Node::composite(&main_id, &self.name, Mode::Chain);
        node.origin = Origin::Agent;
        node.family = "Agent".into();
        node.tags = self.tags.clone();
        node.description = self.notes.join(" ");
        if let Some(m) = node.macros_mut() {
            m.push(
                ParamSpec::number(INTENSITY, "Intensity", 0.0, INTENSITY_TOP, 1.0).help("How much of the look applies: 1 is as proposed"),
            );
        }
        if let Some(inputs) = node.inputs_mut() {
            for b in &self.blocks {
                let source = match &b.source {
                    Source::Existing(id) => id.clone(),
                    Source::Helper(i) => helper_ids.get(*i).cloned().unwrap_or_default(),
                };
                let mut e = b.knob.edge(&source, b.strength, INTENSITY, INTENSITY_TOP);
                e.label = Some(b.reason.clone());
                inputs.push(e);
            }
        }
        out.push(Command::NodeInsert { node: Box::new(node) });
        out
    }

    /// Adds the proposal to the graph. Returns the new main node.
    pub fn apply(&self, g: &mut Graph) -> Result<NodeId, AgentError> {
        let mut last = None;
        let mut done = Vec::new();
        for c in self.commands(g) {
            match c.apply(g) {
                Ok(o) => {
                    last = o.node.clone();
                    done.extend(o.node);
                }
                Err(e) => {
                    // All or nothing: take back the helpers already added.
                    for id in done.iter().rev() {
                        let _ = g.remove(id);
                    }
                    return Err(e.into());
                }
            }
        }
        last.ok_or_else(|| AgentError::Graph(neodag::Error::Invalid("the proposal made no node".into())))
    }

    /// The stack as text, block by block.
    pub fn stack_text(&self) -> String {
        let mut s = format!("{} ({})\n", self.name, self.variant.label());
        for (i, b) in self.blocks.iter().enumerate() {
            let last = i + 1 == self.blocks.len();
            s.push_str(&format!("{} {} · {:.0}% · {}\n", if last { "└─" } else { "├─" }, b.name, b.strength * 100.0, b.reason));
            if let Source::Helper(h) = b.source
                && let Some(h) = self.helpers.get(h)
            {
                for (j, st) in h.steps.iter().enumerate() {
                    let pad = if last { "   " } else { "│  " };
                    let branch = if j + 1 == h.steps.len() { "└─" } else { "├─" };
                    s.push_str(&format!("{pad}{branch} {}\n", st.node.trim_start_matches("g.")));
                }
            }
        }
        s
    }
}

/// The agent: a measured library and a renderer.
#[derive(Debug)]
pub struct Agent {
    pub library: Library,
    renderer: Renderer,
}

impl Default for Agent {
    fn default() -> Self {
        Self::new()
    }
}

fn title(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn prompt_name(intent: &Intent) -> String {
    // "No" stays: "warm and moody but no grain" is not a grainy look.
    let skip = |t: &str| lexicon::STOP.contains(&t) || t.bytes().all(|b| b.is_ascii_digit());
    let mut words: Vec<String> = Vec::new();
    for t in text::normalize(&intent.prompt) {
        if !skip(&t) && !words.contains(&t) {
            words.push(t);
        }
    }
    words.truncate(5);
    if words.is_empty() { "Agent Look".to_owned() } else { title(&words) }
}

impl Agent {
    /// An agent that measures the library on the built-in sample scene.
    pub fn new() -> Self {
        Self::with_probe(Probe::sample())
    }

    pub fn with_probe(probe: Probe) -> Self {
        Self { library: Library::new(probe), renderer: Renderer::new(256 << 20) }
    }

    /// Measures every node that is new or changed. Call after editing the graph.
    pub fn prepare(&mut self, g: &Graph) -> Result<(), AgentError> {
        self.library.sync(g);
        self.library.work(g, &mut self.renderer, usize::MAX)?;
        Ok(())
    }

    /// Measures up to `max` nodes (for spreading the work over frames). Returns how many are left.
    pub fn prepare_some(&mut self, g: &Graph, max: usize) -> Result<usize, AgentError> {
        if self.library.pending() == 0 {
            self.library.sync(g);
        }
        Ok(self.library.work(g, &mut self.renderer, max)?)
    }

    fn proposal_from(
        &mut self,
        g: &Graph,
        probe: &Probe,
        mut picks: Vec<Choice>,
        target: &Target,
        display: &BTreeMap<String, String>,
    ) -> Result<(Vec<Block>, Descriptor, f32), AgentError> {
        compose::order(&self.library, g, &mut picks);
        let (after, err) = compose::refine(&self.library, probe, &mut self.renderer, g, &mut picks, target)?;
        compose::prune(&mut picks);
        let err0 = compose::error(&self.library, probe, target, &picks, &probe.base);
        let quality = if target.is_empty() {
            picks.iter().filter(|c| c.anchor).map(|c| c.relevance.score).fold(0.0f32, f32::max)
        } else {
            (1.0 - err / err0.max(1e-6)).clamp(0.0, 1.0)
        };
        let blocks = picks
            .iter()
            .filter_map(|c| {
                let p = self.library.profiles.get(&c.node)?;
                Some(Block {
                    source: Source::Existing(c.node.clone()),
                    name: p.name.clone(),
                    strength: c.strength,
                    knob: p.knob.clone(),
                    reason: compose::reason(&self.library, c, target, display),
                })
            })
            .collect();
        Ok((blocks, after, quality))
    }

    /// Proposals for a text prompt, applied to `image` (or the sample scene).
    pub fn from_prompt(&mut self, g: &Graph, prompt: &str, image: Option<&Image>) -> Result<Vec<Proposal>, AgentError> {
        self.prepare(g)?;
        let intent = text::parse(prompt);
        let index = Index::build(g);
        let target = Target::from_intent(&intent);
        let probe = image.map_or_else(|| self.library.probe.clone(), Probe::new);
        let mut display = BTreeMap::new();
        for t in text::normalize(prompt) {
            display.entry(text::stem(&t)).or_insert(t);
        }
        for h in &intent.hits {
            for t in h.concept.tags {
                display.entry(text::stem(t)).or_insert_with(|| (*t).to_owned());
            }
        }
        let mut understood: Vec<String> = Vec::new();
        for h in &intent.hits {
            let mut s = h.concept.key.replace('_', " ");
            if h.forbid {
                s = format!("no {s}");
            } else if h.sign < 0.0 {
                s = format!("less {s}");
            } else if h.weight > 1.2 {
                s = format!("strong {s}");
            } else if h.weight < 0.8 {
                s = format!("subtle {s}");
            }
            if let Some(c) = &h.corrected {
                s.push_str(&format!(" (read “{}” as “{c}”)", h.words));
            }
            understood.push(s);
        }
        let mut notes = Vec::new();
        if !understood.is_empty() {
            notes.push(format!("Understood: {}.", understood.join(", ")));
        }
        if !intent.unknown.is_empty() {
            notes.push(format!("Searched the library for: {}.", intent.unknown.join(", ")));
        }

        let looks = intent.hits.iter().filter(|h| !h.forbid && h.concept.kind == lexicon::Kind::Look).count();
        let base = Options { max_anchors: looks.clamp(1, 3), ..Options::default() };
        let balanced = compose::choose(&self.library, g, &target, Some((&index, &intent)), &base);
        // The alternative is built around a different main ingredient: the block the stack opens
        // with, not a finishing touch such as a border.
        let first = {
            let mut picks = balanced.0.clone();
            compose::order(&self.library, g, &mut picks);
            picks.first().map(|c| c.node.clone())
        };
        let mut runs = vec![(Variant::Balanced, balanced)];
        let fine = Options { max_level: Some(2), relevance_weight: 0.2, max_picks: 7, ..base.clone() };
        runs.push((Variant::FineGrained, compose::choose(&self.library, g, &target, Some((&index, &intent)), &fine)));
        if let Some(first) = first {
            let alt = Options { exclude: BTreeSet::from([first]), ..base.clone() };
            runs.push((Variant::Alternative, compose::choose(&self.library, g, &target, Some((&index, &intent)), &alt)));
        }
        let name = prompt_name(&intent);
        let tags: Vec<String> = std::iter::once("agent".to_owned())
            .chain(intent.hits.iter().filter(|h| !h.forbid).map(|h| h.concept.key.replace('_', "-")))
            .collect();
        let concepts: Vec<(String, f32)> =
            intent.hits.iter().map(|h| (h.concept.key.to_owned(), if h.forbid { 0.0 } else { h.weight * h.sign })).collect();
        let mut seen: Vec<BTreeSet<NodeId>> = Vec::new();
        let mut out = Vec::new();
        for (variant, (picks, left)) in runs {
            let set: BTreeSet<NodeId> = picks.iter().map(|c| c.node.clone()).collect();
            if picks.is_empty() || seen.contains(&set) {
                continue;
            }
            seen.push(set);
            let (blocks, after, quality) = self.proposal_from(g, &probe, picks, &left, &display)?;
            out.push(Proposal {
                name: name.clone(),
                variant,
                blocks,
                helpers: Vec::new(),
                tags: tags.clone(),
                notes: notes.clone(),
                concepts: concepts.clone(),
                similar: Vec::new(),
                confidence: (0.35 * intent.coverage + 0.65 * quality).clamp(0.0, 1.0),
                before: probe.base.clone(),
                after,
            });
        }
        // Another way that lands far short of the best one is noise, not a choice.
        let best = out.iter().map(|p| p.confidence).fold(0.0f32, f32::max);
        out.retain(|p| p.variant == Variant::Balanced || p.confidence >= (best - 0.3).min(0.6));
        if out.is_empty() {
            let unknown = if intent.unknown.is_empty() { vec![intent.prompt.clone()] } else { intent.unknown.clone() };
            let suggestions = unknown.iter().flat_map(|w| text::suggestions(w, 3)).map(str::to_owned).collect();
            return Err(AgentError::NotUnderstood { unknown, suggestions });
        }
        Ok(out)
    }

    /// Proposals that make `image` (or the sample scene) look like `reference`.
    pub fn from_reference(&mut self, g: &Graph, reference: &Image, image: Option<&Image>) -> Result<Vec<Proposal>, AgentError> {
        self.prepare(g)?;
        let probe = image.map_or_else(|| self.library.probe.clone(), Probe::new);
        let goal = describe(reference);
        let lib = &self.library;
        let d0 = reference::distance(lib, &probe.base, &goal).max(1e-6);
        let concepts = reference::concepts(lib, &probe.base, &goal);
        let similar = reference::similar(lib, &probe.base, &goal, 3);
        let words: Vec<String> = concepts.iter().filter(|(_, share)| *share >= 0.15).take(2).map(|(c, _)| c.forms[0].to_owned()).collect();
        let name = if words.is_empty() { "Reference Match".to_owned() } else { format!("{} Match", title(&words)) };
        let mut tags: Vec<String> = vec!["agent".into(), "reference".into()];
        tags.extend(concepts.iter().map(|(c, _)| c.key.replace('_', "-")));
        let mut notes = Vec::new();
        if !concepts.is_empty() {
            let said: Vec<String> = concepts.iter().map(|(c, s)| format!("{} ({:.0}%)", c.forms[0], s * 100.0)).collect();
            notes.push(format!("The reference reads as: {}.", said.join(", ")));
        }
        if !similar.is_empty() {
            let said: Vec<String> = similar
                .iter()
                .map(|(id, s)| format!("{} ({:.0}% of the way)", g.node(id).map_or(id.as_str(), |n| n.name.as_str()), s * 100.0))
                .collect();
            notes.push(format!("Closest library looks: {}.", said.join(", ")));
        }
        let concept_scores: Vec<(String, f32)> = concepts.iter().map(|(c, s)| (c.key.to_owned(), *s)).collect();
        let mut out = Vec::new();
        let make = |variant: Variant, blocks: Vec<Block>, helpers: Vec<Helper>, after: Descriptor, extra: Vec<String>, lib: &Library| {
            let mut n = notes.clone();
            n.extend(extra);
            Proposal {
                name: name.clone(),
                variant,
                blocks,
                helpers,
                tags: tags.clone(),
                notes: n,
                concepts: concept_scores.clone(),
                similar: similar.clone(),
                confidence: (1.0 - reference::distance(lib, &after, &goal) / d0).clamp(0.0, 1.0),
                before: probe.base.clone(),
                after,
            }
        };
        let hashes = neofx::render::structure_hashes(g);

        // 1. Fitted with genesis operations.
        let fit = reference::fit(&probe, &mut self.renderer, g, &[], &goal, reference)?;
        let (blocks, helpers, steps) = fitted_blocks(&fit, &[]);
        if !blocks.is_empty() {
            let after = probe.measure(&mut self.renderer, g, &hashes, &steps)?;
            out.push(make(Variant::Matched, blocks, helpers, after, vec![format!("Fitted: {}.", fit.notes.join("; "))], &self.library));
        }

        // 2. The closest look, then fitted.
        if let Some((look, _)) = similar.first()
            && let Some(p) = self.library.profiles.get(look)
        {
            let lead = Block {
                source: Source::Existing(look.clone()),
                name: p.name.clone(),
                strength: p.s_ref,
                knob: p.knob.clone(),
                reason: "Closest library look".into(),
            };
            let prefix = vec![p.knob.step(look, p.s_ref)];
            let fit = reference::fit(&probe, &mut self.renderer, g, &prefix, &goal, reference)?;
            let (mut blocks, helpers, steps) = fitted_blocks(&fit, &prefix);
            blocks.insert(0, lead);
            let after = probe.measure(&mut self.renderer, g, &hashes, &steps)?;
            let extra = if fit.notes.is_empty() { Vec::new() } else { vec![format!("Then fitted: {}.", fit.notes.join("; "))] };
            out.push(make(Variant::ClosestLook, blocks, helpers, after, extra, &self.library));
        }

        // 3. Library nodes only.
        let target = Target::from_difference(&self.library, &goal, &probe.base, &reference::MATCH_DIMS);
        let (picks, _) = compose::choose(&self.library, g, &target, None, &Options { relevance_weight: 0.0, ..Options::default() });
        if !picks.is_empty() {
            let (blocks, after, _) = self.proposal_from(g, &probe, picks, &target, &BTreeMap::new())?;
            let p = make(Variant::FromLibrary, blocks, Vec::new(), after, Vec::new(), &self.library);
            // Only worth showing when the library gets reasonably close by itself.
            if p.confidence >= 0.3 {
                out.push(p);
            }
        }
        out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        Ok(out)
    }
}

/// Turns a fit into helper blocks, and the steps that render prefix + fit.
fn fitted_blocks(fit: &reference::Fit, prefix: &[Step]) -> (Vec<Block>, Vec<Helper>, Vec<Step>) {
    let mut blocks = Vec::new();
    let mut helpers = Vec::new();
    let mut steps = prefix.to_vec();
    for (suffix, part, reason) in [("Tone & Colour", &fit.tone, "Fitted tone and colour"), ("Texture", &fit.texture, "Fitted texture")] {
        if part.is_empty() {
            continue;
        }
        steps.extend(part.iter().cloned());
        let ops: Vec<&str> = part.iter().map(|s| s.node.trim_start_matches("g.")).collect();
        helpers.push(Helper {
            suffix: suffix.into(),
            description: format!("Fitted by NeoAgent to a reference: {}.", ops.join(", ")),
            steps: part.clone(),
        });
        blocks.push(Block {
            source: Source::Helper(helpers.len() - 1),
            name: suffix.into(),
            strength: 1.0,
            knob: Knob::Opacity,
            reason: reason.into(),
        });
    }
    (blocks, helpers, steps)
}

#[cfg(test)]
mod tests;
