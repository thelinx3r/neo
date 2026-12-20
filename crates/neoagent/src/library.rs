//! The library as the agent knows it: every composite node of the NeoDAG, measured in Look Space.
//!
//! Each node is rendered once on the probe at its designed strength and the change it makes is
//! kept as its *profile*. Profiles are keyed by the node's structure hash, so after an edit only the
//! nodes that changed (and those built on them) are measured again. Profiling can run in slices,
//! so an interactive app can spread it over frames.

use std::collections::{BTreeMap, BTreeSet};

use neodag::{Binding, Edge, Graph, Link, Node, NodeId, NodeKind, Origin, ParamKind, Params, Value};
use neofx::{RenderError, Renderer};

use crate::descriptor::{Descriptor, Dim};
use crate::probe::{Probe, Step};

/// The one control the agent turns on a node it uses.
#[derive(Clone, Debug, PartialEq)]
pub enum Knob {
    /// The node's own `amount` macro, from its minimum (0) to its maximum (1).
    Amount { key: String, min: f64, max: f64 },
    /// How much of the node shows.
    Opacity,
}

impl Knob {
    pub fn of(node: &Node) -> Self {
        if let NodeKind::Composite { macros, .. } = &node.kind
            && let Some(m) = macros.iter().find(|m| m.key == "amount")
            && let ParamKind::Number { min, max, .. } = m.kind
            && max > min
        {
            return Knob::Amount { key: m.key.clone(), min, max };
        }
        Knob::Opacity
    }

    /// The strength (0..1) the node was designed to be used at.
    pub fn designed(&self, node: &Node) -> f32 {
        match self {
            Knob::Amount { key, min, max } => {
                let d = node.settings().iter().find(|s| &s.key == key).and_then(|s| s.default_value().as_f64()).unwrap_or(*min);
                (((d - min) / (max - min)) as f32).clamp(0.05, 1.0)
            }
            Knob::Opacity => 1.0,
        }
    }

    /// The step that uses `node` at strength `s`.
    pub fn step(&self, node: &str, s: f32) -> Step {
        match self {
            Knob::Amount { key, min, max } => {
                let mut values = Params::default();
                values.set(key, Value::Num(min + (max - min) * f64::from(s.clamp(0.0, 1.0))));
                Step::new(node, values, 1.0)
            }
            Knob::Opacity => Step::new(node, Params::default(), s.clamp(0.0, 1.0)),
        }
    }

    /// The path that uses `source` at strength `s`, scaled by the parent macro `intensity`
    /// (range 0..`top`, so the strength is reached at intensity 1).
    pub fn edge(&self, source: &str, s: f32, intensity: &str, top: f64) -> Edge {
        let s = f64::from(s.clamp(0.0, 1.0));
        let link = |from: f64, at_one: f64| {
            Binding::Link(Link { macro_key: intensity.to_owned(), from, to: from + (at_one - from) * top, curve: Default::default() })
        };
        let mut e = Edge::to(source);
        match self {
            Knob::Amount { key, min, max } => {
                e.values.insert(key.clone(), link(*min, min + (max - min) * s));
            }
            Knob::Opacity => e.opacity = link(0.0, s),
        }
        e
    }
}

/// What one node does to the probe.
#[derive(Clone, Debug)]
pub struct Profile {
    pub node: NodeId,
    pub name: String,
    pub knob: Knob,
    /// The strength it was measured at.
    pub s_ref: f32,
    /// The change it made, at `s_ref`.
    pub delta: Descriptor,
    pub level: u32,
    pub ops: BTreeSet<String>,
    pub origin: Origin,
    hash: u64,
}

/// Every composite node, measured.
#[derive(Debug)]
pub struct Library {
    pub probe: Probe,
    pub profiles: BTreeMap<NodeId, Profile>,
    /// How big an ordinary change of each dimension is, over the library.
    pub typical: [f32; Dim::COUNT],
    pending: Vec<NodeId>,
}

/// Smallest typical change per dimension (so a dimension few nodes touch still has a sane unit).
fn floor(d: Dim) -> f32 {
    if d.is_tonal() { 0.04 } else { 0.06 }
}

impl Library {
    pub fn new(probe: Probe) -> Self {
        Self { probe, profiles: BTreeMap::new(), typical: Dim::ALL.map(floor), pending: Vec::new() }
    }

    /// Finds the nodes that are new or changed since they were measured, and forgets deleted ones.
    pub fn sync(&mut self, g: &Graph) {
        let hashes = neofx::render::structure_hashes(g);
        self.profiles.retain(|id, p| hashes.get(id) == Some(&p.hash) && g.node(id).is_some_and(|n| !n.is_genesis()));
        self.pending = g.composites().iter().map(|n| n.id.clone()).filter(|id| !self.profiles.contains_key(id)).collect();
    }

    /// Nodes still waiting to be measured.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Measures up to `max` waiting nodes. Returns how many are left.
    pub fn work(&mut self, g: &Graph, r: &mut Renderer, max: usize) -> Result<usize, RenderError> {
        let hashes = neofx::render::structure_hashes(g);
        let levels = g.levels();
        for _ in 0..max {
            let Some(id) = self.pending.pop() else { break };
            let Some(node) = g.node(&id) else { continue };
            let knob = Knob::of(node);
            let s_ref = knob.designed(node);
            let m = self.probe.measure(r, g, &hashes, &[knob.step(&id, s_ref)])?;
            let profile = Profile {
                node: id.clone(),
                name: node.name.clone(),
                delta: m.minus(&self.probe.base),
                knob,
                s_ref,
                level: levels.get(&id).copied().unwrap_or(1),
                ops: g.genesis_ops(&id),
                origin: node.origin,
                hash: hashes.get(&id).copied().unwrap_or(0),
            };
            self.profiles.insert(id, profile);
        }
        if self.pending.is_empty() {
            self.update_typical();
        }
        Ok(self.pending.len())
    }

    /// Syncs and measures everything.
    pub fn build(probe: Probe, g: &Graph, r: &mut Renderer) -> Result<Self, RenderError> {
        let mut lib = Self::new(probe);
        lib.sync(g);
        lib.work(g, r, usize::MAX)?;
        Ok(lib)
    }

    fn update_typical(&mut self) {
        // One typical unit is half of a strong change: half the 90th percentile of what the
        // library's nodes do to that dimension.
        for d in Dim::ALL {
            let mut v: Vec<f32> = self.profiles.values().map(|p| p.delta.get(d).abs()).collect();
            v.sort_by(f32::total_cmp);
            let p90 = if v.is_empty() { 0.0 } else { v[((v.len() - 1) as f32 * 0.9) as usize] };
            self.typical[d.index()] = (0.5 * p90).max(floor(d));
        }
    }

    /// A node's change per unit of strength, in typical units.
    pub fn unit(&self, p: &Profile) -> [f32; Dim::COUNT] {
        let mut u = [0.0; Dim::COUNT];
        for d in Dim::ALL {
            u[d.index()] = p.delta.get(d) / self.typical[d.index()] / p.s_ref.max(0.05);
        }
        u
    }

    /// A description difference in typical units.
    pub fn normalized(&self, delta: &Descriptor) -> [f32; Dim::COUNT] {
        let mut u = [0.0; Dim::COUNT];
        for d in Dim::ALL {
            u[d.index()] = delta.get(d) / self.typical[d.index()];
        }
        u
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_library_is_measured_and_its_profiles_say_what_nodes_do() {
        let g = neodag::stock::graph().expect("stock");
        let mut r = Renderer::default();
        let lib = Library::build(Probe::sample(), &g, &mut r).expect("build");
        assert_eq!(lib.profiles.len(), g.composites().len());
        let warm = &lib.profiles["m.warm"];
        let cool = &lib.profiles["m.cool"];
        assert!(warm.delta.get(Dim::Warmth) > 0.0 && cool.delta.get(Dim::Warmth) < 0.0);
        assert!(lib.profiles["m.bw"].delta.get(Dim::Mono) > 0.5);
        let grain = lib.profiles.values().filter(|p| p.node.contains("grain")).map(|p| p.delta.get(Dim::Noise)).fold(0.0f32, f32::max);
        assert!(grain > lib.typical[Dim::Noise.index()] * 0.5);
        assert!(lib.typical.iter().all(|t| *t > 0.0));
        // Editing one node re-measures only what changed.
        let mut g2 = g.clone();
        let mut lib2 = lib;
        neodag::Command::MacroAdd { id: "m.warm".into(), spec: neodag::ParamSpec::number("extra", "Extra", 0.0, 1.0, 0.5) }
            .apply(&mut g2)
            .expect("edit");
        lib2.sync(&g2);
        assert!(
            lib2.pending() >= 1 && lib2.pending() < g2.composites().len() / 2,
            "only m.warm and what is built on it: {}",
            lib2.pending()
        );
    }
}
