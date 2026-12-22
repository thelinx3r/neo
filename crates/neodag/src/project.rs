//! The look being worked on: a private, freely editable copy inside the graph.
//!
//! Library nodes are shared: one *Fine Grain* serves dozens of looks, so changing it changes them
//! all. That is right for a library and wrong for a person editing one picture. So a look is
//! opened as a **private copy**: every block in it, and every block inside those, becomes a node
//! of its own (`project.*`). Changing one touches nothing else, and saving folds the copy back
//! into the library, sharing again every part that was left as it was.
//!
//! The project lives in the same [`Graph`] as the library, under four fixed names:
//!
//! - [`OUT`]: what is rendered: one path from the look, carrying its overall strength;
//! - [`LOOK`]: the look itself, whose macros are the project's controls;
//! - [`LOOSE`]: blocks put aside or not connected yet (they never affect the picture);
//! - `project.b.*`: the private copies.
//!
//! A block is addressed by its **place**: the edge ids from the look (or from the loose blocks)
//! down to it. The same node used twice has two places, so choosing one never chooses the other.

use std::collections::{BTreeMap, BTreeSet};

use crate::controls;
use crate::error::{Error, Result};
use crate::graph::{Binding, BlendMode, Curve, Edge, EdgeId, Graph, Link, Mode, Node, NodeId, NodeKind, Origin, resolve, resolve_opacity};
use crate::param::{ParamSpec, Params, Value};

/// Every project node's id starts with this.
pub const PREFIX: &str = "project.";
/// The look being worked on.
pub const LOOK: &str = "project.look";
/// The rendered result: the look at its overall strength.
pub const OUT: &str = "project.out";
/// Blocks that are not connected.
pub const LOOSE: &str = "project.loose";
/// The label of the one path of a preset saved with an overall strength.
const OVERALL: &str = "overall";
/// Most blocks a look may unfold into.
const MAX_BLOCKS: usize = 4000;
/// Key prefix of the macros that only hand a control on to a block further inside.
pub const VIA: &str = "via_";

/// Whether `id` belongs to the project rather than the library.
pub fn is_project(id: &str) -> bool {
    id.starts_with(PREFIX)
}

/// The graph without the project.
pub fn library(g: &Graph) -> Graph {
    let mut out = g.clone();
    out.raw_retain(|n| !is_project(&n.id));
    out
}

/// The project alone (with the genesis nodes), small enough to copy freely. It renders the same
/// pictures as the whole graph, because a look shares nothing with the library.
pub fn extract(g: &Graph) -> Graph {
    let mut out = Graph::new();
    for n in g.nodes().filter(|n| is_project(&n.id)) {
        out.raw_insert(n.clone());
    }
    out.reseat_edge_counter();
    out
}

/// `library` with the project of `project` in it.
pub fn combine(library: &Graph, project: &Graph) -> Graph {
    let mut out = library.clone();
    out.raw_retain(|n| !is_project(&n.id));
    for n in project.nodes().filter(|n| is_project(&n.id)) {
        out.raw_insert(n.clone());
    }
    out.reseat_edge_counter();
    out
}

/// The project's own nodes, in id order: what a version of it is made of.
pub fn nodes(g: &Graph) -> impl Iterator<Item = &Node> {
    g.nodes().filter(|n| is_project(&n.id))
}

/// Puts the project back as `nodes` (a version of it, or one read from a file).
pub fn restore(g: &mut Graph, nodes: impl IntoIterator<Item = Node>) -> Result<()> {
    let mut next = library(g);
    for n in nodes {
        if !is_project(&n.id) {
            return Err(Error::Invalid(format!("{} is not part of a project", n.id)));
        }
        next.raw_insert(n);
    }
    next.reseat_edge_counter();
    next.validate()?;
    if !exists(&next) {
        return Err(Error::Invalid("the project has no look".into()));
    }
    *g = next;
    Ok(())
}

/// Whether the graph holds a project.
pub fn exists(g: &Graph) -> bool {
    g.node(LOOK).is_some() && g.node(OUT).is_some()
}

// ------------------------------------------------------------------------------------------------
// Places

/// A block at its place: the path to it, the node that holds it, and the values it gets there.
#[derive(Clone, Debug)]
pub struct Place<'a> {
    pub parent: &'a Node,
    /// The parent's macro values at this place.
    pub parent_values: Params,
    pub edge: &'a Edge,
    pub node: &'a Node,
    /// The block's own settings at this place, every link followed.
    pub values: Params,
    /// How strongly it applies, links followed.
    pub strength: f32,
}

impl Place<'_> {
    /// The name shown for the block: the name given to this use, else its node's.
    pub fn name(&self) -> &str {
        block_name(self.edge, self.node)
    }
}

/// The name of a use of `node` through `edge`: an effect used directly can be named on its path;
/// a private copy carries its own name.
pub fn block_name<'a>(edge: &'a Edge, node: &'a Node) -> &'a str {
    match &edge.label {
        Some(l) if node.is_genesis() && !l.trim().is_empty() => l,
        _ => &node.name,
    }
}

/// Which root a place starts from: the loose blocks when its first path is one of theirs.
pub fn root_of(g: &Graph, path: &[EdgeId]) -> &'static str {
    match path.first() {
        Some(e) if g.edge(LOOSE, *e).is_some() && g.edge(LOOK, *e).is_none() => LOOSE,
        _ => LOOK,
    }
}

/// The block at `path` below `root`, with the values it gets there.
pub fn locate_in<'a>(g: &'a Graph, root: &str, path: &[EdgeId]) -> Option<Place<'a>> {
    let mut node = g.node(root)?;
    let mut values = Params::defaults(node.settings());
    let mut found = None;
    for id in path {
        let edge = node.inputs().iter().find(|e| e.id == *id)?;
        let child = g.node(&edge.source)?;
        let inner = resolve(child, edge, node.settings(), &values);
        let strength = resolve_opacity(edge, node.settings(), &values);
        found = Some(Place { parent: node, parent_values: values, edge, node: child, values: inner.clone(), strength });
        node = child;
        values = inner;
    }
    found
}

/// The project's block at `path`.
pub fn locate<'a>(g: &'a Graph, path: &[EdgeId]) -> Option<Place<'a>> {
    locate_in(g, root_of(g, path), path)
}

/// The path of the project that holds the block at `path`, as `(parent, edge)`. An empty path is
/// the look itself, held by the result.
pub fn edge_at(g: &Graph, path: &[EdgeId]) -> Option<(NodeId, EdgeId)> {
    match path {
        [] => g.node(OUT).and_then(|n| n.inputs().first()).map(|e| (OUT.to_owned(), e.id)),
        _ => locate(g, path).map(|p| (p.parent.id.clone(), p.edge.id)),
    }
}

/// The node at `path`: the look itself for an empty one.
pub fn node_at<'a>(g: &'a Graph, path: &[EdgeId]) -> Option<&'a Node> {
    if path.is_empty() { g.node(LOOK) } else { locate(g, path).map(|p| p.node) }
}

/// The first place of the node `id` in the project (empty for the look itself).
pub fn place_of(g: &Graph, id: &str) -> Option<Vec<EdgeId>> {
    if id == LOOK || id == LOOSE {
        return Some(Vec::new());
    }
    find(g, |e| e.source == id)
}

/// The first place of the path `edge` of `parent`.
pub fn place_of_edge(g: &Graph, parent: &str, edge: EdgeId) -> Option<Vec<EdgeId>> {
    let mut p = place_of(g, parent)?;
    g.edge(parent, edge)?;
    p.push(edge);
    Some(p)
}

fn find(g: &Graph, wanted: impl Fn(&Edge) -> bool) -> Option<Vec<EdgeId>> {
    // Breadth first, so the outermost use wins.
    let mut queue: std::collections::VecDeque<(NodeId, Vec<EdgeId>)> =
        [LOOK, LOOSE].into_iter().map(|r| (r.to_owned(), Vec::new())).collect();
    let mut seen = 0usize;
    while let Some((id, path)) = queue.pop_front() {
        seen += 1;
        if seen > MAX_BLOCKS {
            break;
        }
        for e in g.node(&id).map(|n| n.inputs()).unwrap_or(&[]) {
            let mut p = path.clone();
            p.push(e.id);
            if wanted(e) {
                return Some(p);
            }
            queue.push_back((e.source.clone(), p));
        }
    }
    None
}

/// Every place below `root`, parents before their blocks, in order.
pub fn places(g: &Graph, root: &str) -> Vec<Vec<EdgeId>> {
    fn walk(g: &Graph, id: &str, path: &mut Vec<EdgeId>, out: &mut Vec<Vec<EdgeId>>) {
        for e in g.node(id).map(|n| n.inputs()).unwrap_or(&[]) {
            if out.len() >= MAX_BLOCKS {
                return;
            }
            path.push(e.id);
            out.push(path.clone());
            walk(g, &e.source, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(g, root, &mut Vec::new(), &mut out);
    out
}

/// A composite that only wraps one effect (a *Fine Grain* around *Film Grain*): people see and
/// edit it as one block. Returns the path to the effect.
pub fn wrapped_effect<'a>(g: &'a Graph, node: &'a Node) -> Option<(&'a Edge, &'a Node)> {
    let [e] = node.inputs() else { return None };
    let inner = g.node(&e.source).filter(|n| n.is_genesis())?;
    let plain = e.enabled && e.mask.is_none() && e.blend == BlendMode::Normal && e.opacity == Binding::num(1.0);
    plain.then_some((e, inner))
}

/// Whether people see `node` as one block with nothing inside to open.
pub fn is_single(g: &Graph, node: &Node) -> bool {
    node.is_genesis() || wrapped_effect(g, node).is_some()
}

// ------------------------------------------------------------------------------------------------
// Opening and saving

fn clear(g: &mut Graph) {
    g.raw_retain(|n| !is_project(&n.id));
}

/// Copies `source` and everything it is built from into the project; an effect of the catalog
/// needs no copy. Returns the id to connect to.
pub fn copy_in(g: &mut Graph, source: &str) -> Result<NodeId> {
    copy_tree(g, source, &mut 0)
}

fn copy_tree(g: &mut Graph, source: &str, count: &mut usize) -> Result<NodeId> {
    let src = g.node(source).cloned().ok_or_else(|| Error::NoNode(source.to_owned()))?;
    if src.is_genesis() {
        return Ok(src.id);
    }
    *count += 1;
    if *count > MAX_BLOCKS {
        return Err(Error::Invalid(format!("{} unfolds into more than {MAX_BLOCKS} blocks", src.name)));
    }
    let inputs = copy_inputs(g, &src, count)?;
    let mut n = src.clone();
    n.id = g.fresh_node_id("project.b", &src.name);
    n.based_on = if is_project(&src.id) { src.based_on.clone() } else { Some(src.id.clone()) };
    n.part_of = None;
    n.ui = Default::default();
    if let Some(slot) = n.inputs_mut() {
        *slot = inputs;
    }
    g.insert(n)
}

fn copy_inputs(g: &mut Graph, src: &Node, count: &mut usize) -> Result<Vec<Edge>> {
    let own = is_project(&src.id);
    let mut out = Vec::with_capacity(src.inputs().len());
    for (i, e) in src.inputs().iter().enumerate() {
        let mut copy = e.clone();
        copy.id = 0;
        copy.pos = None;
        copy.source = copy_tree(g, &e.source, count)?;
        if !own {
            copy.home = u32::try_from(i).ok();
        }
        out.push(copy);
    }
    Ok(out)
}

fn root_nodes(g: &mut Graph, look: Node, overall: Edge) -> Result<()> {
    g.insert(look)?;
    let mut out = Node::composite(OUT, "Result", Mode::Chain);
    out.inputs_mut().into_iter().for_each(|v| v.push(Edge { id: 0, source: LOOK.to_owned(), home: None, pos: None, ..overall.clone() }));
    g.insert(out)?;
    let loose = Node::composite(LOOSE, "Loose blocks", Mode::Chain);
    g.insert(loose)?;
    Ok(())
}

/// Starts an empty look.
pub fn start(g: &mut Graph, name: &str) -> Result<()> {
    clear(g);
    root_nodes(g, Node::composite(LOOK, name, Mode::Chain), Edge::to(LOOK))
}

/// Opens a library node as the project's look: a private copy with ready-made controls. The
/// picture is exactly the node's own.
pub fn open(g: &mut Graph, id: &str) -> Result<()> {
    let src = g.node(id).cloned().ok_or_else(|| Error::NoNode(id.to_owned()))?;
    if is_project(id) {
        return Err(Error::Invalid("the project is already open".into()));
    }
    let before = g.clone();
    clear(g);
    let done = open_inner(g, &src);
    if done.is_err() {
        *g = before;
    }
    done
}

fn open_inner(g: &mut Graph, src: &Node) -> Result<()> {
    let mut look = Node::composite(LOOK, &src.name, Mode::Chain);
    let mut overall = Edge::to(LOOK);
    if src.is_genesis() {
        look.inputs_mut().into_iter().for_each(|v| v.push(Edge::to(&src.id)));
    } else {
        // A preset saved with an overall strength is one path to the look proper.
        let inner = match src.inputs() {
            [e] if e.label.as_deref() == Some(OVERALL) => g.node(&e.source).filter(|n| n.part_of.as_deref() == Some(&src.id)).cloned(),
            _ => None,
        };
        let body = inner.as_ref().unwrap_or(src);
        look.kind = body.kind.clone();
        let inputs = copy_inputs(g, body, &mut 0)?;
        look.inputs_mut().into_iter().for_each(|v| *v = inputs.clone());
        look.based_on = Some(body.id.clone());
        if inner.is_some()
            && let [e] = src.inputs()
        {
            overall = Edge { label: None, values: BTreeMap::new(), ..e.clone() };
            // The controls sit where the preset has them.
            let own = src.settings().to_vec();
            look.macros_mut().into_iter().for_each(|v| *v = own.clone());
        }
    }
    look.family.clone_from(&src.family);
    look.tags.clone_from(&src.tags);
    look.description.clone_from(&src.description);
    look.origin = src.origin;
    root_nodes(g, look, overall)?;
    controls::enrich(g)
}

/// The library preset the look came from: the one people know, not a private part of it.
pub fn origin(g: &Graph) -> Option<&Node> {
    public(g, g.node(LOOK)?.based_on.as_deref()?)
}

/// `id`, or the preset it is a private part of.
pub fn public<'a>(g: &'a Graph, id: &str) -> Option<&'a Node> {
    let n = g.node(id)?;
    match &n.part_of {
        Some(p) => g.node(p).or(Some(n)),
        None => Some(n),
    }
}

/// How a look, or one of its blocks, is saved to the library.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Save {
    pub name: String,
    /// The library node to replace; a new one when missing.
    pub id: Option<NodeId>,
    pub family: String,
    pub tags: Vec<String>,
    pub description: String,
}

/// Saves the block at `path` (empty: the whole look, with its overall strength) to the library.
/// Every part that is still as the library has it is shared again; changed parts become private
/// parts of the new preset. Returns its id.
pub fn save(g: &mut Graph, path: &[EdgeId], how: &Save) -> Result<NodeId> {
    let before = g.clone();
    let done = save_inner(g, path, how);
    if done.is_err() {
        *g = before;
    }
    done
}

fn save_inner(g: &mut Graph, path: &[EdgeId], how: &Save) -> Result<NodeId> {
    let name = how.name.trim();
    if name.is_empty() || name.chars().count() > 96 {
        return Err(Error::Invalid("a name needs 1-96 characters".into()));
    }
    let id = match &how.id {
        Some(id) => {
            let old = g.node(id).ok_or_else(|| Error::NoNode(id.clone()))?;
            if old.is_genesis() || is_project(id) {
                return Err(Error::Invalid("only a preset of the library can be replaced".into()));
            }
            id.clone()
        }
        None => g.fresh_node_id("user", name),
    };
    let what = node_at(g, path).cloned().ok_or(Error::NoEdge(path.last().copied().unwrap_or(0)))?;
    let overall = if path.is_empty() { g.node(OUT).and_then(|n| n.inputs().first()).cloned() } else { None };
    let overall = overall.filter(|e| e.opacity != Binding::num(1.0) || e.blend != BlendMode::Normal || e.mask.is_some() || !e.enabled);
    let mut node = match what.kind {
        // A plain effect with this look's settings.
        NodeKind::Genesis { .. } => {
            let e = locate(g, path).map(|p| p.edge.clone()).unwrap_or_else(|| Edge::to(&what.id));
            let frozen = Edge { id: 0, home: None, pos: None, label: None, ..frozen(g, path, &e) };
            let mut n = Node::composite(&id, name, Mode::Chain);
            n.inputs_mut().into_iter().for_each(|v| v.push(frozen.clone()));
            n
        }
        NodeKind::Composite { mode, macros, .. } => {
            let inputs = fold_inputs(g, &what.id, &id, name)?;
            // The macros as this block has them here: its values at this place become its defaults.
            let values = if path.is_empty() { Params::defaults(&macros) } else { locate(g, path).map(|p| p.values).unwrap_or_default() };
            let macros = macros.iter().map(|m| values.0.get(&m.key).map_or_else(|| m.clone(), |v| m.clone().with_default(v))).collect();
            let mut n = Node::composite(&id, name, mode);
            n.kind = NodeKind::Composite { mode, inputs, macros };
            n
        }
    };
    node.family.clone_from(&how.family);
    node.tags.clone_from(&how.tags);
    node.description.clone_from(&how.description);
    node.origin = Origin::User;
    node.based_on = what.based_on.as_deref().and_then(|b| public(g, b)).map(|n| n.id.clone()).filter(|b| *b != id);
    if let Some(e) = overall {
        // The look at its overall strength: one path to it, handing every control on.
        let part = g.fresh_node_id("user", &format!("{name} look"));
        let mut inner = node.clone();
        inner.id.clone_from(&part);
        inner.part_of = Some(id.clone());
        let macros = node.settings().to_vec();
        let values = macros.iter().map(|m| (m.key.clone(), Binding::Link(Link::direct(&m.key)))).collect();
        g.insert(inner)?;
        let edge = Edge { id: 0, source: part, values, label: Some(OVERALL.to_owned()), home: None, pos: None, ..e };
        node.kind = NodeKind::Composite { mode: Mode::Chain, inputs: vec![edge], macros };
    }
    if how.id.is_some() {
        if let Some(old) = g.node(&id) {
            node.ui = old.ui.clone();
            node.based_on = node.based_on.or_else(|| old.based_on.clone());
            node.origin = if old.origin == Origin::Stock { Origin::Stock } else { Origin::User };
        }
        g.replace(node)?;
    } else {
        g.insert(node)?;
    }
    drop_unused_parts(g);
    Ok(id)
}

/// `e` with every link replaced by the value it has at `path`.
fn frozen(g: &Graph, path: &[EdgeId], e: &Edge) -> Edge {
    match locate(g, path) {
        Some(p) => freeze(e, p.parent.settings(), &p.parent_values),
        None => e.clone(),
    }
}

fn freeze(e: &Edge, macros: &[ParamSpec], values: &Params) -> Edge {
    let mut out = e.clone();
    for b in out.values.values_mut().chain(std::iter::once(&mut out.opacity)) {
        if let Binding::Link(_) = b {
            *b = Binding::Const(b.eval(macros, values).unwrap_or(Value::Num(0.0)));
        }
    }
    out
}

/// The paths of the project node `id`, for a library node: each source is the library's own node
/// again where nothing in it changed, else a new private part of `owner`.
fn fold_inputs(g: &mut Graph, id: &str, owner: &str, owner_name: &str) -> Result<Vec<Edge>> {
    let edges = g.node(id).map(|n| n.inputs().to_vec()).unwrap_or_default();
    let mut out = Vec::with_capacity(edges.len());
    for e in edges {
        let source = fold(g, &e.source, owner, owner_name)?;
        out.push(Edge { id: 0, source, home: None, pos: None, ..e });
    }
    Ok(out)
}

fn fold(g: &mut Graph, id: &str, owner: &str, owner_name: &str) -> Result<NodeId> {
    let node = g.node(id).cloned().ok_or_else(|| Error::NoNode(id.to_owned()))?;
    if node.is_genesis() || !is_project(id) {
        return Ok(node.id);
    }
    let inputs = fold_inputs(g, id, owner, owner_name)?;
    if let Some(base) = node.based_on.as_deref().and_then(|b| g.node(b))
        && base.id != owner
        && base.part_of.as_deref() != Some(owner)
        && !g.depends_on(&base.id, owner)
        && same_design(base, &node, &inputs)
    {
        return Ok(base.id.clone());
    }
    let mut part = node.clone();
    part.id = g.fresh_node_id("user", &format!("{owner_name} {}", node.name));
    part.part_of = Some(owner.to_owned());
    part.based_on = node.based_on.as_deref().and_then(|b| public(g, b)).map(|n| n.id.clone()).filter(|b| b != owner);
    part.origin = Origin::User;
    part.ui = Default::default();
    part.inputs_mut().into_iter().for_each(|v| *v = inputs.clone());
    // `owner` may not exist yet: the part is inserted first and only names it.
    g.insert(part)
}

/// Whether `node`, with its sources folded into `inputs`, does exactly what `base` does.
fn same_design(base: &Node, node: &Node, inputs: &[Edge]) -> bool {
    let plain = |m: &ParamSpec| ParamSpec { group: String::new(), ..m.clone() };
    base.mode() == node.mode()
        && base.name == node.name
        && base.settings().len() == node.settings().len()
        && base.settings().iter().zip(node.settings()).all(|(a, b)| plain(a) == plain(b))
        && base.inputs().len() == inputs.len()
        && base.inputs().iter().zip(inputs).all(|(a, b)| same_use(a, b))
}

fn same_use(a: &Edge, b: &Edge) -> bool {
    a.source == b.source
        && a.values == b.values
        && a.opacity == b.opacity
        && a.blend == b.blend
        && a.mask == b.mask
        && a.enabled == b.enabled
}

/// Removes private parts whose preset is gone or no longer uses them.
pub fn drop_unused_parts(g: &mut Graph) {
    loop {
        let used: BTreeSet<NodeId> = g.nodes().flat_map(|n| n.inputs().iter().map(|e| e.source.clone())).collect();
        let dead: Vec<NodeId> = g.nodes().filter(|n| n.part_of.is_some() && !used.contains(&n.id)).map(|n| n.id.clone()).collect();
        if dead.is_empty() {
            return;
        }
        for id in dead {
            g.raw_remove(&id);
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Blocks

fn need_place<'a>(g: &'a Graph, path: &[EdgeId]) -> Result<Place<'a>> {
    locate(g, path).ok_or(Error::NoEdge(path.last().copied().unwrap_or(0)))
}

/// The parent's macro values where the project first uses it.
fn values_at(g: &Graph, node: &str) -> Params {
    match place_of(g, node) {
        Some(p) if !p.is_empty() => locate(g, &p).map(|p| p.values).unwrap_or_default(),
        _ => g.node(node).map(|n| Params::defaults(n.settings())).unwrap_or_default(),
    }
}

/// Adds a private copy of `source` to the group `parent`. Returns its edge.
pub fn add(g: &mut Graph, parent: &str, source: &str, index: Option<usize>) -> Result<EdgeId> {
    group_node(g, parent)?;
    let copy = copy_in(g, source)?;
    let e = g.connect(parent, Edge::to(&copy), index);
    tidy(g);
    e
}

fn group_node<'a>(g: &'a Graph, id: &str) -> Result<&'a Node> {
    let n = g.node(id).ok_or_else(|| Error::NoNode(id.to_owned()))?;
    if !is_project(id) || n.is_genesis() || id == OUT {
        return Err(Error::Invalid(format!("{} cannot hold blocks", n.name)));
    }
    Ok(n)
}

/// Takes a block out of the look for good.
pub fn remove(g: &mut Graph, parent: &str, edge: EdgeId) -> Result<()> {
    group_node(g, parent)?;
    g.disconnect(parent, edge)?;
    tidy(g);
    Ok(())
}

/// Moves a block to position `index` of the group `to` (its own group: reorders it). Settings
/// that follow one of the look's controls keep following it; other links become plain values, so
/// the block does the same as before. Returns its edge.
pub fn relocate(g: &mut Graph, parent: &str, edge: EdgeId, to: &str, index: Option<usize>) -> Result<EdgeId> {
    group_node(g, parent)?;
    group_node(g, to)?;
    if parent == to {
        g.move_edge(parent, edge, index.unwrap_or(usize::MAX))?;
        return Ok(edge);
    }
    let old = g.edge(parent, edge).cloned().ok_or(Error::NoEdge(edge))?;
    if old.source == to || g.depends_on(&old.source, to) {
        return Err(Error::Cycle { parent: to.to_owned(), child: old.source });
    }
    // The controls that reach this block, before it moves.
    let mut followed = Vec::new();
    if let Some(path) = place_of_edge(g, parent, edge) {
        let settings = old.values.keys().cloned().map(Some).chain(std::iter::once(None));
        for s in settings {
            if let Some(t) = controls::trace(g, &path, s.as_deref()) {
                followed.push((s, t));
            }
        }
    }
    let values = values_at(g, parent);
    let macros = g.node(parent).map(|n| n.settings().to_vec()).unwrap_or_default();
    let mut e = freeze(&old, &macros, &values);
    e.home = None;
    g.disconnect(parent, edge)?;
    let id = g.connect(to, e, index)?;
    if let Some(path) = place_of_edge(g, to, id).filter(|p| root_of(g, p) == LOOK) {
        for (setting, t) in followed {
            controls::thread(g, &path, setting.as_deref(), Binding::Link(t))?;
        }
    }
    tidy(g);
    Ok(id)
}

/// Uses the block at `(parent, edge)` in the group `to` as well: one block, two uses, so a change
/// inside it shows in both. Returns the new use's edge.
pub fn link(g: &mut Graph, parent: &str, edge: EdgeId, to: &str, index: Option<usize>) -> Result<EdgeId> {
    group_node(g, parent)?;
    group_node(g, to)?;
    let old = g.edge(parent, edge).cloned().ok_or(Error::NoEdge(edge))?;
    let macros = g.node(parent).map(|n| n.settings().to_vec()).unwrap_or_default();
    let e = freeze(&old, &macros, &values_at(g, parent));
    g.connect(to, Edge { id: 0, home: None, pos: None, ..e }, index)
}

/// Gives a use of a block that is used elsewhere too its own copy.
pub fn unlink(g: &mut Graph, parent: &str, edge: EdgeId) -> Result<()> {
    group_node(g, parent)?;
    let source = g.edge(parent, edge).map(|e| e.source.clone()).ok_or(Error::NoEdge(edge))?;
    if g.parents(&source).len() < 2 {
        return Ok(());
    }
    let copy = copy_in(g, &source)?;
    g.update_edge(parent, edge, |e| e.source = copy.clone())
}

/// Copies a block next to itself. Returns the copy's edge.
pub fn duplicate(g: &mut Graph, parent: &str, edge: EdgeId) -> Result<EdgeId> {
    group_node(g, parent)?;
    let at = g.node(parent).and_then(|n| n.inputs().iter().position(|e| e.id == edge)).ok_or(Error::NoEdge(edge))?;
    let old = g.edge(parent, edge).cloned().ok_or(Error::NoEdge(edge))?;
    let source = copy_in(g, &old.source)?;
    let pos = old.pos.map(|[x, y]| [x + 24.0, y + 40.0]);
    g.connect(parent, Edge { id: 0, source, pos, ..old }, Some(at + 1))
}

/// Swaps a block for a copy of another node, keeping its strength, blending and where it applies.
pub fn replace(g: &mut Graph, parent: &str, edge: EdgeId, source: &str) -> Result<()> {
    group_node(g, parent)?;
    let copy = copy_in(g, source)?;
    g.update_edge(parent, edge, |e| {
        e.source = copy.clone();
        e.values.clear();
        e.label = None;
        e.home = None;
    })?;
    tidy(g);
    Ok(())
}

/// Puts blocks of one group into a new group in their place. Controls keep working: the new group
/// hands them on. Returns the new group's edge.
pub fn group(g: &mut Graph, parent: &str, edges: &[EdgeId], name: &str, mode: Mode) -> Result<EdgeId> {
    let p = group_node(g, parent)?.clone();
    let chosen: Vec<Edge> = p.inputs().iter().filter(|e| edges.contains(&e.id)).cloned().collect();
    let Some(first) = p.inputs().iter().position(|e| edges.contains(&e.id)) else {
        return Err(Error::Invalid("pick at least one block to group".into()));
    };
    let values = values_at(g, parent);
    let mut keys = BTreeSet::new();
    for e in &chosen {
        for b in e.values.values().chain(std::iter::once(&e.opacity)) {
            if let Binding::Link(l) = b {
                keys.insert(l.macro_key.clone());
            }
        }
    }
    let macros: Vec<ParamSpec> = p
        .settings()
        .iter()
        .filter(|m| keys.contains(&m.key))
        .map(|m| values.0.get(&m.key).map_or_else(|| m.clone(), |v| m.clone().with_default(v)))
        .collect();
    let mut n = Node::composite(&g.fresh_node_id("project.b", name), name, mode);
    let mut use_of = Edge::to(&n.id);
    use_of.pos = chosen.first().and_then(|e| e.pos);
    for m in &macros {
        use_of.values.insert(m.key.clone(), Binding::Link(Link::direct(&m.key)));
    }
    n.kind = NodeKind::Composite { mode, inputs: chosen.iter().map(|e| Edge { home: None, ..e.clone() }).collect(), macros };
    for e in &chosen {
        g.disconnect(parent, e.id)?;
    }
    g.insert(n)?;
    g.connect(parent, use_of, Some(first))
}

/// Takes a group apart: its blocks take its place. Returns their edges.
pub fn ungroup(g: &mut Graph, parent: &str, edge: EdgeId) -> Result<Vec<EdgeId>> {
    let p = group_node(g, parent)?;
    let at = p.inputs().iter().position(|e| e.id == edge).ok_or(Error::NoEdge(edge))?;
    let outer = p.inputs()[at].clone();
    let inner = g.node(&outer.source).cloned().ok_or_else(|| Error::NoNode(outer.source.clone()))?;
    if inner.is_genesis() {
        return Err(Error::Invalid(format!("{} is a single effect: there is nothing to take apart", inner.name)));
    }
    let lifted: Vec<Edge> = inner.inputs().iter().map(|e| lift(e, inner.settings(), &outer)).collect();
    let shared = g.parents(&inner.id).len() > 1;
    g.disconnect(parent, edge)?;
    let mut out = Vec::with_capacity(lifted.len());
    for (k, mut e) in lifted.into_iter().enumerate() {
        e.home = None;
        if shared {
            e.source = copy_in(g, &e.source)?;
        }
        out.push(g.connect(parent, e, Some(at + k))?);
    }
    tidy(g);
    Ok(out)
}

/// A group's inner path as a path of the group's own parent: links to the group's macros become
/// what the group's path set them to.
fn lift(e: &Edge, macros: &[ParamSpec], outer: &Edge) -> Edge {
    let defaults = Params::defaults(macros);
    let through = |b: &Binding| -> Binding {
        let Binding::Link(l) = b else { return b.clone() };
        match outer.values.get(&l.macro_key) {
            Some(Binding::Link(o)) => Binding::Link(compose(l, o, macros)),
            Some(Binding::Const(v)) => {
                let mut values = defaults.clone();
                values.set(&l.macro_key, v.clone());
                Binding::Const(b.eval(macros, &values).unwrap_or(Value::Num(0.0)))
            }
            None => Binding::Const(b.eval(macros, &defaults).unwrap_or(Value::Num(0.0))),
        }
    };
    let mut out = e.clone();
    out.values = e.values.iter().map(|(k, b)| (k.clone(), through(b))).collect();
    out.opacity = through(&e.opacity);
    // The group's own strength carries over to each block (exactly, for a group of one).
    match (&out.opacity, &outer.opacity) {
        (Binding::Const(a), Binding::Const(b)) => out.opacity = Binding::num(a.as_f64().unwrap_or(1.0) * b.as_f64().unwrap_or(1.0)),
        (Binding::Const(a), Binding::Link(l)) => {
            let k = a.as_f64().unwrap_or(1.0);
            out.opacity =
                Binding::Link(if l.curve == Curve::Direct { l.clone() } else { Link { from: l.from * k, to: l.to * k, ..l.clone() } });
        }
        (Binding::Link(_), _) => {}
    }
    out.enabled &= outer.enabled;
    if out.blend == BlendMode::Normal {
        out.blend = outer.blend;
    }
    out.mask = out.mask.or(outer.mask);
    out
}

/// The link that does what `inner` does with a macro that itself follows `outer`.
pub(crate) fn compose(inner: &Link, outer: &Link, macros: &[ParamSpec]) -> Link {
    if outer.curve == Curve::Direct {
        return Link { macro_key: outer.macro_key.clone(), ..inner.clone() };
    }
    if inner.curve == Curve::Direct {
        return outer.clone();
    }
    let at = |x: f64| {
        let mut v = Params::defaults(macros);
        v.set(&inner.macro_key, Value::Num(x));
        Binding::Link(inner.clone()).eval(macros, &v).and_then(|v| v.as_f64()).unwrap_or(0.0)
    };
    let curve = if outer.curve == Curve::Linear { inner.curve } else { outer.curve };
    Link { macro_key: outer.macro_key.clone(), from: at(outer.from), to: at(outer.to), curve }
}

/// Removes project nodes nothing uses, and hand-on macros nothing inside follows any more.
pub fn tidy(g: &mut Graph) {
    let mut keep: BTreeSet<NodeId> = [OUT, LOOK, LOOSE].into_iter().map(str::to_owned).collect();
    for root in [OUT, LOOSE] {
        keep.extend(g.descendants(root));
    }
    g.raw_retain(|n| !is_project(&n.id) || keep.contains(&n.id));
    loop {
        let mut idle: Option<(NodeId, String)> = None;
        for n in g.nodes().filter(|n| is_project(&n.id) && n.id != LOOK) {
            for m in n.settings().iter().filter(|m| m.key.starts_with(VIA)) {
                let followed = n.inputs().iter().any(|e| {
                    e.values.values().chain(std::iter::once(&e.opacity)).any(|b| matches!(b, Binding::Link(l) if l.macro_key == m.key))
                });
                if !followed {
                    idle = Some((n.id.clone(), m.key.clone()));
                }
            }
        }
        let Some((id, key)) = idle else { return };
        let left: Vec<ParamSpec> = g.node(&id).map(|n| n.settings().iter().filter(|m| m.key != key).cloned().collect()).unwrap_or_default();
        if g.set_macros(&id, left).is_err() {
            return;
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Values

/// The setting `setting` of the block at `path` (`None`: its strength).
pub fn setting_spec(g: &Graph, path: &[EdgeId], setting: Option<&str>) -> Option<ParamSpec> {
    match setting {
        None => Some(controls::strength_spec("")),
        Some(k) => node_at(g, path)?.settings().iter().find(|s| s.key == k).cloned(),
    }
}

/// The value the setting has at that place, links followed.
pub fn value_at(g: &Graph, path: &[EdgeId], setting: Option<&str>) -> Option<Value> {
    if path.is_empty() {
        return match setting {
            None => g.node(OUT)?.inputs().first().map(|e| Value::Num(f64::from(resolve_opacity(e, &[], &Params::default())))),
            Some(k) => g.node(LOOK)?.settings().iter().find(|s| s.key == k).map(ParamSpec::default_value),
        };
    }
    let p = locate(g, path)?;
    match setting {
        None => Some(Value::Num(f64::from(p.strength))),
        Some(k) => p.values.0.get(k).cloned(),
    }
}

/// Sets one setting of one block (`setting: None` is its strength; an empty path is the look: its
/// controls and overall strength). Only that block changes. A setting that follows a control goes
/// on following it, over a range shifted so it has the new value now.
pub fn set_value(g: &mut Graph, path: &[EdgeId], setting: Option<&str>, value: &Value) -> Result<()> {
    if path.is_empty() {
        return match setting {
            None => {
                let (parent, edge) = edge_at(g, path).ok_or(Error::NoEdge(0))?;
                let x = value.as_f64().unwrap_or(1.0).clamp(0.0, 1.0);
                g.update_edge(&parent, edge, |e| e.opacity = Binding::num(x))
            }
            Some(k) => set_macro_value(g, LOOK, k, value),
        };
    }
    let spec = setting_spec(g, path, setting).ok_or_else(|| Error::NoSetting {
        node: need_place(g, path).map(|p| p.node.id.clone()).unwrap_or_default(),
        key: setting.unwrap_or_default().to_owned(),
    })?;
    let v = spec.coerce(value).map_err(Error::Invalid)?;
    let p = need_place(g, path)?;
    let binding = match setting {
        None => Some(&p.edge.opacity),
        Some(k) => p.edge.values.get(k),
    };
    let next = match binding {
        Some(Binding::Link(l)) => rerange(l, p.parent.settings(), &p.parent_values, &spec, &v),
        _ => Binding::Const(v),
    };
    let (parent, edge) = (p.parent.id.clone(), p.edge.id);
    g.update_edge(&parent, edge, |e| match setting {
        None => e.opacity = next.clone(),
        Some(k) => {
            e.values.insert(k.to_owned(), next.clone());
        }
    })
}

/// Sets the value of one macro of `id` (its default).
pub fn set_macro_value(g: &mut Graph, id: &str, key: &str, value: &Value) -> Result<()> {
    let mut macros = g.node(id).ok_or_else(|| Error::NoNode(id.to_owned()))?.settings().to_vec();
    let m = macros.iter_mut().find(|m| m.key == key).ok_or_else(|| Error::NoMacro(key.to_owned()))?;
    m.coerce(value).map_err(Error::Invalid)?;
    *m = m.clone().with_default(value);
    g.set_macros(id, macros)
}

/// `l` shifted so that it gives `v` at the macro's current position, moving the end nearer to
/// that position first and the other only when the first runs out of room.
pub(crate) fn rerange(l: &Link, macros: &[ParamSpec], values: &Params, spec: &ParamSpec, v: &Value) -> Binding {
    let (Some(m), Some(v), Some((lo, hi))) = (macros.iter().find(|m| m.key == l.macro_key), v.as_f64(), spec.range()) else {
        return Binding::Const(v.clone());
    };
    if !m.is_linkable() {
        return Binding::num(v);
    }
    let x = values.0.get(&m.key).and_then(Value::as_f64).unwrap_or_else(|| m.default_value().as_f64().unwrap_or(0.0));
    if l.curve == Curve::Direct && x == v {
        return Binding::Link(l.clone());
    }
    let direct = l.curve == Curve::Direct;
    let curve = if direct { Curve::Linear } else { l.curve };
    let (mut from, mut to) = if direct { m.range().unwrap_or((lo, hi)) } else { (l.from, l.to) };
    let t = curve.apply(m.to_unit(x).unwrap_or(0.0));
    let solve_to = |from: f64| if t > 1e-6 { from + (v - from) / t } else { f64::NAN };
    let solve_from = |to: f64| if t < 1.0 - 1e-6 { (v - to * t) / (1.0 - t) } else { f64::NAN };
    let inside = |x: f64| x.is_finite() && x >= lo - 1e-9 && x <= hi + 1e-9;
    if t >= 0.5 {
        to = solve_to(from);
        if !inside(to) {
            to = to.clamp(lo, hi);
            from = solve_from(to);
        }
    } else {
        from = solve_from(to);
        if !inside(from) {
            from = from.clamp(lo, hi);
            to = solve_to(from);
        }
    }
    if !(from.is_finite() && to.is_finite()) {
        return Binding::num(v);
    }
    Binding::Link(Link { macro_key: l.macro_key.clone(), from: from.clamp(lo, hi), to: to.clamp(lo, hi), curve })
}

// ------------------------------------------------------------------------------------------------
// Back to how it was

/// The path of the library node that `e`, a path of the private copy `parent`, was copied from.
pub fn home_edge<'a>(g: &'a Graph, parent: &Node, e: &Edge) -> Option<&'a Edge> {
    let base = g.node(parent.based_on.as_deref()?)?;
    let home = base.inputs().get(e.home? as usize)?;
    let source = g.node(&e.source)?;
    let same = if source.is_genesis() { home.source == source.id } else { source.based_on.as_deref() == Some(&home.source) };
    same.then_some(home)
}

/// The value the setting had when its preset was opened, at the preset's own control positions
/// (`None`: the block was added here, or the setting is unknown).
pub fn original_value(g: &Graph, path: &[EdgeId], setting: Option<&str>) -> Option<Value> {
    if path.is_empty() {
        let key = setting?;
        return controls::original_controls(g)?.into_iter().find(|m| m.key == key).map(|m| m.default_value());
    }
    let p = locate(g, path)?;
    let home = home_edge(g, p.parent, p.edge)?;
    let base = g.node(p.parent.based_on.as_deref()?)?;
    // The parent's own macros stand where its use in the preset put them, so follow links with the
    // values the parent has here unless the project changed them.
    let mut values = Params::defaults(base.settings());
    for (k, v) in &p.parent_values.0 {
        if base.settings().iter().any(|m| &m.key == k) {
            values.set(k, v.clone());
        }
    }
    let binding = match setting {
        None => Some(&home.opacity),
        Some(k) => home.values.get(k),
    };
    match binding {
        Some(b) => {
            let v = b.eval(base.settings(), &values)?;
            setting_spec(g, path, setting)?.coerce(&v).ok()
        }
        None => setting_spec(g, path, setting).map(|s| s.default_value()),
    }
}

/// Puts one block back as its preset has it (a block added here: to its defaults), settings,
/// strength, blending and everything inside it. Controls stay connected.
pub fn reset(g: &mut Graph, path: &[EdgeId]) -> Result<()> {
    let p = need_place(g, path)?;
    let (parent, edge) = (p.parent.id.clone(), p.edge.id);
    reset_edge(g, &parent, edge, 0)?;
    tidy(g);
    Ok(())
}

fn reset_edge(g: &mut Graph, parent: &str, edge: EdgeId, depth: usize) -> Result<()> {
    if depth > 64 {
        return Ok(());
    }
    let pn = g.node(parent).cloned().ok_or_else(|| Error::NoNode(parent.to_owned()))?;
    let e = g.edge(parent, edge).cloned().ok_or(Error::NoEdge(edge))?;
    let home = home_edge(g, &pn, &e).cloned();
    let base_macros = pn.based_on.as_deref().and_then(|b| g.node(b)).map(|b| b.settings().to_vec()).unwrap_or_default();
    let values = values_at(g, parent);
    let source = g.node(&e.source).cloned().ok_or_else(|| Error::NoNode(e.source.clone()))?;
    let back = |now: Option<&Binding>, was: Option<&Binding>, spec: &ParamSpec| -> Option<Binding> {
        if let Some(Binding::Link(l)) = was
            && pn.settings().iter().any(|m| m.key == l.macro_key)
        {
            return Some(Binding::Link(l.clone()));
        }
        let v = was.and_then(|b| b.eval(&base_macros, &Params::defaults(&base_macros))).and_then(|v| spec.coerce(&v).ok());
        match now {
            Some(link @ Binding::Link(l)) => {
                let goal = v.unwrap_or_else(|| spec.default_value());
                // A colour cannot be re-ranged, so its control lets go of it only where it has to.
                let there = link.eval(pn.settings(), &values).and_then(|v| spec.coerce(&v).ok()) == Some(goal.clone());
                Some(if there { link.clone() } else { rerange(l, pn.settings(), &values, spec, &goal) })
            }
            _ => v.map(Binding::Const),
        }
    };
    let mut next = home.clone().unwrap_or_else(|| Edge::to(&e.source));
    (next.id, next.home, next.pos) = (e.id, e.home, e.pos);
    next.source.clone_from(&e.source);
    next.label = home.as_ref().and_then(|h| h.label.clone());
    next.opacity = back(Some(&e.opacity), Some(home.as_ref().map_or(&Binding::num(1.0), |h| &h.opacity)), &controls::strength_spec(""))
        .unwrap_or_else(|| Binding::num(1.0));
    next.values.clear();
    for s in source.settings() {
        if s.key.starts_with(VIA) {
            // A hand-on macro has nothing to go back to: what it reaches is reset below.
            if let Some(b) = e.values.get(&s.key) {
                next.values.insert(s.key.clone(), b.clone());
            }
            continue;
        }
        if let Some(b) = back(e.values.get(&s.key), home.as_ref().and_then(|h| h.values.get(&s.key)), s) {
            next.values.insert(s.key.clone(), b);
        }
    }
    g.update_edge(parent, edge, |slot| *slot = next.clone())?;
    if source.is_genesis() {
        return Ok(());
    }
    // Inside: put each block back in its place, or copy the original afresh when blocks were
    // added or taken away.
    let Some(base) = source.based_on.as_deref().and_then(|b| g.node(b)).cloned() else { return Ok(()) };
    let mut order: Vec<(u32, EdgeId)> = Vec::new();
    for x in source.inputs() {
        if home_edge(g, &source, x).is_some()
            && let Some(h) = x.home
        {
            order.push((h, x.id));
        }
    }
    order.sort_unstable();
    let whole = order.len() == source.inputs().len()
        && order.len() == base.inputs().len()
        && order.iter().enumerate().all(|(i, (h, _))| *h as usize == i);
    if whole {
        let mut n = source.clone();
        n.name.clone_from(&base.name);
        if let NodeKind::Composite { mode, inputs, macros } = &mut n.kind {
            *mode = base.mode();
            inputs.sort_by_key(|x| x.home);
            for m in macros.iter_mut() {
                if let Some(b) = base.settings().iter().find(|b| b.key == m.key) {
                    *m = b.clone();
                }
            }
        }
        g.raw_insert(n);
        for (_, x) in order {
            reset_edge(g, &source.id, x, depth + 1)?;
        }
    } else {
        let fresh = copy_in(g, &base.id)?;
        let keep: BTreeSet<String> = base.settings().iter().map(|s| s.key.clone()).collect();
        g.update_edge(parent, edge, |slot| {
            slot.source = fresh.clone();
            slot.values.retain(|k, _| keep.contains(k));
        })?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------
// Looking at a part

/// The project up to and including the block at `path`: every later block is left out, in its
/// group and in the groups around it. Renders the picture as it leaves that block.
pub fn until(project: &Graph, path: &[EdgeId]) -> Graph {
    let mut g = project.clone();
    let mut parent = root_of(project, path).to_owned();
    if parent == LOOSE {
        return alone(project, path);
    }
    for id in path {
        let Some(n) = g.node_mut(&parent) else { break };
        let Some(inputs) = n.inputs_mut() else { break };
        let Some(at) = inputs.iter().position(|e| e.id == *id) else { break };
        inputs.truncate(at + 1);
        parent.clone_from(&inputs[at].source);
    }
    g
}

/// The project with the block at `path` switched off (or on, when it is off): what the picture
/// is without it.
pub fn toggled(project: &Graph, path: &[EdgeId]) -> Graph {
    let mut g = project.clone();
    if let Some((parent, edge)) = edge_at(project, path)
        && let Some(e) = g.node_mut(&parent).and_then(Node::inputs_mut).and_then(|v| v.iter_mut().find(|e| e.id == edge))
    {
        e.enabled = !e.enabled;
    }
    g
}

/// Only the block at `path`, with the values it has there, on the untouched picture.
pub fn alone(project: &Graph, path: &[EdgeId]) -> Graph {
    let mut g = project.clone();
    let Some(p) = locate(project, path) else { return g };
    let mut e = freeze(p.edge, p.parent.settings(), &p.parent_values);
    e.enabled = true;
    if let Some(look) = g.node_mut(LOOK) {
        look.kind = NodeKind::Composite { mode: Mode::Chain, inputs: vec![e], macros: Vec::new() };
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock;

    fn opened(id: &str) -> Graph {
        let mut g = stock::graph().expect("stock");
        open(&mut g, id).expect("open");
        g.validate().expect("valid");
        g
    }

    #[test]
    fn opening_a_look_copies_every_block_and_leaves_the_library_alone() {
        let lib = stock::graph().expect("stock");
        let mut g = lib.clone();
        open(&mut g, "s.linxen_signature").expect("open");
        g.validate().expect("valid");
        assert_eq!(library(&g).nodes().count(), lib.nodes().count());
        for n in lib.nodes() {
            assert_eq!(library(&g).node(&n.id), Some(n));
        }
        // No block of the look is a library node, and none is shared.
        let all = places(&g, LOOK);
        let mut seen = BTreeSet::new();
        for p in &all {
            let at = locate(&g, p).expect("place");
            if !at.node.is_genesis() {
                assert!(is_project(&at.node.id));
                assert!(seen.insert(at.node.id.clone()), "{} is one block, not two", at.node.name);
            }
        }
        assert!(all.len() > 6);
        assert_eq!(origin(&g).map(|n| n.id.as_str()), Some("s.linxen_signature"));
    }

    #[test]
    fn changing_one_block_changes_no_other_even_when_a_control_moves_both() {
        let mut g = opened("c.crystal_light");
        let blocks = places(&g, LOOK);
        let linked: Vec<_> = blocks
            .iter()
            .filter_map(|p| {
                let at = locate(&g, p)?;
                let (k, _) = at.edge.values.iter().find(|(_, b)| matches!(b, Binding::Link(_)))?;
                Some((p.clone(), k.clone()))
            })
            .collect();
        let (path, key) = linked.first().cloned().expect("a setting that follows a control");
        let before: Vec<_> = blocks.iter().map(|p| locate(&g, p).map(|p| p.values)).collect();
        set_value(&mut g, &path, Some(&key), &Value::Num(0.123)).expect("set");
        let now = value_at(&g, &path, Some(&key)).and_then(|v| v.as_f64()).unwrap_or(0.0);
        assert!((now - 0.123).abs() < 1e-6, "the block has the value it was given");
        assert!(matches!(locate(&g, &path).expect("place").edge.values.get(&key), Some(Binding::Link(_))), "and still follows");
        for (p, was) in blocks.iter().zip(before) {
            if !p.starts_with(&path) {
                assert_eq!(locate(&g, p).map(|p| p.values), was);
            }
        }
    }

    #[test]
    fn an_untouched_look_saves_as_a_node_that_shares_the_library_again() {
        let mut g = stock::graph().expect("stock");
        let count = g.len();
        start(&mut g, "Mine").expect("start");
        add(&mut g, LOOK, "c.neon_tubes", None).expect("add");
        add(&mut g, LOOK, "g.bloom", None).expect("add");
        let id = save(&mut g, &[], &Save { name: "Mine".into(), ..Save::default() }).expect("save");
        let sources: Vec<&str> = g.node(&id).expect("node").inputs().iter().map(|e| e.source.as_str()).collect();
        assert_eq!(sources, ["c.neon_tubes", "g.bloom"]);
        assert_eq!(library(&g).len(), count + 1);
        g.validate().expect("valid");
    }

    #[test]
    fn a_changed_block_is_saved_as_a_private_part_and_the_origin_is_kept() {
        let mut g = opened("l.cyber_neon");
        let deep = places(&g, LOOK).into_iter().find(|p| p.len() == 2).expect("a block inside a block");
        g.update_edge(&locate(&g, &deep).expect("p").parent.id.clone(), *deep.last().expect("id"), |e| e.enabled = false).expect("off");
        set_value(&mut g, &[], None, &Value::Num(0.5)).expect("overall");
        let id = save(&mut g, &[], &Save { name: "My Neon".into(), ..Save::default() }).expect("save");
        g.validate().expect("valid");
        let n = g.node(&id).expect("node");
        assert_eq!(n.based_on.as_deref(), Some("l.cyber_neon"));
        assert!(g.nodes().any(|n| n.part_of.as_deref() == Some(&id)));
        // Opened again it is the same look, at the same overall strength.
        let was = extract(&g);
        open(&mut g, &id).expect("open again");
        assert_eq!(value_at(&g, &[], None), Some(Value::Num(0.5)));
        assert_eq!(places(&g, LOOK).len(), places(&was, LOOK).len());
        // Saving over it drops the parts it no longer needs.
        open(&mut g, "l.cyber_neon").expect("open");
        save(&mut g, &[], &Save { name: "My Neon".into(), id: Some(id.clone()), ..Save::default() }).expect("save over");
        g.validate().expect("valid");
        g.remove(&id).expect("delete");
        drop_unused_parts(&mut g);
        assert!(!g.nodes().any(|n| n.part_of.is_some()));
    }

    #[test]
    fn blocks_move_group_and_ungroup_without_changing_their_values() {
        let mut g = opened("l.detective_noir");
        let first = g.node(LOOK).expect("look").inputs()[0].id;
        let ids: Vec<EdgeId> = g.node(LOOK).expect("look").inputs()[1..3].iter().map(|e| e.id).collect();
        let was: Vec<_> = ids.iter().map(|e| locate(&g, &[*e]).map(|p| (p.values, p.strength))).collect();
        let grp = group(&mut g, LOOK, &ids, "Light", Mode::Chain).expect("group");
        g.validate().expect("valid");
        let inside: Vec<_> = ids.iter().map(|e| locate(&g, &[grp, *e]).map(|p| (p.values, p.strength))).collect();
        assert_eq!(inside, was);
        // Its blinds still follow the control.
        assert!(controls::trace(&g, &[grp, ids[0]], None).is_some());
        let back = ungroup(&mut g, LOOK, grp).expect("ungroup");
        g.validate().expect("valid");
        let after: Vec<_> = back.iter().map(|e| locate(&g, &[*e]).map(|p| (p.values, p.strength))).collect();
        assert_eq!(after, was);
        assert!(controls::trace(&g, &[back[0]], None).is_some());
        // Out of the look and back in.
        let e = relocate(&mut g, LOOK, first, LOOSE, None).expect("put aside");
        assert_eq!(root_of(&g, &[e]), LOOSE);
        relocate(&mut g, LOOSE, e, LOOK, Some(0)).expect("connect");
        g.validate().expect("valid");
    }

    #[test]
    fn a_block_cannot_be_put_inside_itself() {
        let mut g = opened("l.cyber_neon");
        let (e, inner) = {
            let look = g.node(LOOK).expect("look");
            let e = look.inputs().iter().find(|e| g.node(&e.source).is_some_and(|n| !n.is_genesis())).expect("a group");
            (e.id, e.source.clone())
        };
        let before = g.clone();
        assert!(matches!(relocate(&mut g, LOOK, e, &inner, None), Err(Error::Cycle { .. })));
        assert_eq!(g, before);
    }

    #[test]
    fn a_block_goes_back_to_its_preset() {
        let mut g = opened("l.vapor_dream");
        let was = extract(&g);
        let all = places(&g, LOOK);
        let top = all.iter().find(|p| p.len() == 1 && all.iter().any(|q| q.len() == 3 && q.starts_with(p))).cloned().expect("a group");
        for p in all.iter().filter(|p| p.starts_with(&top)) {
            let s: Vec<ParamSpec> = locate(&g, p).expect("p").node.settings().to_vec();
            for s in s {
                if let Some((lo, hi)) = s.range() {
                    set_value(&mut g, p, Some(&s.key), &Value::Num(lo + (hi - lo) * 0.77)).expect("set");
                }
            }
            set_value(&mut g, p, None, &Value::Num(0.4)).expect("strength");
        }
        reset(&mut g, &top).expect("reset");
        for p in &all {
            let (a, b) = (locate(&was, p).expect("was"), locate(&g, p).expect("now"));
            assert!((a.strength - b.strength).abs() < 1e-5, "{}", a.name());
            for (k, v) in &a.values.0 {
                match (v.as_f64(), b.values.0.get(k).and_then(Value::as_f64)) {
                    (Some(x), Some(y)) => assert!((x - y).abs() < 1e-5, "{} {k}: {x} {y}", a.name()),
                    _ => assert_eq!(Some(v), b.values.0.get(k), "{} {k}", a.name()),
                }
            }
        }
    }

    #[test]
    fn every_stock_node_opens_and_saves() {
        let lib = stock::graph().expect("stock");
        for n in lib.composites().into_iter().filter(|n| lib.level(&n.id) >= 2) {
            let mut g = lib.clone();
            open(&mut g, &n.id).expect("open");
            g.validate().expect("valid");
            let id = save(&mut g, &[], &Save { name: format!("{} saved", n.name), ..Save::default() }).expect("save");
            g.validate().expect("valid after saving");
            assert_eq!(g.node(&id).and_then(|x| x.based_on.clone()), Some(n.id.clone()));
        }
    }
}
