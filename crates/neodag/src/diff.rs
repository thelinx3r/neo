//! What changed between two versions of a look, block by block, in the order people see them.

use std::collections::{BTreeMap, BTreeSet};

use crate::graph::{Binding, BlendMode, Edge, EdgeId, Graph, Mask, Mode, Node, NodeId};
use crate::param::{ParamKind, ParamSpec, Unit, Value};
use crate::project::{self, LOOK, LOOSE, VIA};

/// One change to one block (or, with an empty path, to the look itself).
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// Where the block is in the later version (in the earlier one if it was taken out).
    pub path: Vec<EdgeId>,
    /// The block's name.
    pub block: String,
    pub what: What,
}

/// How a block changed.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Added,
    Removed,
    Moved,
    /// Swapped for another effect; the name it had.
    Swapped(String),
    /// The name it had.
    Renamed(String),
    /// Switched on or off.
    Switched(bool),
    Blend(BlendMode, BlendMode),
    /// Applies to another part of the picture.
    Area(Option<Mask>, Option<Mask>),
    /// How a group combines its blocks.
    Combined(Mode),
    /// A setting, a strength or a control moved.
    Value(Box<ValueChange>),
    ControlAdded(String),
    ControlRemoved(String),
}

/// A value that moved.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueChange {
    /// `None`: the strength.
    pub setting: Option<String>,
    pub spec: ParamSpec,
    pub from: Value,
    pub to: Value,
}

/// Every difference between two versions of the look, `before` and `after`. What only follows
/// from another change (the settings a control moves) is not repeated.
pub fn differences(before: &Graph, after: &Graph) -> Vec<Difference> {
    let old = index(before);
    let new = index(after);
    let mut out = Vec::new();
    look_changes(before, after, &mut out);
    let mut skip: Vec<Vec<EdgeId>> = Vec::new();
    let moved = moved(before, after, &old, &new);
    for path in project::places(after, LOOK) {
        if skip.iter().any(|s| path.starts_with(s)) {
            continue;
        }
        let Some(now) = project::locate_in(after, LOOK, &path) else { continue };
        // An effect wrapped in one block goes by the block's name.
        let outer = (path.len() > 1).then(|| project::locate_in(after, LOOK, &path[..path.len() - 1])).flatten();
        let wrapped = outer.as_ref().is_some_and(|o| project::is_single(after, o.node));
        let block = outer.as_ref().filter(|_| wrapped).map_or_else(|| now.name(), |o| project::block_name(o.edge, o.node)).to_owned();
        let mut push = |what| out.push(Difference { path: path.clone(), block: block.clone(), what });
        let Some(was) = old.get(&now.edge.id).and_then(|p| project::locate(before, p)) else {
            push(What::Added);
            skip.push(path);
            continue;
        };
        if was.node.id != now.node.id && was.node.based_on != now.node.based_on {
            push(What::Swapped(was.name().to_owned()));
            skip.push(path);
            continue;
        }
        if old.get(&now.edge.id).and_then(|p| p.first()).is_some_and(|e| before.edge(LOOSE, *e).is_some()) {
            push(What::Added);
        } else if moved.contains(&now.edge.id) {
            push(What::Moved);
        }
        if was.name() != now.name() {
            push(What::Renamed(was.name().to_owned()));
        }
        if was.edge.enabled != now.edge.enabled {
            push(What::Switched(now.edge.enabled));
        }
        if was.edge.blend != now.edge.blend {
            push(What::Blend(was.edge.blend, now.edge.blend));
        }
        if was.edge.mask != now.edge.mask {
            push(What::Area(was.edge.mask, now.edge.mask));
        }
        if was.node.mode() != now.node.mode() {
            push(What::Combined(now.node.mode()));
        }
        let mut value = |setting: Option<String>, spec: ParamSpec, from: Option<Value>, to: Option<Value>| {
            if let (Some(from), Some(to)) = (from, to)
                && !close(&from, &to, &spec)
            {
                push(What::Value(Box::new(ValueChange { setting, spec, from, to })));
            }
        };
        if was.edge.opacity != now.edge.opacity {
            let show = |x: f32| Some(Value::Num(f64::from(x)));
            value(None, crate::controls::strength_spec(""), show(was.strength), show(now.strength));
        }
        for s in now.node.settings().iter().filter(|s| !s.key.starts_with(VIA)) {
            if binding(was.edge, &s.key) != binding(now.edge, &s.key) {
                value(Some(s.key.clone()), s.clone(), was.values.0.get(&s.key).cloned(), now.values.0.get(&s.key).cloned());
            }
        }
    }
    for path in project::places(before, LOOK) {
        let Some(id) = path.last() else { continue };
        if skip.iter().any(|s| path.starts_with(s)) || new.contains_key(id) {
            continue;
        }
        if let Some(p) = project::locate_in(before, LOOK, &path) {
            out.push(Difference { block: p.name().to_owned(), path: path.clone(), what: What::Removed });
        }
        skip.push(path);
    }
    out
}

fn look_changes(before: &Graph, after: &Graph, out: &mut Vec<Difference>) {
    let (Some(old), Some(new)) = (before.node(LOOK), after.node(LOOK)) else { return };
    let mut push = |what| out.push(Difference { path: Vec::new(), block: new.name.clone(), what });
    if old.name != new.name {
        push(What::Renamed(old.name.clone()));
    }
    if old.mode() != new.mode() {
        push(What::Combined(new.mode()));
    }
    for m in new.settings() {
        match old.settings().iter().find(|x| x.key == m.key) {
            Some(was) if !close(&was.default_value(), &m.default_value(), m) => {
                push(What::Value(Box::new(ValueChange {
                    setting: Some(m.key.clone()),
                    spec: m.clone(),
                    from: was.default_value(),
                    to: m.default_value(),
                })));
            }
            Some(_) => {}
            None => push(What::ControlAdded(m.name.clone())),
        }
    }
    for m in old.settings() {
        if !new.settings().iter().any(|x| x.key == m.key) {
            push(What::ControlRemoved(m.name.clone()));
        }
    }
    let overall = |g| project::value_at(g, &[], None);
    if let (Some(from), Some(to)) = (overall(before), overall(after)) {
        let spec = crate::controls::strength_spec("");
        if !close(&from, &to, &spec) {
            push(What::Value(Box::new(ValueChange { setting: None, spec, from, to })));
        }
    }
}

fn index(g: &Graph) -> BTreeMap<EdgeId, Vec<EdgeId>> {
    let mut out = BTreeMap::new();
    for root in [LOOK, LOOSE] {
        for p in project::places(g, root) {
            if let Some(id) = p.last() {
                out.entry(*id).or_insert(p);
            }
        }
    }
    out
}

fn binding<'a>(e: &'a Edge, key: &str) -> Option<&'a Binding> {
    e.values.get(key)
}

/// The blocks that changed places: the fewest that explain the new order.
fn moved(before: &Graph, after: &Graph, old: &BTreeMap<EdgeId, Vec<EdgeId>>, new: &BTreeMap<EdgeId, Vec<EdgeId>>) -> BTreeSet<EdgeId> {
    let mut out: BTreeSet<EdgeId> = BTreeSet::new();
    let outside = |p: &[EdgeId]| p[..p.len().saturating_sub(1)].last().copied();
    for (id, p) in new {
        if let Some(q) = old.get(id)
            && outside(p) != outside(q)
        {
            out.insert(*id);
        }
    }
    let ids: BTreeSet<&NodeId> = project::nodes(after).map(|n: &Node| &n.id).collect();
    for id in ids {
        let order = |g: &Graph| g.node(id).map(|n| n.inputs().iter().map(|e| e.id).collect::<Vec<_>>()).unwrap_or_default();
        let (a, b) = (order(before), order(after));
        let a: Vec<EdgeId> = a.into_iter().filter(|e| b.contains(e)).collect();
        let b: Vec<EdgeId> = b.into_iter().filter(|e| a.contains(e)).collect();
        if a != b {
            let stay = common(&a, &b);
            out.extend(b.into_iter().filter(|e| !stay.contains(e)));
        }
    }
    out
}

/// A longest common subsequence.
fn common(a: &[EdgeId], b: &[EdgeId]) -> Vec<EdgeId> {
    let mut len = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            len[i][j] = if a[i] == b[j] { len[i + 1][j + 1] + 1 } else { len[i + 1][j].max(len[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push(a[i]);
            (i, j) = (i + 1, j + 1);
        } else if len[i + 1][j] >= len[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Too close to tell apart (values pass through 32-bit numbers on the way).
fn close(a: &Value, b: &Value, spec: &ParamSpec) -> bool {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => {
            let span = spec.range().map_or(1.0, |(lo, hi)| (hi - lo).abs().max(1e-9));
            (x - y).abs() / span < 1e-4
        }
        _ => a == b,
    }
}

impl ParamSpec {
    /// A value of this setting as people read it: `60%`, `12 px`, `on`, `#ff8800`.
    pub fn show(&self, v: &Value) -> String {
        match v {
            Value::Bool(b) => if *b { "on" } else { "off" }.to_owned(),
            Value::Text(t) => t.replace(['_', '-'], " "),
            Value::Color(c) => {
                let [r, g, b] = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
                format!("#{r:02x}{g:02x}{b:02x}")
            }
            Value::Num(x) => {
                let unit = self.unit_of();
                let share = unit == Unit::Percent
                    || (unit == Unit::None && self.range() == Some((0.0, 1.0)) && matches!(self.kind, ParamKind::Number { .. }));
                if share {
                    return format!("{}%", (x * 100.0).round() + 0.0);
                }
                let span = self.range().map_or(1.0, |(lo, hi)| hi - lo);
                let places = if matches!(self.kind, ParamKind::Int { .. }) || span >= 100.0 {
                    0
                } else if span >= 10.0 {
                    1
                } else {
                    2
                };
                let mut text = format!("{x:.places$}");
                if text.contains('.') {
                    text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
                }
                if text == "-0" {
                    "0".clone_into(&mut text);
                }
                format!("{text}{}", unit.suffix())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::stock;

    fn opened(id: &str) -> Graph {
        let mut g = stock::graph().expect("stock");
        Command::LookOpen { id: id.into() }.apply(&mut g).expect("open");
        g
    }

    fn after(g: &Graph, commands: &[Command]) -> Vec<Difference> {
        let mut next = g.clone();
        for c in commands {
            c.apply(&mut next).expect("command");
        }
        differences(g, &next)
    }

    #[test]
    fn a_change_is_told_once_and_by_name() {
        let g = opened("l.old_photograph");
        let ids: Vec<EdgeId> = g.node(LOOK).expect("look").inputs().iter().map(|e| e.id).collect();
        assert_eq!(differences(&g, &g), Vec::new());
        let d = after(&g, &[Command::BlockValue { path: vec![], setting: Some("damage".into()), value: Some(Value::Num(0.9)) }]);
        assert_eq!(d.len(), 1, "only the control itself, not the two settings it moves: {d:?}");
        let d = after(&g, &[Command::BlockRemove { parent: LOOK.into(), edge: ids[1] }]);
        assert_eq!(d.iter().map(|d| (d.block.as_str(), &d.what)).collect::<Vec<_>>(), vec![("Scratched Reel", &What::Removed)]);
        let d = after(&g, &[Command::BlockMove { parent: LOOK.into(), edge: ids[0], to: LOOK.into(), index: Some(ids.len() - 1) }]);
        assert_eq!(d.iter().filter(|d| d.what == What::Moved).count(), 1, "one block moved, the others only made room: {d:?}");
        let d = after(&g, &[Command::BlockReplace { parent: LOOK.into(), edge: ids[0], source: "c.tungsten_800".into() }]);
        assert!(d.iter().any(|d| d.block == "Tungsten 800" && matches!(d.what, What::Swapped(_))), "{d:?}");
        assert_eq!(d.len(), 1, "what is inside the new block is not listed: {d:?}");
    }

    #[test]
    fn values_read_well() {
        assert_eq!(ParamSpec::number("a", "A", 0.0, 1.0, 0.0).show(&Value::Num(0.254)), "25%");
        assert_eq!(ParamSpec::number("a", "A", -100.0, 100.0, 0.0).unit(Unit::Degrees).show(&Value::Num(-0.2)), "0°");
        assert_eq!(ParamSpec::number("a", "A", 0.0, 20.0, 0.0).unit(Unit::Px).show(&Value::Num(2.5)), "2.5 px");
        assert_eq!(ParamSpec::color("a", "A", [0.0; 3]).show(&Value::Color([1.0, 0.5, 0.0])), "#ff8000");
    }
}
