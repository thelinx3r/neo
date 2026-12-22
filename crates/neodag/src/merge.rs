//! Putting changes to one look together, taking one of them back, and applying one by degrees.
//!
//! A version of a look is a list of nodes ([`crate::project::nodes`]). Two people (or a person
//! and NeoAgent) may change the same version at the same time; [`merge`] joins both changes. The
//! same step takes one change back while keeping everything done after it: merge the version
//! before the change into the version of now, seen from the version right after the change.
//!
//! Where both changed the very same thing, *ours* wins.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::catalog;
use crate::controls::strength_spec;
use crate::error::{Error, Result};
use crate::graph::{Binding, Curve, Edge, EdgeId, Graph, Link, Node, NodeId, NodeKind};
use crate::param::{ParamKind, ParamSpec, Params, Scale, Value};
use crate::project;

/// Joins the change from `base` to `theirs` into `ours`.
///
/// Blocks are told apart by their path ids, which survive moving, so a block moved on one side and
/// changed on the other is both moved and changed. A block taken out on either side is out. New
/// blocks of both sides stay, even when both sides happened to use the same ids for them.
pub fn merge(base: &[Node], ours: &[Node], theirs: &[Node]) -> Result<Vec<Node>> {
    let theirs = renumbered(base, ours, theirs);
    let (b, o, t) = (Side::new(base), Side::new(ours), Side::new(&theirs));
    let ids: BTreeSet<&str> = b.nodes.keys().chain(o.nodes.keys()).chain(t.nodes.keys()).copied().collect();
    let mut out = Vec::new();
    for id in ids {
        let (bn, on, tn) = (b.nodes.get(id).copied(), o.nodes.get(id).copied(), t.nodes.get(id).copied());
        let edges = |n: Option<&Node>| n.map(|n| n.inputs().iter().map(|e| e.id).collect::<Vec<_>>()).unwrap_or_default();
        let settings = |n: Option<&Node>| n.map(|n| n.settings().to_vec()).unwrap_or_default();
        let node = match (on, tn) {
            (Some(on), Some(tn)) => {
                let mut n = on.clone();
                n.name = pick(bn.map(|n| &n.name), &on.name, &tn.name);
                n.family = pick(bn.map(|n| &n.family), &on.family, &tn.family);
                n.tags = pick(bn.map(|n| &n.tags), &on.tags, &tn.tags);
                n.description = pick(bn.map(|n| &n.description), &on.description, &tn.description);
                n.origin = pick(bn.map(|n| &n.origin), &on.origin, &tn.origin);
                n.based_on = pick(bn.map(|n| &n.based_on), &on.based_on, &tn.based_on);
                n.ui = pick(bn.map(|n| &n.ui), &on.ui, &tn.ui);
                let order = ordered(&edges(bn), &edges(Some(on)), &edges(Some(tn)));
                n.kind = NodeKind::Composite {
                    mode: pick(bn.map(Node::mode).as_ref(), &on.mode(), &tn.mode()),
                    inputs: order.into_iter().filter_map(|e| merged_edge(&b, &o, &t, e)).collect(),
                    macros: merge_macros(&settings(bn), &settings(Some(on)), &settings(Some(tn))),
                };
                n
            }
            (Some(n), None) | (None, Some(n)) => {
                let mut n = n.clone();
                if let Some(inputs) = n.inputs_mut() {
                    *inputs = inputs.iter().filter_map(|e| merged_edge(&b, &o, &t, e.id)).collect();
                }
                n
            }
            (None, None) => continue,
        };
        out.push(node);
    }
    // A block both sides moved, to different groups, is where ours put it.
    let mut placed: BTreeSet<EdgeId> = BTreeSet::new();
    for n in &mut out {
        let parent = n.id.clone();
        if let Some(inputs) = n.inputs_mut() {
            inputs.retain(|e| {
                let moved_away = o.edges.get(&e.id).is_some_and(|(p, _)| *p != parent && b.edges.get(&e.id).is_none_or(|(q, _)| q != p));
                !moved_away && placed.insert(e.id)
            });
        }
    }
    finish(out, &[&t, &o, &b])
}

/// The look part of the way from `before` to `after`: `0` is before, `1` is after, and beyond that
/// numbers go on moving the same way. New blocks fade in and blocks taken out fade away, so a
/// change has an amount like any other effect.
pub fn between(before: &[Node], after: &[Node], t: f64) -> Result<Vec<Node>> {
    if t <= 0.0 {
        return Ok(before.to_vec());
    }
    if (t - 1.0).abs() < 1e-9 {
        return Ok(after.to_vec());
    }
    let (b, a) = (Side::new(before), Side::new(after));
    let mut next = b.edges.keys().chain(a.edges.keys()).max().copied().unwrap_or(0) + 1;
    let mut out: Vec<Node> = Vec::new();
    for (id, an) in &a.nodes {
        let mut n = (*an).clone();
        if let (Some(bn), Some(macros)) = (b.nodes.get(id), n.macros_mut()) {
            for m in macros.iter_mut() {
                if let Some(old) = bn.settings().iter().find(|x| x.key == m.key) {
                    *m = m.clone().with_default(&mix(&old.default_value(), &m.default_value(), t, m));
                }
            }
        }
        let now = n.settings().to_vec();
        let ends = Ends { before: b.nodes.get(id).map_or(&[], |n| n.settings()), after: an.settings(), now: &now, t };
        let mut inputs: Vec<Edge> = Vec::new();
        for e in an.inputs() {
            match b.edges.get(&e.id) {
                Some((_, old)) if old.source == e.source => inputs.push(ends.edge(old, e, a.settings(&e.source))),
                Some((_, old)) => {
                    // Swapped for another effect: one fades out while the other fades in.
                    if t < 1.0 {
                        inputs.push(Edge { id: next, ..faded(old, 1.0 - t) });
                        next += 1;
                    }
                    inputs.push(faded(e, t.min(1.0)));
                }
                None => inputs.push(faded(e, t.min(1.0))),
            }
        }
        if t < 1.0 {
            // Blocks that were taken out, after the block they used to follow.
            let mut previous: Option<EdgeId> = None;
            for e in b.nodes.get(id).map_or(&[][..], |n| n.inputs()) {
                if !a.edges.contains_key(&e.id) {
                    let at = previous.and_then(|p| inputs.iter().position(|x| x.id == p)).map_or(0, |i| i + 1);
                    inputs.insert(at, faded(e, 1.0 - t));
                }
                previous = Some(e.id);
            }
        }
        if let Some(slot) = n.inputs_mut() {
            *slot = inputs;
        }
        out.push(n);
    }
    out.extend(b.nodes.iter().filter(|(id, _)| !a.nodes.contains_key(*id)).map(|(_, n)| (*n).clone()));
    finish(out, &[&a, &b])
}

/// One version, indexed.
struct Side<'a> {
    nodes: BTreeMap<&'a str, &'a Node>,
    /// Every path, with the node it leads into.
    edges: BTreeMap<EdgeId, (&'a str, &'a Edge)>,
}

impl<'a> Side<'a> {
    fn new(nodes: &'a [Node]) -> Self {
        Self {
            nodes: nodes.iter().map(|n| (n.id.as_str(), n)).collect(),
            edges: nodes.iter().flat_map(|n| n.inputs().iter().map(|e| (e.id, (n.id.as_str(), e)))).collect(),
        }
    }

    fn settings(&self, id: &str) -> &'a [ParamSpec] {
        match self.nodes.get(id) {
            Some(n) => n.settings(),
            None => id.strip_prefix("g.").and_then(|op| catalog().get(op)).map_or(&[], |s| s.params.as_slice()),
        }
    }
}

/// `theirs`, with other ids for new nodes and paths whose ids `ours` gave to something else.
fn renumbered(base: &[Node], ours: &[Node], theirs: &[Node]) -> Vec<Node> {
    let (b, o) = (Side::new(base), Side::new(ours));
    let mut out = theirs.to_vec();
    let mut taken: BTreeSet<NodeId> = base.iter().chain(ours).chain(theirs).map(|n| n.id.clone()).collect();
    let mut names: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    for n in theirs {
        let same = |x: &Node| x.based_on == n.based_on && x.name == n.name && x.inputs().len() == n.inputs().len();
        let clash = !b.nodes.contains_key(n.id.as_str()) && o.nodes.get(n.id.as_str()).is_some_and(|x| !same(x));
        if clash && let Some(id) = (2..).map(|i| format!("{}-m{i}", n.id)).find(|id| !taken.contains(id)) {
            taken.insert(id.clone());
            names.insert(n.id.clone(), id);
        }
    }
    let mut next = [base, ours, theirs].iter().flat_map(|s| s.iter()).flat_map(|n| n.inputs()).map(|e| e.id).max().unwrap_or(0) + 1;
    for n in &mut out {
        if let Some(id) = names.get(&n.id) {
            n.id.clone_from(id);
        }
        let parent = n.id.clone();
        for e in n.inputs_mut().into_iter().flatten() {
            if let Some(id) = names.get(&e.source) {
                e.source.clone_from(id);
            }
            let clash = !b.edges.contains_key(&e.id) && o.edges.get(&e.id).is_some_and(|(p, x)| *p != parent || x.source != e.source);
            if clash {
                e.id = next;
                next += 1;
            }
        }
    }
    out
}

fn pick<T: PartialEq + Clone>(base: Option<&T>, ours: &T, theirs: &T) -> T {
    if base == Some(ours) { theirs.clone() } else { ours.clone() }
}

/// The order of a list both sides may have changed: what either side took out is out, what either
/// side added stays next to what it followed there.
fn ordered<K: PartialEq + Clone>(base: &[K], ours: &[K], theirs: &[K]) -> Vec<K> {
    let kept = |k: &K| !base.contains(k) || (ours.contains(k) && theirs.contains(k));
    let common = |side: &[K]| -> Vec<K> { side.iter().filter(|k| base.contains(k) && kept(k)).cloned().collect() };
    let (lead, other) = if common(ours) == common(base) { (theirs, ours) } else { (ours, theirs) };
    let mut out: Vec<K> = lead.iter().filter(|k| kept(k)).cloned().collect();
    let mut previous: Option<&K> = None;
    for k in other.iter().filter(|k| kept(k)) {
        if !out.contains(k) {
            let at = previous.and_then(|p| out.iter().position(|x| x == p)).map_or(0, |i| i + 1);
            out.insert(at, k.clone());
        }
        previous = Some(k);
    }
    out
}

fn merge_macros(base: &[ParamSpec], ours: &[ParamSpec], theirs: &[ParamSpec]) -> Vec<ParamSpec> {
    let keys = |s: &[ParamSpec]| s.iter().map(|m| m.key.clone()).collect::<Vec<_>>();
    let find = |s: &[ParamSpec], k: &str| s.iter().find(|m| m.key == k).cloned();
    ordered(&keys(base), &keys(ours), &keys(theirs))
        .into_iter()
        .filter_map(|k| match (find(base, &k), find(ours, &k), find(theirs, &k)) {
            (b, Some(o), Some(t)) => Some(ParamSpec {
                name: pick(b.as_ref().map(|m| &m.name), &o.name, &t.name),
                kind: pick(b.as_ref().map(|m| &m.kind), &o.kind, &t.kind),
                help: pick(b.as_ref().map(|m| &m.help), &o.help, &t.help),
                group: pick(b.as_ref().map(|m| &m.group), &o.group, &t.group),
                key: k,
            }),
            (_, o, t) => o.or(t),
        })
        .collect()
}

fn merged_edge(b: &Side<'_>, o: &Side<'_>, t: &Side<'_>, id: EdgeId) -> Option<Edge> {
    let get = |s: &Side<'_>| s.edges.get(&id).map(|(_, e)| (*e).clone());
    let (base, ours, theirs) = (get(b), get(o), get(t));
    let base = base.as_ref();
    let (o, t) = match (ours, theirs) {
        (Some(o), Some(t)) => (o, t),
        // Taken out on one side.
        _ if base.is_some() => return None,
        (o, t) => return o.or(t),
    };
    let keys: BTreeSet<&String> = o.values.keys().chain(t.values.keys()).collect();
    let values = keys
        .into_iter()
        .filter_map(|k| {
            let ours = o.values.get(k);
            let same = base.map(|b| b.values.get(k)) == Some(ours);
            let v = if same { t.values.get(k) } else { ours };
            v.map(|v| (k.clone(), v.clone()))
        })
        .collect();
    Some(Edge {
        id,
        source: pick(base.map(|e| &e.source), &o.source, &t.source),
        values,
        opacity: pick(base.map(|e| &e.opacity), &o.opacity, &t.opacity),
        blend: pick(base.map(|e| &e.blend), &o.blend, &t.blend),
        mask: pick(base.map(|e| &e.mask), &o.mask, &t.mask),
        enabled: pick(base.map(|e| &e.enabled), &o.enabled, &t.enabled),
        label: pick(base.map(|e| &e.label), &o.label, &t.label),
        home: pick(base.map(|e| &e.home), &o.home, &t.home),
        pos: pick(base.map(|e| &e.pos), &o.pos, &t.pos),
    })
}

/// A path at a share of its strength.
fn faded(e: &Edge, share: f64) -> Edge {
    let mut e = e.clone();
    e.opacity = match &e.opacity {
        Binding::Const(v) => Binding::num((v.as_f64().unwrap_or(1.0) * share).clamp(0.0, 1.0)),
        Binding::Link(l) if l.curve == Curve::Direct => {
            Binding::Link(Link { from: 0.0, to: share, curve: Curve::Linear, macro_key: l.macro_key.clone() })
        }
        Binding::Link(l) => Binding::Link(Link { from: l.from * share, to: l.to * share, ..l.clone() }),
    };
    e
}

/// The controls of one node before and after a change, and part of the way between them.
struct Ends<'a> {
    before: &'a [ParamSpec],
    after: &'a [ParamSpec],
    now: &'a [ParamSpec],
    t: f64,
}

impl Ends<'_> {
    fn edge(&self, old: &Edge, new: &Edge, settings: &[ParamSpec]) -> Edge {
        let mut e = new.clone();
        e.opacity = self.binding(&old.opacity, &new.opacity, &strength_spec(""));
        for s in settings {
            let (a, b) = (old.values.get(&s.key), new.values.get(&s.key));
            if a != b {
                let fallback = Binding::Const(s.default_value());
                e.values.insert(s.key.clone(), self.binding(a.unwrap_or(&fallback), b.unwrap_or(&fallback), s));
            }
        }
        if old.enabled != new.enabled && self.t < 1.0 {
            // Switched on or off: fade instead.
            e = faded(&e, if new.enabled { self.t } else { 1.0 - self.t });
            e.enabled = true;
        }
        if self.t < 0.5 {
            (e.blend, e.mask) = (old.blend, old.mask);
        }
        e
    }

    /// A setting on its way from one binding to another. What follows a control in the end follows
    /// it all along, over a range that passes through the value on the way.
    fn binding(&self, a: &Binding, b: &Binding, spec: &ParamSpec) -> Binding {
        if a == b {
            return b.clone();
        }
        let value = |x: &Binding, macros: &[ParamSpec]| x.eval(macros, &Params::defaults(macros)).unwrap_or_else(|| spec.default_value());
        let v = mix(&value(a, self.before), &value(b, self.after), self.t, spec);
        match b {
            Binding::Link(l) => project::rerange(l, self.now, &Params::defaults(self.now), spec, &v),
            Binding::Const(_) => Binding::Const(v),
        }
    }
}

/// The value `t` of the way from `a` to `b`, inside the setting's range. What cannot be halfway (a
/// choice, a switch) changes over in the middle.
fn mix(a: &Value, b: &Value, t: f64, spec: &ParamSpec) -> Value {
    let v = match (a, b) {
        (Value::Num(x), Value::Num(y)) => match &spec.kind {
            ParamKind::Number { scale: Scale::Log, .. } if *x > 0.0 && *y > 0.0 => Value::Num((x.ln() + (y.ln() - x.ln()) * t).exp()),
            _ => Value::Num(x + (y - x) * t),
        },
        (Value::Color(x), Value::Color(y)) => {
            let s = t as f32;
            Value::Color([0, 1, 2].map(|i| (x[i] + (y[i] - x[i]) * s).clamp(0.0, 1.0)))
        }
        _ if t < 0.5 => a.clone(),
        _ => b.clone(),
    };
    spec.coerce(&v).unwrap_or_else(|_| b.clone())
}

/// Makes a sound look of `nodes`: what nothing uses is dropped, and a setting that followed a
/// control that is gone keeps the value it had in the first of `sides` that has the control.
fn finish(nodes: Vec<Node>, sides: &[&Side<'_>]) -> Result<Vec<Node>> {
    let mut g = Graph::new();
    for n in nodes {
        g.raw_insert(n);
    }
    let ids: Vec<NodeId> = project::nodes(&g).map(|n| n.id.clone()).collect();
    for id in ids {
        let Some(mut n) = g.node(&id).cloned() else { continue };
        let macros = n.settings().to_vec();
        if let Some(inputs) = n.inputs_mut() {
            inputs.retain(|e| g.node(&e.source).is_some());
            for e in inputs {
                let settings = g.node(&e.source).map_or(&[][..], |s| s.settings());
                e.values.retain(|k, _| settings.iter().any(|s| &s.key == k));
                for s in settings {
                    if let Some(b) = e.values.get_mut(&s.key) {
                        repair(b, s, &macros, &id, sides);
                    }
                }
                repair(&mut e.opacity, &strength_spec(""), &macros, &id, sides);
            }
        }
        g.raw_insert(n);
    }
    project::tidy(&mut g);
    g.reseat_edge_counter();
    g.validate()?;
    if !project::exists(&g) {
        return Err(Error::Invalid("the look is gone".into()));
    }
    Ok(project::nodes(&g).cloned().collect())
}

fn repair(b: &mut Binding, spec: &ParamSpec, macros: &[ParamSpec], parent: &str, sides: &[&Side<'_>]) {
    let Binding::Link(l) = &*b else { return };
    if macros.iter().any(|m| m.key == l.macro_key && spec.can_follow(m)) {
        return;
    }
    let value = sides.iter().find_map(|s| {
        let specs = s.nodes.get(parent)?.settings();
        specs.iter().any(|m| m.key == l.macro_key).then(|| b.eval(specs, &Params::defaults(specs)))?
    });
    *b = Binding::Const(value.and_then(|v| spec.coerce(&v).ok()).unwrap_or_else(|| spec.default_value()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::project::LOOK;
    use crate::stock;

    fn opened(id: &str) -> Graph {
        let mut g = stock::graph().expect("stock");
        Command::LookOpen { id: id.into() }.apply(&mut g).expect("open");
        g
    }

    fn version(g: &Graph) -> Vec<Node> {
        project::nodes(g).cloned().collect()
    }

    fn with(g: &Graph, commands: &[Command]) -> Graph {
        let mut g = g.clone();
        for c in commands {
            c.apply(&mut g).expect("command");
        }
        g
    }

    fn blocks(g: &Graph) -> Vec<EdgeId> {
        g.node(LOOK).expect("look").inputs().iter().map(|e| e.id).collect()
    }

    fn restored(lib: &Graph, nodes: Vec<Node>) -> Graph {
        let mut g = lib.clone();
        project::restore(&mut g, nodes).expect("restore");
        g
    }

    fn add(source: &str) -> Command {
        Command::BlockAdd { source: source.into(), parent: LOOK.into(), index: None, pos: None }
    }

    fn strength(path: Vec<EdgeId>, x: f64) -> Command {
        Command::BlockValue { path, setting: None, value: Some(Value::Num(x)) }
    }

    fn number(g: &Graph, path: &[EdgeId]) -> f64 {
        project::value_at(g, path, None).and_then(|v| v.as_f64()).expect("strength")
    }

    #[test]
    fn two_changes_of_one_look_both_stay() {
        let g = opened("s.linxen_signature");
        let ids = blocks(&g);
        let ours = with(&g, &[strength(vec![ids[0]], 0.25), add("m.brighten")]);
        let theirs = with(&g, &[strength(vec![ids[1]], 0.5), add("m.newsprint")]);
        let m = restored(&g, merge(&version(&g), &version(&ours), &version(&theirs)).expect("merge"));
        assert!((number(&m, &[ids[0]]) - 0.25).abs() < 1e-6);
        assert!((number(&m, &[ids[1]]) - 0.5).abs() < 1e-6);
        let names: Vec<String> = m.node(LOOK).expect("look").inputs().iter().filter_map(|e| m.node(&e.source)).map(|n| n.name.clone()).collect();
        assert!(names.contains(&"Brighten".to_owned()) && names.contains(&"Newsprint Dots".to_owned()), "{names:?}");
        assert_eq!(names.len(), ids.len() + 2);
    }

    #[test]
    fn taking_one_change_back_keeps_what_came_after() {
        let g = opened("l.old_photograph");
        let ids = blocks(&g);
        let after = with(&g, &[add("m.newsprint"), strength(vec![ids[0]], 0.3)]);
        let now = with(&after, &[add("m.brighten")]);
        let undone = restored(&g, merge(&version(&after), &version(&now), &version(&g)).expect("merge"));
        let look = undone.node(LOOK).expect("look");
        assert_eq!(look.inputs().len(), ids.len() + 1, "the added block is gone and the later one stays");
        assert_eq!(project::value_at(&undone, &[ids[0]], None), project::value_at(&g, &[ids[0]], None));
        let last = look.inputs().last().and_then(|e| undone.node(&e.source)).map(|n| n.name.clone());
        assert_eq!(last.as_deref(), Some("Brighten"));
    }

    #[test]
    fn nothing_changed_on_one_side_gives_the_other() {
        let g = opened("s.linxen_signature");
        let ids = blocks(&g);
        let theirs = with(
            &g,
            &[
                Command::BlockMove { parent: LOOK.into(), edge: ids[0], to: LOOK.into(), index: Some(ids.len() - 1) },
                Command::BlockRemove { parent: LOOK.into(), edge: ids[1] },
                add("c.tungsten_800"),
            ],
        );
        assert_eq!(merge(&version(&g), &version(&g), &version(&theirs)).expect("merge"), version(&theirs));
        assert_eq!(merge(&version(&g), &version(&theirs), &version(&g)).expect("merge"), version(&theirs));
        assert_eq!(merge(&version(&theirs), &version(&theirs), &version(&g)).expect("merge"), version(&g));
    }

    #[test]
    fn a_control_removed_on_one_side_leaves_a_plain_value() {
        let g = opened("l.old_photograph");
        let key = g.node(LOOK).expect("look").settings()[0].key.clone();
        let ours = with(&g, &[Command::ControlRemove { key: key.clone() }]);
        let theirs =
            with(&g, &[Command::BlockValue { path: vec![], setting: Some(key.clone()), value: Some(Value::Num(0.9)) }, add("m.brighten")]);
        let m = restored(&g, merge(&version(&g), &version(&ours), &version(&theirs)).expect("merge"));
        assert!(!m.node(LOOK).expect("look").settings().iter().any(|s| s.key == key));
        m.validate().expect("valid");
    }

    #[test]
    fn a_change_has_an_amount() {
        let g = opened("l.old_photograph");
        let ids = blocks(&g);
        let after = with(
            &g,
            &[strength(vec![ids[0]], 0.2), add("m.newsprint"), Command::BlockRemove { parent: LOOK.into(), edge: ids[1] }],
        );
        let (a, b) = (version(&g), version(&after));
        let start = number(&g, &[ids[0]]);
        let half = restored(&g, between(&a, &b, 0.5).expect("between"));
        let mid = number(&half, &[ids[0]]);
        assert!((mid - f64::midpoint(start, 0.2)).abs() < 1e-5, "{mid}");
        assert_eq!(half.node(LOOK).expect("look").inputs().len(), ids.len() + 1, "one block fades out while the other fades in");
        let new = half.node(LOOK).expect("look").inputs().last().expect("new").id;
        assert!((number(&half, &[new]) - 0.5).abs() < 1e-6);
        assert_eq!(between(&a, &b, 0.0).expect("none"), a);
        assert_eq!(between(&a, &b, 1.0).expect("all"), b);
        let pushed = number(&restored(&g, between(&a, &b, 1.1).expect("more")), &[ids[0]]);
        assert!(pushed < 0.2, "beyond the change it goes on the same way ({pushed})");
    }
}
