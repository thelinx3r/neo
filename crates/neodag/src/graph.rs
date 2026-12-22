//! The NeoDAG itself: nodes, the paths (edges) that carry values between them, and the graph.
//!
//! - A **genesis node** (`g.<op>`) is one operation from the [`crate::catalog`]. Level 0.
//! - A **composite node** combines other nodes. Each incoming [`Edge`] is a *path* that carries
//!   the configuration of its source for this use: the values of the source's settings (or
//!   links from them to this node's macros), how strongly it applies, how it blends, and where.
//! - A composite node declares **macros**: its own settings, which the paths above it set. That
//!   is how a configuration becomes a component of a higher-level configuration.
//! - A node's **level** is one more than its highest input, so a path may skip any number of
//!   levels, and there is no top.
//!
//! The graph never holds a cycle: [`Graph::connect`] refuses a path that would close one.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::catalog::{Category, GenesisSpec, catalog};
use crate::error::{Error, Result};
use crate::param::{ParamSpec, Params, Value, valid_key};

/// A node id: `g.<op>` for genesis nodes; anything of `[A-Za-z0-9._-]` (1-96) otherwise.
pub type NodeId = String;

/// An edge id, unique within the graph.
pub type EdgeId = u64;

/// How a composite node combines its inputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Each input works on the result of the one before it (a stack of adjustments).
    #[default]
    Chain,
    /// Every input works on this node's input, and the results are blended together in order
    /// (how presets are blended with one another).
    Mix,
}

/// How a path's result is composited over what is below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    HardLight,
    ColorDodge,
    ColorBurn,
    Darken,
    Lighten,
    Difference,
    Exclusion,
    Add,
    Subtract,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl BlendMode {
    pub const ALL: [BlendMode; 18] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::HardLight,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Add,
        BlendMode::Subtract,
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::HardLight => "Hard Light",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::Darken => "Darken",
            BlendMode::Lighten => "Lighten",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Add => "Add",
            BlendMode::Subtract => "Subtract",
            BlendMode::Hue => "Hue",
            BlendMode::Saturation => "Saturation",
            BlendMode::Color => "Color",
            BlendMode::Luminosity => "Luminosity",
        }
    }

    fn is_normal(&self) -> bool {
        *self == BlendMode::Normal
    }
}

/// What a path's mask measures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MaskSource {
    /// Brightness (0 black – 1 white).
    #[default]
    Luma,
    /// Colourfulness (0 grey – 1 fully saturated).
    Saturation,
    /// Distance from the frame's centre (0 centre – 1 corner).
    Radial,
    /// The picture's subject (1 on the subject – 0 behind it); inverted, the background. It
    /// follows the subject's own edge, so `lo`, `hi` and `soft` do not apply; [`Mask::grow`] and
    /// [`Mask::feather`] shape the edge instead.
    Subject,
}

/// Limits a path to part of the image: where `source` lies in `lo..=hi`, with soft edges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mask {
    #[serde(default)]
    pub source: MaskSource,
    pub lo: f32,
    pub hi: f32,
    #[serde(default = "default_soft")]
    pub soft: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub invert: bool,
    /// Moves the subject's edge outwards (or inwards, when negative), in length units.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub grow: f32,
    /// Softens the subject's edge over this distance, in length units.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub feather: f32,
}

fn default_soft() -> f32 {
    0.1
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

impl Mask {
    /// Limits a path to where `source` lies in `lo..=hi`, with edges `soft` wide.
    pub const fn range(source: MaskSource, lo: f32, hi: f32, soft: f32) -> Self {
        Self { source, lo, hi, soft, invert: false, grow: 0.0, feather: 0.0 }
    }

    /// Limits a path to the picture's subject.
    pub const fn subject() -> Self {
        Self { source: MaskSource::Subject, lo: 0.0, hi: 1.0, soft: 0.0, invert: false, grow: 0.0, feather: 0.0 }
    }

    /// Limits a path to everything but the subject.
    pub const fn background() -> Self {
        Self { invert: true, ..Self::subject() }
    }

    /// How much of the path applies at a measured value `v` (0..=1). A range that starts at the
    /// very lowest value, or ends at the highest, has no soft edge there: "the shadows" include
    /// pure black.
    pub fn weight(&self, v: f32) -> f32 {
        let s = self.soft.max(1e-4);
        let up = if self.lo <= 0.0 { 1.0 } else { smoothstep(self.lo - s, self.lo + s, v) };
        let down = if self.hi >= 1.0 { 1.0 } else { 1.0 - smoothstep(self.hi - s, self.hi + s, v) };
        let w = (up * down).clamp(0.0, 1.0);
        if self.invert { 1.0 - w } else { w }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The shape of a macro link's response.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Curve {
    #[default]
    Linear,
    /// Slow at both ends (smoothstep).
    Smooth,
    /// Slow start, fast end (t²).
    EaseIn,
    /// Fast start, slow end.
    EaseOut,
    /// The setting takes the macro's own value, unchanged: how a control reaches a setting deep
    /// inside a look exactly (`from` and `to` are not used). The only curve for switches, choices
    /// and colours.
    Direct,
}

impl Curve {
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Linear | Curve::Direct => t,
            Curve::Smooth => t * t * (3.0 - 2.0 * t),
            Curve::EaseIn => t * t,
            Curve::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
        }
    }

    fn is_linear(&self) -> bool {
        *self == Curve::Linear
    }
}

/// A link from a setting to a macro of the parent: as the macro goes from its minimum to its
/// maximum, the setting goes from `from` to `to` along `curve`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    #[serde(rename = "macro")]
    pub macro_key: String,
    pub from: f64,
    pub to: f64,
    #[serde(default, skip_serializing_if = "Curve::is_linear")]
    pub curve: Curve,
}

impl Link {
    /// A link that hands on the macro's value unchanged.
    pub fn direct(macro_key: &str) -> Self {
        Self { macro_key: macro_key.to_owned(), from: 0.0, to: 0.0, curve: Curve::Direct }
    }
}

/// What a path carries for one setting: a fixed value, or a link to a parent macro.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Binding {
    Link(Link),
    Const(Value),
}

/// Reads a [`Binding`]: an object is a [`Link`], anything else a constant [`Value`] (the
/// untagged form, read directly rather than buffered).
impl<'de> Deserialize<'de> for Binding {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Binding;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a value or a macro link {\"macro\": …, \"from\": …, \"to\": …}")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> std::result::Result<Binding, E> {
                crate::param::ValueVisitor.visit_bool(v).map(Binding::Const)
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> std::result::Result<Binding, E> {
                crate::param::ValueVisitor.visit_f64(v).map(Binding::Const)
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> std::result::Result<Binding, E> {
                crate::param::ValueVisitor.visit_i64(v).map(Binding::Const)
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> std::result::Result<Binding, E> {
                crate::param::ValueVisitor.visit_u64(v).map(Binding::Const)
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> std::result::Result<Binding, E> {
                crate::param::ValueVisitor.visit_str(v).map(Binding::Const)
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> std::result::Result<Binding, E> {
                crate::param::ValueVisitor.visit_string(v).map(Binding::Const)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, seq: A) -> std::result::Result<Binding, A::Error> {
                crate::param::ValueVisitor.visit_seq(seq).map(Binding::Const)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> std::result::Result<Binding, A::Error> {
                Link::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(Binding::Link)
            }
        }
        d.deserialize_any(V)
    }
}

impl Binding {
    pub fn num(x: f64) -> Self {
        Binding::Const(Value::Num(x))
    }

    /// The value under the parent's macro values.
    pub fn eval(&self, macros: &[ParamSpec], values: &Params) -> Option<Value> {
        match self {
            Binding::Const(v) => Some(v.clone()),
            Binding::Link(l) => {
                let spec = macros.iter().find(|m| m.key == l.macro_key)?;
                if l.curve == Curve::Direct || !spec.is_linkable() {
                    return Some(values.0.get(&l.macro_key).cloned().unwrap_or_else(|| spec.default_value()));
                }
                let x = values.0.get(&l.macro_key).and_then(Value::as_f64).unwrap_or_else(|| spec.default_value().as_f64().unwrap_or(0.0));
                let t = spec.to_unit(x).unwrap_or(0.0);
                Some(Value::Num(l.from + (l.to - l.from) * l.curve.apply(t)))
            }
        }
    }
}

fn one() -> Binding {
    Binding::num(1.0)
}

fn is_one(b: &Binding) -> bool {
    *b == Binding::num(1.0)
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// A path: one use of `source` inside a composite node, with the values it is used with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    /// Assigned by the graph; 0 in hand-written files means "assign one".
    #[serde(default)]
    pub id: EdgeId,
    /// The node used (lower in the hierarchy).
    pub source: NodeId,
    /// Values for the source's settings (genesis parameters, or the source's macros). A
    /// setting left out takes its default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Binding>,
    /// How strongly the result applies (0..=1). May follow a macro.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub opacity: Binding,
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    pub blend: BlendMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Mask>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// Optional note shown on the path (in a project: the name given to this use of an effect).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// In a private copy (see [`crate::project`]): which path of the node its parent was copied
    /// from this one is, so it can be put back as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<u32>,
    /// Editor-only placement of this use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<[f32; 2]>,
}

impl Edge {
    /// A path from `source` with default values.
    pub fn to(source: &str) -> Self {
        Self {
            id: 0,
            source: source.to_owned(),
            values: BTreeMap::new(),
            opacity: one(),
            blend: BlendMode::Normal,
            mask: None,
            enabled: true,
            label: None,
            home: None,
            pos: None,
        }
    }

    /// Sets a constant number.
    #[must_use]
    pub fn set(mut self, key: &str, x: f64) -> Self {
        self.values.insert(key.to_owned(), Binding::num(x));
        self
    }

    /// Sets a constant value.
    #[must_use]
    pub fn value(mut self, key: &str, v: Value) -> Self {
        self.values.insert(key.to_owned(), Binding::Const(v));
        self
    }

    /// Links a setting to a parent macro.
    #[must_use]
    pub fn link(mut self, key: &str, macro_key: &str, from: f64, to: f64) -> Self {
        self.values.insert(key.to_owned(), Binding::Link(Link { macro_key: macro_key.to_owned(), from, to, curve: Curve::Linear }));
        self
    }

    #[must_use]
    pub fn opacity(mut self, o: f64) -> Self {
        self.opacity = Binding::num(o);
        self
    }

    #[must_use]
    pub fn blend(mut self, b: BlendMode) -> Self {
        self.blend = b;
        self
    }
}

/// Where a node came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    /// Built into the operation set.
    Genesis,
    /// Part of the stock NeoDAG that ships with NeoSet.
    Stock,
    /// Made by a person.
    #[default]
    User,
    /// Made by the agent of NeoSet 0.1 (files from then still open).
    Agent,
}

/// What a node is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NodeKind {
    /// One catalog operation.
    Genesis { op: String },
    /// A combination of other nodes.
    Composite {
        #[serde(default)]
        mode: Mode,
        #[serde(default)]
        inputs: Vec<Edge>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        macros: Vec<ParamSpec>,
    },
}

/// Editor-only placement.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeUi {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<[f32; 2]>,
}

impl NodeUi {
    fn is_empty(&self) -> bool {
        self.pos.is_none()
    }
}

/// A node of the NeoDAG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: NodeId,
    pub name: String,
    #[serde(flatten)]
    pub kind: NodeKind,
    /// A free family name for composite nodes ("Film", "Glitch", "Signature").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub family: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub origin: Origin,
    /// The library node this one was made from (a saved preset's origin, a private copy's
    /// original).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<NodeId>,
    /// The preset this node is a private part of. Parts belong to their preset: they are saved,
    /// shown and deleted with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<NodeId>,
    #[serde(default, skip_serializing_if = "NodeUi::is_empty")]
    pub ui: NodeUi,
}

impl Node {
    /// The genesis node of a catalog operation.
    pub fn genesis(spec: &GenesisSpec) -> Self {
        Self {
            id: spec.node_id(),
            name: spec.name.clone(),
            kind: NodeKind::Genesis { op: spec.op.clone() },
            family: spec.category.label().to_owned(),
            tags: spec.tags.clone(),
            description: spec.description.clone(),
            origin: Origin::Genesis,
            based_on: None,
            part_of: None,
            ui: NodeUi::default(),
        }
    }

    /// An empty composite node.
    pub fn composite(id: &str, name: &str, mode: Mode) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: NodeKind::Composite { mode, inputs: Vec::new(), macros: Vec::new() },
            family: String::new(),
            tags: Vec::new(),
            description: String::new(),
            origin: Origin::User,
            based_on: None,
            part_of: None,
            ui: NodeUi::default(),
        }
    }

    pub fn is_genesis(&self) -> bool {
        matches!(self.kind, NodeKind::Genesis { .. })
    }

    /// The catalog entry of a genesis node.
    pub fn spec(&self) -> Option<&'static GenesisSpec> {
        match &self.kind {
            NodeKind::Genesis { op } => catalog().get(op),
            NodeKind::Composite { .. } => None,
        }
    }

    /// The settings a path into this node can set: the operation's parameters, or the macros.
    pub fn settings(&self) -> &[ParamSpec] {
        match &self.kind {
            NodeKind::Genesis { op } => catalog().get(op).map(|s| s.params.as_slice()).unwrap_or(&[]),
            NodeKind::Composite { macros, .. } => macros,
        }
    }

    /// The incoming paths (empty for genesis nodes).
    pub fn inputs(&self) -> &[Edge] {
        match &self.kind {
            NodeKind::Composite { inputs, .. } => inputs,
            NodeKind::Genesis { .. } => &[],
        }
    }

    pub fn inputs_mut(&mut self) -> Option<&mut Vec<Edge>> {
        match &mut self.kind {
            NodeKind::Composite { inputs, .. } => Some(inputs),
            NodeKind::Genesis { .. } => None,
        }
    }

    pub fn macros_mut(&mut self) -> Option<&mut Vec<ParamSpec>> {
        match &mut self.kind {
            NodeKind::Composite { macros, .. } => Some(macros),
            NodeKind::Genesis { .. } => None,
        }
    }

    pub fn mode(&self) -> Mode {
        match &self.kind {
            NodeKind::Composite { mode, .. } => *mode,
            NodeKind::Genesis { .. } => Mode::Chain,
        }
    }

    /// The category a node belongs to (genesis: its catalog family; composite: from its
    /// lowest-stage genesis descendant, found by [`Graph::category_of`]).
    pub fn genesis_category(&self) -> Option<Category> {
        self.spec().map(|s| s.category)
    }
}

/// File-level information.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// The NeoDAG. Genesis nodes are always present.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub meta: Meta,
    nodes: BTreeMap<NodeId, Node>,
    next_edge: EdgeId,
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}

/// Checks a node id.
pub fn valid_node_id(id: &str) -> bool {
    (1..=96).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

impl Graph {
    /// A graph holding only the genesis nodes.
    pub fn new() -> Self {
        let nodes = catalog().all().iter().map(|s| (s.node_id(), Node::genesis(s))).collect();
        Self { meta: Meta::default(), nodes, next_edge: 1 }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.get_mut(id)
    }

    /// Every node, by id.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    /// Node count.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn need(&self, id: &str) -> Result<&Node> {
        self.nodes.get(id).ok_or_else(|| Error::NoNode(id.to_owned()))
    }

    fn need_mut(&mut self, id: &str) -> Result<&mut Node> {
        self.nodes.get_mut(id).ok_or_else(|| Error::NoNode(id.to_owned()))
    }

    /// A fresh edge id.
    pub fn fresh_edge_id(&mut self) -> EdgeId {
        let id = self.next_edge;
        self.next_edge += 1;
        id
    }

    /// An unused node id built from `stem` (`user.warm-fade`, `user.warm-fade-2`, …).
    pub fn fresh_node_id(&self, prefix: &str, stem: &str) -> NodeId {
        let slug: String = stem
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .take(6)
            .collect::<Vec<_>>()
            .join("-");
        let slug = if slug.is_empty() { "node".to_owned() } else { slug };
        let base = format!("{prefix}.{slug}");
        let base: String = base.chars().take(88).collect();
        if !self.nodes.contains_key(&base) {
            return base;
        }
        (2..).map(|i| format!("{base}-{i}")).find(|id| !self.nodes.contains_key(id)).unwrap_or(base)
    }

    /// Adds a composite node. Its paths are checked like [`Graph::connect`] would.
    pub fn insert(&mut self, mut node: Node) -> Result<NodeId> {
        if !valid_node_id(&node.id) {
            return Err(Error::Invalid(format!("node id {:?}: use 1-96 characters from A-Z a-z 0-9 . _ -", node.id)));
        }
        if node.id.starts_with("g.") || node.is_genesis() {
            return Err(Error::Invalid("genesis nodes come from the catalog and cannot be added".into()));
        }
        if self.nodes.contains_key(&node.id) {
            return Err(Error::Exists(node.id.clone()));
        }
        validate_macros(&node)?;
        let id = node.id.clone();
        let inputs = node.inputs_mut().map(std::mem::take).unwrap_or_default();
        self.nodes.insert(id.clone(), node);
        for e in inputs {
            if let Err(err) = self.connect(&id, e, None) {
                self.nodes.remove(&id);
                return Err(err);
            }
        }
        Ok(id)
    }

    /// Replaces a node wholesale (same id), re-checking its paths. Genesis nodes cannot change.
    pub fn replace(&mut self, node: Node) -> Result<()> {
        let old = self.need(&node.id)?.clone();
        if old.is_genesis() {
            return Err(Error::Invalid("genesis nodes are fixed".into()));
        }
        self.nodes.remove(&node.id);
        match self.insert(node) {
            Ok(id) => {
                self.prune_values(&id);
                Ok(())
            }
            Err(e) => {
                self.nodes.insert(old.id.clone(), old);
                Err(e)
            }
        }
    }

    /// Drops values that paths into `id` carry for settings it does not have (any more).
    pub(crate) fn prune_values(&mut self, id: &str) {
        let Some(settings) = self.nodes.get(id).map(|n| n.settings().to_vec()) else { return };
        for n in self.nodes.values_mut() {
            let macros = n.settings().to_vec();
            for e in n.inputs_mut().into_iter().flatten().filter(|e| e.source == id) {
                e.values.retain(|k, b| {
                    settings.iter().any(|s| {
                        &s.key == k
                            && match b {
                                Binding::Const(v) => s.coerce(v).is_ok(),
                                Binding::Link(l) => macros.iter().any(|m| m.key == l.macro_key && s.can_follow(m)),
                            }
                    })
                });
                coerce_values(e, &settings);
            }
        }
    }

    /// Removes a composite node and every path that uses it. Returns the parents that lost a path.
    pub fn remove(&mut self, id: &str) -> Result<Vec<NodeId>> {
        if self.need(id)?.is_genesis() {
            return Err(Error::Invalid("genesis nodes are the foundation and cannot be removed".into()));
        }
        self.nodes.remove(id);
        let mut touched = Vec::new();
        for n in self.nodes.values_mut() {
            if let Some(inputs) = n.inputs_mut() {
                let before = inputs.len();
                inputs.retain(|e| e.source != id);
                if inputs.len() != before {
                    touched.push(n.id.clone());
                }
            }
        }
        Ok(touched)
    }

    /// Whether `ancestor` is reachable downwards from `node` (i.e. `node` depends on it).
    pub fn depends_on(&self, node: &str, ancestor: &str) -> bool {
        let mut stack = vec![node.to_owned()];
        let mut seen = BTreeSet::new();
        while let Some(n) = stack.pop() {
            if n == ancestor {
                return true;
            }
            if !seen.insert(n.clone()) {
                continue;
            }
            if let Some(node) = self.nodes.get(&n) {
                stack.extend(node.inputs().iter().map(|e| e.source.clone()));
            }
        }
        false
    }

    /// Adds a path into `parent` (at `index`, or last). Refuses a path that would close a cycle,
    /// a missing node, a genesis parent, unknown setting keys and macro links to missing macros.
    /// Values are brought into their domains. Returns the edge id.
    pub fn connect(&mut self, parent: &str, mut edge: Edge, index: Option<usize>) -> Result<EdgeId> {
        let p = self.need(parent)?;
        if p.is_genesis() {
            return Err(Error::Invalid(format!("{parent} is a genesis node: it has no inputs")));
        }
        let src = self.need(&edge.source)?;
        if edge.source == parent || self.depends_on(&edge.source, parent) {
            return Err(Error::Cycle { parent: parent.to_owned(), child: edge.source.clone() });
        }
        let settings = src.settings().to_vec();
        let macros = match &p.kind {
            NodeKind::Composite { macros, .. } => macros.clone(),
            NodeKind::Genesis { .. } => Vec::new(),
        };
        check_values(&edge, &settings, &macros)?;
        coerce_values(&mut edge, &settings);
        if edge.id == 0 || self.edge_exists(edge.id) {
            edge.id = self.fresh_edge_id();
        } else {
            self.next_edge = self.next_edge.max(edge.id + 1);
        }
        let id = edge.id;
        let inputs = self.need_mut(parent)?.inputs_mut().ok_or_else(|| Error::Invalid("no inputs".into()))?;
        let at = index.unwrap_or(inputs.len()).min(inputs.len());
        inputs.insert(at, edge);
        Ok(id)
    }

    fn edge_exists(&self, id: EdgeId) -> bool {
        self.nodes.values().any(|n| n.inputs().iter().any(|e| e.id == id))
    }

    /// Removes a path.
    pub fn disconnect(&mut self, parent: &str, edge: EdgeId) -> Result<Edge> {
        let inputs = self.need_mut(parent)?.inputs_mut().ok_or_else(|| Error::Invalid("no inputs".into()))?;
        let i = inputs.iter().position(|e| e.id == edge).ok_or(Error::NoEdge(edge))?;
        Ok(inputs.remove(i))
    }

    /// A path by id.
    pub fn edge(&self, parent: &str, edge: EdgeId) -> Option<&Edge> {
        self.nodes.get(parent)?.inputs().iter().find(|e| e.id == edge)
    }

    /// Changes a path in place with `f`, then re-checks it. On error nothing changes.
    pub fn update_edge(&mut self, parent: &str, edge: EdgeId, f: impl FnOnce(&mut Edge)) -> Result<()> {
        let p = self.need(parent)?;
        let mut e = p.inputs().iter().find(|e| e.id == edge).cloned().ok_or(Error::NoEdge(edge))?;
        let macros = match &p.kind {
            NodeKind::Composite { macros, .. } => macros.clone(),
            NodeKind::Genesis { .. } => Vec::new(),
        };
        f(&mut e);
        e.id = edge;
        let settings = self.need(&e.source)?.settings().to_vec();
        check_values(&e, &settings, &macros)?;
        coerce_values(&mut e, &settings);
        let inputs = self.need_mut(parent)?.inputs_mut().ok_or_else(|| Error::Invalid("no inputs".into()))?;
        if let Some(slot) = inputs.iter_mut().find(|x| x.id == edge) {
            *slot = e;
        }
        Ok(())
    }

    /// Moves a path to another position in its parent's order.
    pub fn move_edge(&mut self, parent: &str, edge: EdgeId, to: usize) -> Result<()> {
        let inputs = self.need_mut(parent)?.inputs_mut().ok_or_else(|| Error::Invalid("no inputs".into()))?;
        let i = inputs.iter().position(|e| e.id == edge).ok_or(Error::NoEdge(edge))?;
        let e = inputs.remove(i);
        let to = to.min(inputs.len());
        inputs.insert(to, e);
        Ok(())
    }

    /// Replaces a composite node's macros. Paths into this node that set a macro that no longer
    /// exists lose that value; links in this node's own paths to a removed macro become their
    /// value at the old default, so the look does not jump.
    pub fn set_macros(&mut self, id: &str, macros: Vec<ParamSpec>) -> Result<()> {
        let node = self.need(id)?;
        if node.is_genesis() {
            return Err(Error::Invalid("genesis nodes have no macros".into()));
        }
        let mut probe = node.clone();
        if let Some(m) = probe.macros_mut() {
            m.clone_from(&macros);
        }
        validate_macros(&probe)?;
        let old_macros = node.settings().to_vec();
        let old_values = Params::defaults(&old_macros);
        let keys: BTreeSet<&str> = macros.iter().map(|m| m.key.as_str()).collect();
        let node = self.need_mut(id)?;
        if let Some(inputs) = node.inputs_mut() {
            for e in inputs.iter_mut() {
                for b in e.values.values_mut().chain(std::iter::once(&mut e.opacity)) {
                    if let Binding::Link(l) = b
                        && !keys.contains(l.macro_key.as_str())
                    {
                        let v = b.eval(&old_macros, &old_values).unwrap_or(Value::Num(0.0));
                        *b = Binding::Const(v);
                    }
                }
            }
        }
        if let Some(m) = node.macros_mut() {
            *m = macros.clone();
        }
        for n in self.nodes.values_mut() {
            if let Some(inputs) = n.inputs_mut() {
                for e in inputs.iter_mut().filter(|e| e.source == id) {
                    e.values.retain(|k, _| keys.contains(k.as_str()));
                    for (k, b) in &mut e.values {
                        if let (Binding::Const(v), Some(spec)) = (&*b, macros.iter().find(|m| &m.key == k))
                            && let Ok(c) = spec.coerce(v)
                        {
                            *b = Binding::Const(c);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Paths that use `id`, as `(parent, edge)`.
    pub fn parents(&self, id: &str) -> Vec<(NodeId, EdgeId)> {
        self.nodes.values().flat_map(|n| n.inputs().iter().filter(|e| e.source == id).map(|e| (n.id.clone(), e.id))).collect()
    }

    /// Levels of every node: genesis 0, composite `1 + max(inputs)` (an empty composite is 1).
    pub fn levels(&self) -> BTreeMap<NodeId, u32> {
        let mut memo: BTreeMap<NodeId, u32> = BTreeMap::new();
        for id in self.nodes.keys() {
            self.level_into(id, &mut memo, 0);
        }
        memo
    }

    /// The level of one node.
    pub fn level(&self, id: &str) -> u32 {
        let mut memo = BTreeMap::new();
        self.level_into(id, &mut memo, 0)
    }

    fn level_into(&self, id: &str, memo: &mut BTreeMap<NodeId, u32>, depth: u32) -> u32 {
        if let Some(l) = memo.get(id) {
            return *l;
        }
        // The graph is acyclic by construction; the depth guard only keeps a corrupt one finite.
        let l = match self.nodes.get(id) {
            Some(n) if !n.is_genesis() && depth < 4096 => {
                1 + n.inputs().iter().map(|e| self.level_into(&e.source, memo, depth + 1)).max().unwrap_or(0)
            }
            _ => 0,
        };
        memo.insert(id.to_owned(), l);
        l
    }

    /// Node ids with every input before its users.
    pub fn topo_order(&self) -> Vec<NodeId> {
        let levels = self.levels();
        let mut ids: Vec<NodeId> = self.nodes.keys().cloned().collect();
        ids.sort_by(|a, b| levels.get(a).cmp(&levels.get(b)).then_with(|| a.cmp(b)));
        ids
    }

    /// Every node `id` is built from, directly or not (not including itself).
    pub fn descendants(&self, id: &str) -> BTreeSet<NodeId> {
        let mut out = BTreeSet::new();
        let mut stack: Vec<NodeId> = self.nodes.get(id).map(|n| n.inputs().iter().map(|e| e.source.clone()).collect()).unwrap_or_default();
        while let Some(n) = stack.pop() {
            if out.insert(n.clone())
                && let Some(node) = self.nodes.get(&n)
            {
                stack.extend(node.inputs().iter().map(|e| e.source.clone()));
            }
        }
        out
    }

    /// Every node that uses `id`, directly or not.
    pub fn ancestors(&self, id: &str) -> BTreeSet<NodeId> {
        let mut out = BTreeSet::new();
        let mut stack = vec![id.to_owned()];
        while let Some(n) = stack.pop() {
            for (p, _) in self.parents(&n) {
                if out.insert(p.clone()) {
                    stack.push(p);
                }
            }
        }
        out
    }

    /// The genesis operations a node is built from.
    pub fn genesis_ops(&self, id: &str) -> BTreeSet<String> {
        let mut all = self.descendants(id);
        all.insert(id.to_owned());
        all.iter().filter_map(|n| self.nodes.get(n)).filter_map(|n| n.spec().map(|s| s.op.clone())).collect()
    }

    /// The earliest pipeline stage among a node's genesis operations (for ordering stacks).
    pub fn stage_of(&self, id: &str) -> u8 {
        self.genesis_ops(id).iter().filter_map(|op| catalog().get(op)).map(|s| s.category.stage()).min().unwrap_or(9)
    }

    /// The most common genesis category in a node (its "colour" in the editor).
    pub fn category_of(&self, id: &str) -> Option<Category> {
        if let Some(c) = self.nodes.get(id).and_then(Node::genesis_category) {
            return Some(c);
        }
        let mut count: BTreeMap<Category, usize> = BTreeMap::new();
        for op in self.genesis_ops(id) {
            if let Some(s) = catalog().get(&op) {
                *count.entry(s.category).or_default() += 1;
            }
        }
        count.into_iter().max_by_key(|(c, n)| (*n, std::cmp::Reverse(*c))).map(|(c, _)| c)
    }

    /// `root` for a host that only hands over bands of the picture: each *Auto Balance* in it, which
    /// measures the whole picture first, becomes a *Middle Tone*, which aims for the same middle tone
    /// and takes the picture as evenly lit already. `None` when nothing in `root` measures.
    pub fn unmeasured(&self, root: &str) -> Option<Graph> {
        const MEASURES: &str = "g.auto_tone";
        const TAKES_AS_IS: &str = "g.middle_tone";
        let kept: BTreeSet<&str> = self.nodes.get(TAKES_AS_IS)?.settings().iter().map(|s| s.key.as_str()).collect();
        let mut inside = self.descendants(root);
        if !inside.contains(MEASURES) {
            return None;
        }
        inside.insert(root.to_owned());
        // The two start from different middle tones, so one left at its default is written down.
        let middle = self.nodes.get(MEASURES)?.settings().iter().find(|s| s.key == "middle")?.default_value();
        let mut g = self.clone();
        for id in &inside {
            for e in g.node_mut(id).and_then(Node::inputs_mut).into_iter().flatten().filter(|e| e.source == MEASURES) {
                TAKES_AS_IS.clone_into(&mut e.source);
                e.values.retain(|k, _| kept.contains(k.as_str()));
                e.values.entry("middle".to_owned()).or_insert_with(|| Binding::Const(middle.clone()));
            }
        }
        Some(g)
    }

    /// Whether any operation inside needs the whole frame.
    pub fn needs_full_frame(&self, id: &str) -> bool {
        self.genesis_ops(id).iter().filter_map(|op| catalog().get(op)).any(|s| s.full_frame) || self.needs_subject(id)
    }

    /// Whether `id` works on the picture's subject: a cut-out effect is part of it, or a path that
    /// applies to the subject or the background only. Whoever renders it finds the subject first.
    pub fn needs_subject(&self, id: &str) -> bool {
        // Only what is switched on counts: a muted block must not start a search.
        let mut seen = BTreeSet::new();
        let mut todo = vec![id];
        while let Some(id) = todo.pop() {
            let Some(node) = self.nodes.get(id) else { continue };
            if !seen.insert(id) {
                continue;
            }
            if node.spec().is_some_and(|s| s.category == Category::Cutout) {
                return true;
            }
            for e in node.inputs().iter().filter(|e| e.enabled) {
                if e.mask.is_some_and(|m| m.source == MaskSource::Subject) {
                    return true;
                }
                todo.push(&e.source);
            }
        }
        false
    }

    /// Checks every invariant: ids, existing sources, no cycles, known keys, valid macro links.
    pub fn validate(&self) -> Result<()> {
        for n in self.nodes.values() {
            if !valid_node_id(&n.id) {
                return Err(Error::Invalid(format!("bad node id {:?}", n.id)));
            }
            if let NodeKind::Genesis { op } = &n.kind
                && catalog().get(op).is_none()
            {
                return Err(Error::Invalid(format!("{}: unknown operation {op}", n.id)));
            }
            validate_macros(n)?;
            let macros = n.settings();
            let mut ids = BTreeSet::new();
            for e in n.inputs() {
                if !ids.insert(e.id) {
                    return Err(Error::Invalid(format!("{}: duplicate path id {}", n.id, e.id)));
                }
                let src = self.need(&e.source)?;
                check_values(e, src.settings(), if n.is_genesis() { &[] } else { macros })?;
            }
        }
        match self.find_cycle() {
            Some((parent, child)) => Err(Error::Cycle { parent, child }),
            None => Ok(()),
        }
    }

    /// A path that closes a cycle, as `(parent, child)`: one depth-first walk over the whole graph
    /// (linear in nodes and paths, so loading a large file stays fast).
    fn find_cycle(&self) -> Option<(NodeId, NodeId)> {
        // 1 = on the current walk, 2 = finished.
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        for start in self.nodes.keys() {
            if state.contains_key(start.as_str()) {
                continue;
            }
            state.insert(start, 1);
            let mut stack: Vec<(&str, usize)> = vec![(start, 0)];
            while let Some((id, next)) = stack.last().copied() {
                let inputs = self.nodes.get(id).map(|n| n.inputs()).unwrap_or(&[]);
                let Some(e) = inputs.get(next) else {
                    state.insert(id, 2);
                    stack.pop();
                    continue;
                };
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
                match state.get(e.source.as_str()) {
                    Some(1) => return Some((id.to_owned(), e.source.clone())),
                    Some(_) => {}
                    None => {
                        if let Some((key, _)) = self.nodes.get_key_value(&e.source) {
                            state.insert(key, 1);
                            stack.push((key, 0));
                        }
                    }
                }
            }
        }
        None
    }

    /// Composite nodes, sorted by level then name.
    pub fn composites(&self) -> Vec<&Node> {
        let levels = self.levels();
        let mut v: Vec<&Node> = self.nodes.values().filter(|n| !n.is_genesis()).collect();
        v.sort_by(|a, b| levels.get(&a.id).cmp(&levels.get(&b.id)).then_with(|| a.name.cmp(&b.name)));
        v
    }

    /// Restores the edge counter after loading.
    pub(crate) fn reseat_edge_counter(&mut self) {
        let max = self.nodes.values().flat_map(|n| n.inputs().iter().map(|e| e.id)).max().unwrap_or(0);
        self.next_edge = self.next_edge.max(max + 1);
    }

    pub(crate) fn raw_insert(&mut self, node: Node) {
        self.nodes.insert(node.id.clone(), node);
    }

    pub(crate) fn raw_remove(&mut self, id: &str) -> Option<Node> {
        self.nodes.remove(id)
    }

    pub(crate) fn raw_retain(&mut self, keep: impl Fn(&Node) -> bool) {
        self.nodes.retain(|_, n| keep(n));
    }
}

fn validate_macros(n: &Node) -> Result<()> {
    if let NodeKind::Composite { macros, .. } = &n.kind {
        let mut keys = BTreeSet::new();
        for m in macros {
            if !valid_key(&m.key) {
                return Err(Error::Invalid(format!("{}: bad macro key {:?}", n.id, m.key)));
            }
            if !keys.insert(m.key.as_str()) {
                return Err(Error::Invalid(format!("{}: duplicate macro {:?}", n.id, m.key)));
            }
            if let Some((lo, hi)) = m.range()
                && !(lo.is_finite() && hi.is_finite() && lo <= hi)
            {
                return Err(Error::Invalid(format!("{}: macro {:?} has a bad range", n.id, m.key)));
            }
        }
    }
    Ok(())
}

fn check_values(e: &Edge, settings: &[ParamSpec], parent_macros: &[ParamSpec]) -> Result<()> {
    for (k, b) in &e.values {
        let spec = settings.iter().find(|s| &s.key == k).ok_or_else(|| Error::NoSetting { node: e.source.clone(), key: k.clone() })?;
        match b {
            Binding::Const(v) => {
                spec.coerce(v).map_err(Error::Invalid)?;
            }
            Binding::Link(l) => {
                check_link(l, parent_macros)?;
                if !parent_macros.iter().any(|m| m.key == l.macro_key && spec.can_follow(m)) {
                    return Err(Error::Invalid(format!("`{k}` cannot follow `{}`: they are different kinds of setting", l.macro_key)));
                }
            }
        }
    }
    match &e.opacity {
        Binding::Link(l) => {
            check_link(l, parent_macros)?;
            if parent_macros.iter().any(|m| m.key == l.macro_key && !m.is_linkable()) {
                return Err(Error::Invalid(format!("the strength cannot follow `{}`: it is not a number", l.macro_key)));
            }
        }
        Binding::Const(v) => {
            if v.as_f64().is_none_or(|x| !x.is_finite()) {
                return Err(Error::Invalid("opacity must be a number".into()));
            }
        }
    }
    if let Some(m) = &e.mask
        && ![m.lo, m.hi, m.soft, m.grow, m.feather].iter().all(|v| v.is_finite())
    {
        return Err(Error::Invalid("mask bounds must be numbers".into()));
    }
    Ok(())
}

fn check_link(l: &Link, macros: &[ParamSpec]) -> Result<()> {
    if !macros.iter().any(|m| m.key == l.macro_key) {
        return Err(Error::NoMacro(l.macro_key.clone()));
    }
    if !(l.from.is_finite() && l.to.is_finite()) {
        return Err(Error::Invalid("a macro link's range must be finite".into()));
    }
    Ok(())
}

fn coerce_values(e: &mut Edge, settings: &[ParamSpec]) {
    for (k, b) in &mut e.values {
        if let (Binding::Const(v), Some(spec)) = (&*b, settings.iter().find(|s| &s.key == k))
            && let Ok(c) = spec.coerce(v)
        {
            *b = Binding::Const(c);
        }
    }
    if let Binding::Const(v) = &e.opacity {
        e.opacity = Binding::num(v.as_f64().unwrap_or(1.0).clamp(0.0, 1.0));
    }
}

/// The values a path hands its source, under the parent's macro values: every setting of the
/// source is present (defaults fill what the path leaves out) and inside its domain.
pub fn resolve(source: &Node, edge: &Edge, parent_macros: &[ParamSpec], parent_values: &Params) -> Params {
    let settings = source.settings();
    let mut out = Params::defaults(settings);
    for (k, b) in &edge.values {
        if let (Some(v), Some(spec)) = (b.eval(parent_macros, parent_values), settings.iter().find(|s| &s.key == k))
            && let Ok(c) = spec.coerce(&v)
        {
            out.set(k, c);
        }
    }
    out
}

/// A path's opacity under the parent's macro values, in `0..=1`.
pub fn resolve_opacity(edge: &Edge, parent_macros: &[ParamSpec], parent_values: &Params) -> f32 {
    edge.opacity.eval(parent_macros, parent_values).and_then(|v| v.as_f64()).unwrap_or(1.0).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warm() -> Node {
        let mut n = Node::composite("t.warm", "Warm", Mode::Chain);
        if let Some(m) = n.macros_mut() {
            m.push(ParamSpec::number("strength", "Strength", 0.0, 1.0, 0.5));
        }
        if let Some(i) = n.inputs_mut() {
            i.push(Edge::to("g.white_balance").link("temperature", "strength", 0.0, 0.8));
        }
        n
    }

    #[test]
    fn a_graph_for_bands_measures_nothing_and_keeps_every_control() {
        let g = crate::stock::graph().expect("stock");
        let root = "l.cyber_neon";
        assert!(g.genesis_ops(root).contains("auto_tone"));
        let b = g.unmeasured(root).expect("a graph without measuring");
        b.validate().expect("valid");
        assert!(!b.genesis_ops(root).contains("auto_tone") && b.genesis_ops(root).contains("middle_tone"));
        assert_eq!(b.node(root), g.node(root), "only the measuring step changes");
        assert!(b.unmeasured(root).is_none() && g.unmeasured("g.blur").is_none());
    }

    #[test]
    fn levels_follow_the_highest_input_and_paths_can_skip_levels() {
        let mut g = Graph::new();
        g.insert(warm()).unwrap_or_default();
        let mut top = Node::composite("t.top", "Top", Mode::Mix);
        if let Some(i) = top.inputs_mut() {
            i.push(Edge::to("t.warm"));
            i.push(Edge::to("g.grain"));
        }
        g.insert(top).unwrap_or_default();
        assert_eq!(g.level("g.grain"), 0);
        assert_eq!(g.level("t.warm"), 1);
        assert_eq!(g.level("t.top"), 2, "one above its highest input, even with a genesis input");
    }

    #[test]
    fn a_path_that_would_close_a_cycle_is_refused() {
        let mut g = Graph::new();
        g.insert(warm()).unwrap_or_default();
        g.insert(Node::composite("t.b", "B", Mode::Chain)).unwrap_or_default();
        assert!(g.connect("t.b", Edge::to("t.warm"), None).is_ok());
        let err = g.connect("t.warm", Edge::to("t.b"), None);
        assert!(matches!(err, Err(Error::Cycle { .. })));
        assert!(matches!(g.connect("t.b", Edge::to("t.b"), None), Err(Error::Cycle { .. })));
        assert!(g.validate().is_ok());
    }

    #[test]
    fn macro_links_resolve_through_the_curve() {
        let g = {
            let mut g = Graph::new();
            g.insert(warm()).unwrap_or_default();
            g
        };
        let n = g.node("t.warm").cloned().unwrap_or_else(|| Node::composite("x", "x", Mode::Chain));
        let e = &n.inputs()[0];
        let src = g.node("g.white_balance").cloned().unwrap_or_else(|| Node::composite("x", "x", Mode::Chain));
        let mut values = Params::defaults(n.settings());
        let mid = resolve(&src, e, n.settings(), &values).num("temperature");
        values.set("strength", Value::Num(1.0));
        let full = resolve(&src, e, n.settings(), &values).num("temperature");
        assert!(full > mid && mid > 0.0, "turning the macro up moves the linked setting up");
        assert!((full - 0.8).abs() < 1e-9);
    }

    #[test]
    fn removing_a_macro_freezes_links_at_their_current_value() {
        let mut g = Graph::new();
        g.insert(warm()).unwrap_or_default();
        g.set_macros("t.warm", Vec::new()).unwrap_or_default();
        let n = g.node("t.warm").cloned().unwrap_or_else(|| Node::composite("x", "x", Mode::Chain));
        assert_eq!(n.inputs()[0].values.get("temperature"), Some(&Binding::num(0.4)));
    }

    #[test]
    fn unknown_settings_and_macros_are_refused() {
        let mut g = Graph::new();
        g.insert(Node::composite("t.a", "A", Mode::Chain)).unwrap_or_default();
        assert!(matches!(g.connect("t.a", Edge::to("g.blur").set("nope", 1.0), None), Err(Error::NoSetting { .. })));
        assert!(matches!(g.connect("t.a", Edge::to("g.blur").link("radius", "missing", 0.0, 1.0), None), Err(Error::NoMacro(_))));
        assert!(matches!(g.connect("g.blur", Edge::to("g.grain"), None), Err(Error::Invalid(_))));
    }
}
