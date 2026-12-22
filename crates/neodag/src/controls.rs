//! Controls: the macros of the look being worked on, the few dials that reach its many settings.
//!
//! A control moves settings anywhere in the look, however deep. A setting inside a block inside a
//! block is reached through *hand-on* macros on the blocks in between ([`crate::project::VIA`]),
//! which pass the control's value down unchanged, so a control is exact and the graph stays an
//! ordinary NeoDAG that renders, saves and exports like any other.
//!
//! [`enrich`] gives a freshly opened look a full set of controls: the ones its author designed,
//! then its major blocks, their main settings and its colours. Each new control starts where the
//! setting already is, so the picture does not change.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::error::{Error, Result};
use crate::graph::{Binding, BlendMode, Curve, EdgeId, Graph, Link, Node, NodeId, resolve};
use crate::param::{ParamKind, ParamSpec, Params, Value, valid_key};
use crate::project::{self, LOOK, VIA, compose, locate, place_of};
use crate::words;

/// The group of the controls that set how much of a block shows, or its main amount.
pub const BLOCKS: &str = "Blocks";
/// The group of controls that reach further inside.
pub const DETAIL: &str = "Detail";
/// The group of colours.
pub const COLOURS: &str = "Colours";

/// How many controls an opened look aims for, its colours aside.
const ENOUGH: usize = 9;
/// Fewer than this and settings its author left alone get controls too.
const FEW: usize = 6;
const MAX_COLOURS: usize = 4;

/// The specification of a strength (a path's opacity).
pub fn strength_spec(name: &str) -> ParamSpec {
    ParamSpec::number("strength", if name.is_empty() { "Strength" } else { name }, 0.0, 1.0, 1.0).help("How much of it shows")
}

/// One setting a control moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub path: Vec<EdgeId>,
    /// `None`: the block's strength.
    pub setting: Option<String>,
    /// How the setting follows: from one value to another along a curve, or directly.
    pub link: Link,
}

/// A setting worth a control.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub path: Vec<EdgeId>,
    pub setting: Option<String>,
    pub name: String,
    pub group: &'static str,
}

fn binding<'a>(e: &'a crate::graph::Edge, setting: Option<&str>) -> Option<&'a Binding> {
    match setting {
        None => Some(&e.opacity),
        Some(k) => e.values.get(k),
    }
}

/// The control the setting at `path` follows, and how, seen from the control: the links on the
/// way joined into one. `None` when it has a value of its own.
pub fn trace(g: &Graph, path: &[EdgeId], setting: Option<&str>) -> Option<Link> {
    let p = locate(g, path)?;
    let Binding::Link(l) = binding(p.edge, setting)? else { return None };
    if p.parent.id == LOOK {
        return Some(l.clone());
    }
    let outer = trace(g, &path[..path.len() - 1], Some(&l.macro_key))?;
    Some(compose(l, &outer, p.parent.settings()))
}

/// The settings the control `key` moves.
pub fn targets(g: &Graph, key: &str) -> Vec<Target> {
    fn walk(g: &Graph, node: &Node, path: &mut Vec<EdgeId>, key: &str, outer: Option<&Link>, out: &mut Vec<Target>) {
        for e in node.inputs() {
            let bound = e.values.iter().map(|(k, b)| (Some(k.as_str()), b)).chain(std::iter::once((None, &e.opacity)));
            for (setting, b) in bound {
                let Binding::Link(l) = b else { continue };
                if l.macro_key != key || out.len() > 200 {
                    continue;
                }
                let link = outer.map_or_else(|| l.clone(), |o| compose(l, o, node.settings()));
                path.push(e.id);
                match (setting, g.node(&e.source)) {
                    // A hand-on macro is only the way to the settings that follow it.
                    (Some(k), Some(child)) if k.starts_with(VIA) => walk(g, child, path, k, Some(&link), out),
                    _ => out.push(Target { path: path.clone(), setting: setting.map(str::to_owned), link }),
                }
                path.pop();
            }
        }
    }
    let mut out = Vec::new();
    if let Some(look) = g.node(LOOK) {
        walk(g, look, &mut Vec::new(), key, None, &mut out);
    }
    out
}

/// A macro key for a control called `name`, unused on the look.
fn fresh_key(macros: &[ParamSpec], name: &str) -> String {
    let mut stem = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            stem.push(c.to_ascii_lowercase());
        } else if !stem.is_empty() && !stem.ends_with('_') {
            stem.push('_');
        }
    }
    let mut stem: String = stem.trim_end_matches('_').chars().take(40).collect();
    if !valid_key(&stem) || stem.starts_with(VIA) {
        stem = format!("c_{stem}").trim_end_matches('_').to_owned();
    }
    if !macros.iter().any(|m| m.key == stem) {
        return stem;
    }
    (2..).map(|i| format!("{stem}_{i}")).find(|k| !macros.iter().any(|m| &m.key == k)).unwrap_or(stem)
}

fn add_macro(g: &mut Graph, id: &str, spec: ParamSpec) -> Result<()> {
    let n = g.node_mut(id).ok_or_else(|| Error::NoNode(id.to_owned()))?;
    n.macros_mut().ok_or_else(|| Error::Invalid(format!("{id} has no controls")))?.push(spec);
    Ok(())
}

/// Makes the setting at `path` follow `link`, which names a macro of the look: through a hand-on
/// macro on every block in between.
pub fn thread(g: &mut Graph, path: &[EdgeId], setting: Option<&str>, link: Binding) -> Result<()> {
    let mut setting = setting.map(str::to_owned);
    for depth in (0..path.len()).rev() {
        let here = &path[..=depth];
        let p = locate(g, here).ok_or(Error::NoEdge(path[depth]))?;
        let (parent, edge) = (p.parent.id.clone(), p.edge.id);
        let next = if depth == 0 {
            link.clone()
        } else {
            let spec = project::setting_spec(g, here, setting.as_deref())
                .ok_or_else(|| Error::NoSetting { node: p.node.id.clone(), key: setting.clone().unwrap_or_default() })?;
            let value = project::value_at(g, here, setting.as_deref()).unwrap_or_else(|| spec.default_value());
            let key = (0..)
                .map(|i| format!("{VIA}{i}"))
                .find(|k| !g.node(&parent).is_some_and(|n| n.settings().iter().any(|m| &m.key == k)))
                .unwrap_or_default();
            let mut m = spec.with_default(&value);
            m.key.clone_from(&key);
            add_macro(g, &parent, m)?;
            Binding::Link(Link::direct(&key))
        };
        let slot = setting.clone();
        g.update_edge(&parent, edge, |e| match &slot {
            None => e.opacity = next.clone(),
            Some(k) => {
                e.values.insert(k.clone(), next.clone());
            }
        })?;
        if let Binding::Link(l) = &next {
            setting = Some(l.macro_key.clone());
        }
    }
    Ok(())
}

/// Gives the setting at `path` a control of its own, starting at the value it has. When it
/// already follows something, that gets the control (or already is one). Returns the control's
/// key.
pub fn expose(g: &mut Graph, path: &[EdgeId], setting: Option<&str>, name: &str, group: &str) -> Result<String> {
    if path.is_empty() {
        return setting.map(str::to_owned).ok_or_else(|| Error::Invalid("the overall strength is always there".into()));
    }
    let p = locate(g, path).ok_or(Error::NoEdge(path.last().copied().unwrap_or(0)))?;
    if project::root_of(g, path) != LOOK {
        return Err(Error::Invalid("connect the block to the look first".into()));
    }
    if let Some(Binding::Link(l)) = binding(p.edge, setting) {
        let key = l.macro_key.clone();
        return if path.len() == 1 { Ok(key) } else { expose(g, &path[..path.len() - 1], Some(&key), name, group) };
    }
    let spec = project::setting_spec(g, path, setting)
        .ok_or_else(|| Error::NoSetting { node: p.node.id.clone(), key: setting.unwrap_or_default().to_owned() })?;
    let value = project::value_at(g, path, setting).unwrap_or_else(|| spec.default_value());
    let macros = g.node(LOOK).map(|n| n.settings().to_vec()).unwrap_or_default();
    let mut m = spec.with_default(&value).in_group(group);
    m.key = fresh_key(&macros, name);
    name.trim().clone_into(&mut m.name);
    let key = m.key.clone();
    add_macro(g, LOOK, m)?;
    thread(g, path, setting, Binding::Link(Link::direct(&key)))?;
    Ok(key)
}

/// Adds a control that moves nothing yet (see [`thread`]), under a key made from its name. Returns
/// the key.
pub fn create(g: &mut Graph, mut spec: ParamSpec) -> Result<String> {
    let macros = look_macros(g);
    spec.key = fresh_key(&macros, &spec.name);
    let key = spec.key.clone();
    add_macro(g, LOOK, spec)?;
    Ok(key)
}

/// Makes the setting at `path` follow the existing control `key` too, over a range that passes
/// through the value it has now.
pub fn attach(g: &mut Graph, key: &str, path: &[EdgeId], setting: Option<&str>) -> Result<()> {
    let look = g.node(LOOK).ok_or_else(|| Error::NoNode(LOOK.to_owned()))?;
    let m = look.settings().iter().find(|m| m.key == key).cloned().ok_or_else(|| Error::NoMacro(key.to_owned()))?;
    let spec = project::setting_spec(g, path, setting).ok_or(Error::NoEdge(path.last().copied().unwrap_or(0)))?;
    if path.is_empty() || project::root_of(g, path) != LOOK {
        return Err(Error::Invalid("connect the block to the look first".into()));
    }
    if !spec.can_follow(&m) {
        return Err(Error::Invalid(format!("{} and {} are different kinds of setting", m.name, spec.name)));
    }
    detach(g, path, setting)?;
    let value = project::value_at(g, path, setting).unwrap_or_else(|| spec.default_value());
    let link = match spec.range() {
        Some((from, to)) => {
            let wide = Link { macro_key: key.to_owned(), from, to, curve: Curve::Linear };
            let macros = look_macros(g);
            project::rerange(&wide, &macros, &Params::defaults(&macros), &spec, &value)
        }
        None => Binding::Link(Link::direct(key)),
    };
    thread(g, path, setting, link)
}

fn look_macros(g: &Graph) -> Vec<ParamSpec> {
    g.node(LOOK).map(|n| n.settings().to_vec()).unwrap_or_default()
}

/// Gives the setting at `path` a value of its own again: the one it has now.
pub fn detach(g: &mut Graph, path: &[EdgeId], setting: Option<&str>) -> Result<()> {
    let p = locate(g, path).ok_or(Error::NoEdge(path.last().copied().unwrap_or(0)))?;
    if !matches!(binding(p.edge, setting), Some(Binding::Link(_))) {
        return Ok(());
    }
    let value = project::value_at(g, path, setting).unwrap_or(Value::Num(0.0));
    let (parent, edge) = (p.parent.id.clone(), p.edge.id);
    g.update_edge(&parent, edge, |e| match setting {
        None => e.opacity = Binding::Const(value.clone()),
        Some(k) => {
            e.values.insert(k.to_owned(), Binding::Const(value.clone()));
        }
    })?;
    project::tidy(g);
    Ok(())
}

/// Changes how far a control moves a setting: from `from` at its lowest to `to` at its highest.
pub fn set_range(g: &mut Graph, path: &[EdgeId], setting: Option<&str>, from: f64, to: f64, curve: Curve) -> Result<()> {
    let link = trace(g, path, setting).ok_or_else(|| Error::Invalid("that setting follows no control".into()))?;
    let spec = project::setting_spec(g, path, setting).ok_or(Error::NoEdge(path.last().copied().unwrap_or(0)))?;
    let (lo, hi) = spec.range().ok_or_else(|| Error::Invalid(format!("{} has no range", spec.name)))?;
    detach(g, path, setting)?;
    let link = Link { from: from.clamp(lo, hi), to: to.clamp(lo, hi), curve, ..link };
    thread(g, path, setting, Binding::Link(link))
}

/// Removes a control; what followed it keeps its value.
pub fn remove(g: &mut Graph, key: &str) -> Result<()> {
    let mut macros = look_macros(g);
    let before = macros.len();
    macros.retain(|m| m.key != key);
    if macros.len() == before {
        return Err(Error::NoMacro(key.to_owned()));
    }
    g.set_macros(LOOK, macros)?;
    // Hand-on macros now carry a fixed value: hand it to the settings themselves.
    settle(g);
    project::tidy(g);
    Ok(())
}

/// Hand-on macros that no longer follow a control give their value to what follows them.
fn settle(g: &mut Graph) {
    for path in project::places(g, LOOK) {
        let Some(p) = locate(g, &path) else { continue };
        if path.len() < 2 {
            continue;
        }
        let stuck: Vec<Option<String>> = p
            .edge
            .values
            .iter()
            .map(|(k, b)| (Some(k.clone()), b))
            .chain(std::iter::once((None, &p.edge.opacity)))
            .filter(|(_, b)| matches!(b, Binding::Link(l) if l.macro_key.starts_with(VIA)))
            .map(|(k, _)| k)
            .collect();
        for s in stuck {
            if trace(g, &path, s.as_deref()).is_none() {
                let _ = detach(g, &path, s.as_deref());
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Ready-made controls

/// Whether a macro only says "how much" (its block's name says of what).
fn is_amount(m: &ParamSpec) -> bool {
    matches!(m.name.to_ascii_lowercase().as_str(), "amount" | "strength" | "intensity" | "opacity")
}

/// What a control of how much there is of a block is called.
fn how_much(p: &project::Place<'_>, block: &str) -> String {
    let own = p.edge.label.as_ref().is_some_and(|l| !l.trim().is_empty());
    words::amount(&p.node.id, p.edge).filter(|_| !own).unwrap_or(block).to_owned()
}

/// What a control of a basic tool's setting is called: in plain words where there are any, and by
/// the name someone gave the block when they did.
fn called(p: &project::Place<'_>, block: &str, s: &ParamSpec) -> String {
    let own = p.edge.label.as_ref().is_some_and(|l| !l.trim().is_empty());
    let plain = if own { None } else { words::control(&p.node.id, &s.key, p.edge) };
    plain.unwrap_or_else(|| if is_amount(s) { how_much(p, block) } else { joined(block, &s.name) })
}

/// "Stripes" and "Period" make "Stripes period"; "Compression Rot" already says "Rot", and
/// "Painter's Colours" are about colour.
fn joined(block: &str, setting: &str) -> String {
    let what = setting.to_lowercase();
    if block.to_lowercase().split_whitespace().any(|w| w == what || w.strip_suffix('s') == Some(&what)) {
        block.to_owned()
    } else {
        format!("{block} {what}")
    }
}

struct Finder<'a> {
    g: &'a Graph,
    names: BTreeSet<String>,
    out: Vec<Suggestion>,
}

impl Finder<'_> {
    fn offer(&mut self, path: &[EdgeId], setting: Option<&str>, name: String, group: &'static str) {
        if self.names.insert(name.to_lowercase()) {
            self.out.push(Suggestion { path: path.to_vec(), setting: setting.map(str::to_owned), name, group });
        }
    }

    /// The controls one block deserves, most telling first.
    fn block(&mut self, path: &[EdgeId], group: &'static str) {
        let Some(p) = locate(self.g, path) else { return };
        if !p.edge.enabled {
            return;
        }
        let name = p.name().to_owned();
        let before = self.out.len();
        let fixed = !matches!(p.edge.opacity, Binding::Link(_));
        if fixed && (p.edge.blend != BlendMode::Normal || p.strength < 0.995) {
            self.offer(path, None, how_much(&p, &name), group);
        }
        let numbers: Vec<ParamSpec> = p.node.settings().iter().filter(|s| s.is_linkable() && s.key != "seed").cloned().collect();
        let followed = |k: &str| matches!(p.edge.values.get(k), Some(Binding::Link(_)));
        if p.node.is_genesis() {
            // The settings the author chose a value for are the ones that make the effect.
            let chosen = numbers.iter().filter(|s| p.edge.values.contains_key(&s.key) && !followed(&s.key)).take(2);
            for s in chosen {
                self.offer(path, Some(&s.key), called(&p, &name, s), group);
            }
        } else {
            for m in numbers.iter().filter(|m| !m.key.starts_with(VIA) && !followed(&m.key)) {
                let label = if is_amount(m) {
                    name.clone()
                } else if self.names.contains(&m.name.to_lowercase())
                    || ["Size", "Turn", "Angle", "Distance", "Length"].contains(&m.name.as_str())
                {
                    joined(&name, &m.name)
                } else {
                    m.name.clone()
                };
                self.offer(path, Some(&m.key), label, group);
            }
        }
        let own_dials = p.node.settings().iter().any(|m| m.is_linkable() && followed(&m.key));
        if self.out.len() == before && fixed && !own_dials {
            self.offer(path, None, how_much(&p, &name), group);
        }
    }
}

impl Finder<'_> {
    /// Tops the list up to `count` with settings that are at their defaults, outermost first.
    fn fill(&mut self, count: usize) {
        let mut all = project::places(self.g, LOOK);
        all.sort_by_key(Vec::len);
        for path in all {
            let Some(p) = locate(self.g, &path) else { continue };
            if !p.node.is_genesis() || !p.edge.enabled || p.strength <= 0.0 {
                continue;
            }
            // A wrapped effect goes by the name people see.
            let outer = (path.len() > 1).then(|| locate(self.g, &path[..path.len() - 1])).flatten();
            let name = match &outer {
                Some(o) if project::is_single(self.g, o.node) => o.name(),
                _ => p.name(),
            };
            let taken = |k: &str| {
                !matches!(p.edge.values.get(k), None | Some(Binding::Const(_)))
                    || self.out.iter().any(|s| s.path == path && s.setting.as_deref() == Some(k))
            };
            let more: Vec<ParamSpec> =
                p.node.settings().iter().filter(|s| s.is_linkable() && s.key != "seed" && !taken(&s.key)).take(2).cloned().collect();
            for s in more {
                if self.out.len() >= count {
                    return;
                }
                let label = called(&p, name, &s);
                self.offer(&path, Some(&s.key), label, DETAIL);
            }
        }
    }
}

/// The settings of the open look that deserve a control beyond the ones it has.
pub fn suggest(g: &Graph) -> Vec<Suggestion> {
    let Some(look) = g.node(LOOK) else { return Vec::new() };
    let designed = look.settings().len();
    let mut f = Finder { g, names: look.settings().iter().map(|m| m.name.to_lowercase()).collect(), out: Vec::new() };
    let mut level: Vec<Vec<EdgeId>> = look.inputs().iter().map(|e| vec![e.id]).collect();
    let mut depth = 0;
    while !level.is_empty() && depth < 4 && designed + f.out.len() < ENOUGH {
        // One block of each parent in turn, so every part of the look gets its share.
        let mut turns: BTreeMap<EdgeId, VecDeque<Vec<EdgeId>>> = BTreeMap::new();
        let mut order = Vec::new();
        for p in &level {
            if !turns.contains_key(&p[0]) {
                order.push(p[0]);
            }
            turns.entry(p[0]).or_default().push_back(p.clone());
        }
        while designed + f.out.len() < ENOUGH && turns.values().any(|q| !q.is_empty()) {
            for id in &order {
                if let Some(p) = turns.get_mut(id).and_then(VecDeque::pop_front)
                    && designed + f.out.len() < ENOUGH
                {
                    f.block(&p, if depth == 0 { BLOCKS } else { DETAIL });
                }
            }
        }
        level = level
            .iter()
            .flat_map(|p| {
                let inner = locate(g, p).filter(|x| x.edge.enabled && !project::is_single(g, x.node)).map(|x| x.node.inputs().to_vec());
                inner.unwrap_or_default().into_iter().map(|e| [p.as_slice(), &[e.id]].concat()).collect::<Vec<_>>()
            })
            .collect();
        depth += 1;
    }
    f.out.truncate(ENOUGH.saturating_sub(designed));
    if designed + f.out.len() < FEW {
        f.fill(FEW - designed);
    }
    f.out.sort_by_key(|s| s.group == DETAIL);
    let colours = colours(g, &mut f.names);
    f.out.extend(colours);
    f.out
}

/// The look's telling colours: those its author chose, outermost blocks first.
fn colours(g: &Graph, names: &mut BTreeSet<String>) -> Vec<Suggestion> {
    let mut all = project::places(g, LOOK);
    all.sort_by_key(Vec::len);
    let mut out = Vec::new();
    for path in all {
        let Some(p) = locate(g, &path) else { continue };
        if !p.node.is_genesis() || !p.edge.enabled || p.strength <= 0.0 {
            continue;
        }
        // The block people know: the group around a wrapped effect carries the better name.
        let block = match path.len() {
            1 => p.name().to_owned(),
            n => locate(g, &path[..n - 1]).map(|x| x.name().to_owned()).unwrap_or_default(),
        };
        for s in p.node.settings() {
            if out.len() >= MAX_COLOURS {
                return out;
            }
            let own = matches!(p.edge.values.get(&s.key), Some(Binding::Const(_)));
            if !matches!(s.kind, ParamKind::Color { .. }) || !own {
                continue;
            }
            let what = s.name.to_lowercase().replace(" color", "").replace(" colour", "");
            let plain = if path.len() == 1 && p.edge.label.is_some() { None } else { words::control(&p.node.id, &s.key, p.edge) };
            let name = plain.unwrap_or_else(|| if what == "color" || what == "colour" { block.clone() } else { format!("{block} {what}") });
            if names.insert(name.to_lowercase()) {
                out.push(Suggestion { path: path.clone(), setting: Some(s.key.clone()), name, group: COLOURS });
            }
        }
    }
    out
}

/// Adds every suggested control to the open look. Its picture stays exactly the same.
pub fn enrich(g: &mut Graph) -> Result<()> {
    for s in suggest(g) {
        expose(g, &s.path, s.setting.as_deref(), &s.name, s.group)?;
    }
    Ok(())
}

/// The controls the open look had when its preset was opened (`None` when it was started from
/// scratch or its preset is gone).
pub fn original_controls(g: &Graph) -> Option<Vec<ParamSpec>> {
    let id: NodeId = project::origin(g)?.id.clone();
    let mut fresh = project::library(g);
    project::open(&mut fresh, &id).ok()?;
    fresh.node(LOOK).map(|n| n.settings().to_vec())
}

/// The value a node's own macros have at its first place in the project.
pub fn macro_values(g: &Graph, id: &str) -> Params {
    match place_of(g, id) {
        Some(p) if !p.is_empty() => {
            locate(g, &p).map(|p| resolve(p.node, p.edge, p.parent.settings(), &p.parent_values)).unwrap_or_default()
        }
        _ => g.node(id).map(|n| Params::defaults(n.settings())).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock;

    fn opened(id: &str) -> Graph {
        let mut g = stock::graph().expect("stock");
        project::open(&mut g, id).expect("open");
        g
    }

    #[test]
    fn every_look_opens_with_plenty_of_controls_that_all_move_something() {
        let lib = stock::graph().expect("stock");
        for n in lib.composites().into_iter().filter(|n| lib.level(&n.id) >= 3) {
            let mut g = lib.clone();
            project::open(&mut g, &n.id).expect("open");
            let macros = look_macros(&g);
            let dials = macros.iter().filter(|m| m.is_linkable()).count();
            assert!(dials >= 4, "{} has only {dials} controls: {:?}", n.id, macros.iter().map(|m| &m.name).collect::<Vec<_>>());
            assert!(macros.len() <= ENOUGH + MAX_COLOURS + 1);
            for m in &macros {
                assert!(!targets(&g, &m.key).is_empty(), "{}: {} moves nothing", n.id, m.name);
            }
        }
    }

    #[test]
    fn a_control_reaches_a_setting_deep_inside_and_lets_go_without_changing_it() {
        let mut g = opened("s.linxen_signature");
        let deep = project::places(&g, LOOK)
            .into_iter()
            .filter(|p| p.len() >= 3)
            .find(|p| {
                locate(&g, p).is_some_and(|x| x.node.id == "g.bloom" && !matches!(x.edge.values.get("radius"), Some(Binding::Link(_))))
            })
            .expect("the bloom of the neon tubes");
        let was = project::value_at(&g, &deep, Some("radius"));
        let key = expose(&mut g, &deep, Some("radius"), "Halo size", "").expect("expose");
        g.validate().expect("valid");
        assert_eq!(project::value_at(&g, &deep, Some("radius")), was);
        project::set_value(&mut g, &[], Some(&key), &Value::Num(30.0)).expect("turn");
        assert_eq!(project::value_at(&g, &deep, Some("radius")), Some(Value::Num(30.0)));
        assert_eq!(targets(&g, &key).len(), 1);
        assert_eq!(targets(&g, &key)[0].path, deep);
        // Its range can be set, seen from the control.
        set_range(&mut g, &deep, Some("radius"), 5.0, 20.0, Curve::Linear).expect("range");
        let l = trace(&g, &deep, Some("radius")).expect("follows");
        assert_eq!((l.macro_key.as_str(), l.from, l.to), (key.as_str(), 5.0, 20.0));
        let now = project::value_at(&g, &deep, Some("radius"));
        remove(&mut g, &key).expect("remove");
        g.validate().expect("valid");
        assert_eq!(project::value_at(&g, &deep, Some("radius")), now, "removing a control leaves the setting where it is");
        assert!(trace(&g, &deep, Some("radius")).is_none());
    }

    #[test]
    fn one_control_can_move_several_settings() {
        let mut g = opened("l.detective_noir");
        let ids: Vec<EdgeId> = g.node(LOOK).expect("look").inputs().iter().map(|e| e.id).collect();
        let key = expose(&mut g, &[ids[0]], None, "Mood", "").expect("expose");
        let was = project::value_at(&g, &[ids[5]], None);
        attach(&mut g, &key, &[ids[5]], None).expect("attach");
        g.validate().expect("valid");
        let now = project::value_at(&g, &[ids[5]], None);
        assert!(matches!((was, now), (Some(Value::Num(a)), Some(Value::Num(b))) if (a - b).abs() < 1e-6));
        assert_eq!(targets(&g, &key).len(), 2);
    }

    #[test]
    fn colours_can_be_controls() {
        let g = opened("l.cyber_neon");
        let colours: Vec<ParamSpec> = look_macros(&g).into_iter().filter(|m| m.group == COLOURS).collect();
        assert!(!colours.is_empty());
        let t = targets(&g, &colours[0].key);
        assert!(matches!(project::value_at(&g, &t[0].path, t[0].setting.as_deref()), Some(Value::Color(_))));
    }
}
