//! The language in which the model writes edits of a look: a list of small steps.
//!
//! ```json
//! [{"do": "add", "use": "m.vignette", "as": "edges", "opacity": 0.6, "why": "Keeps the eye on her face"},
//!  {"do": "set", "block": "#14", "values": [{"setting": "amount", "value": "0.3"}]},
//!  {"do": "remove", "block": "edges"}]
//! ```
//!
//! A block is named by its handle (`#14`, the id of its path, see [`crate::outline`]) or by the
//! name an earlier step gave it with `as`. Every step is checked, and what is wrong with one is
//! said in a way the model can act on: the settings a block does have, the ids that come close.
//! Nothing here can reach outside the look.

use std::collections::BTreeMap;

use neodag::project::{self, LOOK, LOOSE};
use neodag::{BlendMode, Command, EdgeId, Graph, Mask, MaskSource, Mode, Node, ParamKind, ParamSpec, Value};
use serde_json::Value as Json;

use crate::menu;

/// Most steps in one list.
pub const MAX_STEPS: usize = 60;
/// What the setting that says how much of a block shows is called.
pub const OPACITY: &str = "opacity";

/// The names a list of steps has given to blocks, kept as long as the draft it works on.
pub type Names = BTreeMap<String, EdgeId>;

/// Why the model changed a block, in its own words, by the block's path id.
pub type Reasons = BTreeMap<EdgeId, String>;

/// One step, as read. Fields a step has no use for are ignored.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub action: Action,
    pub block: Option<String>,
    pub blocks: Vec<String>,
    /// The library item to add or swap in.
    pub item: Option<String>,
    /// The name later steps can use for the block.
    pub handle: Option<String>,
    pub inside: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub name: Option<String>,
    pub opacity: Option<f64>,
    pub blend: Option<BlendMode>,
    pub on: Option<bool>,
    pub area: Option<Option<Mask>>,
    pub mode: Option<Mode>,
    pub values: Vec<(String, Json)>,
    pub why: String,
}

/// What a step does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    Add,
    #[default]
    Set,
    Remove,
    Move,
    Swap,
    Group,
    Reset,
}

impl Action {
    pub const ALL: [(&'static str, Action); 7] = [
        ("add", Action::Add),
        ("set", Action::Set),
        ("remove", Action::Remove),
        ("move", Action::Move),
        ("swap", Action::Swap),
        ("group", Action::Group),
        ("reset", Action::Reset),
    ];

    /// The action a model means, also by words that come close.
    fn read(what: &str) -> Option<Self> {
        let what = what.to_ascii_lowercase();
        let what = match what.as_str() {
            "replace" => "swap",
            "delete" => "remove",
            "change" | "update" | "adjust" => "set",
            "insert" => "add",
            w => w,
        };
        Self::ALL.iter().find(|(n, _)| *n == what).map(|(_, a)| *a)
    }
}

/// Text from a JSON value: models write numbers as text and text as numbers.
pub(crate) fn text(v: &Json) -> Option<String> {
    match v {
        Json::String(s) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
        Json::Number(n) => Some(n.to_string()),
        Json::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub(crate) fn number(v: &Json) -> Option<f64> {
    match v {
        Json::Number(n) => n.as_f64(),
        Json::String(s) => {
            let s = s.trim();
            match s.strip_suffix('%') {
                Some(p) => p.trim().parse::<f64>().ok().map(|x| x / 100.0),
                None => s.parse().ok(),
            }
        }
        _ => None,
    }
    .filter(|x| x.is_finite())
}

fn switch(v: &Json) -> Option<bool> {
    match v {
        Json::Bool(b) => Some(*b),
        _ => match text(v)?.to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" | "1" => Some(true),
            "off" | "false" | "no" | "0" => Some(false),
            _ => None,
        },
    }
}

fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

/// The names of the ways to blend, as the model writes them.
pub fn blend_names() -> Vec<String> {
    BlendMode::ALL.iter().map(|b| b.label().to_ascii_lowercase()).collect()
}

/// What an area can be measured by, as the model writes it.
pub fn area_names() -> Vec<&'static str> {
    vec!["subject", "background", "brightness", "colorfulness", "distance"]
}

fn area_source(s: &str) -> Option<MaskSource> {
    match plain(s).as_str() {
        "brightness" | "luma" | "luminance" => Some(MaskSource::Luma),
        "colourfulness" | "colorfulness" | "saturation" => Some(MaskSource::Saturation),
        "distance" | "radial" | "centre" | "center" => Some(MaskSource::Radial),
        "subject" | "foreground" | "background" => Some(MaskSource::Subject),
        _ => None,
    }
}

impl Step {
    /// Reads one step.
    pub fn read(v: &Json) -> Result<Self, String> {
        let o = v.as_object().ok_or("a step is an object such as {\"do\": \"add\", \"use\": \"m.vignette\"}")?;
        let get = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k)).filter(|v| !v.is_null());
        let word = |keys: &[&str]| get(keys).and_then(text);
        let what = word(&["do", "action"]).ok_or("a step needs \"do\"")?;
        let action = Action::read(&what).ok_or_else(|| {
            format!("there is no step {what:?}: use {}", Action::ALL.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", "))
        })?;
        let blend = match word(&["blend"]) {
            Some(b) => Some(
                BlendMode::ALL
                    .into_iter()
                    .find(|m| plain(m.label()) == plain(&b))
                    .ok_or_else(|| format!("there is no blend {b:?}: use {}", blend_names().join(", ")))?,
            ),
            None => None,
        };
        let mode = match word(&["mode"]).map(|m| plain(&m)) {
            Some(m) => Some(match m.as_str() {
                "sequence" | "insequence" | "chain" => Mode::Chain,
                "parallel" | "inparallel" | "mix" => Mode::Mix,
                _ => return Err(format!("mode {m:?} is not \"sequence\" or \"parallel\"")),
            }),
            None => None,
        };
        let area = match get(&["where", "area"]) {
            None => None,
            Some(Json::String(_)) => Some(None),
            Some(w) => Some(Some(read_area(w)?)),
        };
        let mut values = Vec::new();
        match get(&["values", "settings"]) {
            Some(Json::Array(list)) => {
                for v in list {
                    let key = v.get("setting").or_else(|| v.get("key")).or_else(|| v.get("name")).and_then(text);
                    let value = v.get("value").cloned();
                    let (Some(key), Some(value)) = (key, value) else {
                        return Err("each of \"values\" is {\"setting\": \"…\", \"value\": \"…\"}".into());
                    };
                    values.push((key, value));
                }
            }
            Some(Json::Object(map)) => values.extend(map.iter().map(|(k, v)| (k.clone(), v.clone()))),
            Some(_) => return Err("\"values\" is a list of {\"setting\": \"…\", \"value\": \"…\"}".into()),
            None => {}
        }
        let mut opacity = match get(&[OPACITY]) {
            Some(v) => Some(number(v).ok_or("opacity is a number from 0 to 1")?),
            None => None,
        };
        values.retain(|(k, v)| {
            let is = k.eq_ignore_ascii_case(OPACITY);
            if is {
                opacity = number(v).or(opacity);
            }
            !is
        });
        Ok(Self {
            action,
            block: word(&["block"]),
            blocks: get(&["blocks"]).and_then(Json::as_array).map(|a| a.iter().filter_map(text).collect()).unwrap_or_default(),
            item: word(&["use", "with", "item", "source"]),
            handle: word(&["as"]),
            inside: word(&["inside", "into"]),
            before: word(&["before"]),
            after: word(&["after"]),
            name: word(&["name"]),
            opacity,
            blend,
            on: get(&["on", "enabled"]).and_then(switch),
            area,
            mode,
            values,
            why: word(&["why"]).unwrap_or_default(),
        })
    }

    /// Reads a list of steps.
    pub fn read_all(v: &Json) -> Result<Vec<Self>, String> {
        let list = match v {
            Json::Null => return Ok(Vec::new()),
            Json::Array(a) => a,
            _ => return Err("\"changes\" is a list of steps".into()),
        };
        if list.len() > MAX_STEPS {
            return Err(format!("at most {MAX_STEPS} steps at once"));
        }
        list.iter().enumerate().map(|(i, v)| Self::read(v).map_err(|e| format!("step {}: {e}", i + 1))).collect()
    }
}

/// How far the softest edge around a subject reaches, in thousandths of the picture's shorter side.
const SOFTEST: f32 = 120.0;

fn read_area(w: &Json) -> Result<Mask, String> {
    let by = w.get("by").or_else(|| w.get("source")).and_then(text).unwrap_or_else(|| "brightness".into());
    let source = area_source(&by).ok_or_else(|| format!("an area cannot go by {by:?}: use {}", area_names().join(", ")))?;
    let get = |k: &str, or: f64| w.get(k).and_then(number).unwrap_or(or).clamp(0.0, 1.0) as f32;
    let (a, b) = (get("from", 0.0), get("to", 1.0));
    let invert = w.get("invert").and_then(switch).unwrap_or(false);
    if source == MaskSource::Subject {
        // It follows the subject's own outline, so there is no range, only how soft the edge is.
        let behind = plain(&by) == "background";
        return Ok(Mask { invert: invert != behind, feather: get("soft", 0.0) * SOFTEST, ..Mask::subject() });
    }
    Ok(Mask { invert, ..Mask::range(source, a.min(b), a.max(b), get("soft", 0.15)) })
}

/// Finds the block a handle or a name means: the path to it.
pub fn find(g: &Graph, names: &Names, handle: &str) -> Result<Vec<EdgeId>, String> {
    let h = handle.trim();
    if ["look", "the look", LOOK].contains(&h.to_ascii_lowercase().as_str()) {
        return Ok(Vec::new());
    }
    let id = names.get(h).copied().or_else(|| h.trim_start_matches('#').parse::<EdgeId>().ok());
    let all: Vec<Vec<EdgeId>> = [LOOK, LOOSE].iter().flat_map(|r| project::places(g, r)).collect();
    if let Some(id) = id
        && let Some(p) = all.iter().find(|p| p.last() == Some(&id))
    {
        return Ok(p.clone());
    }
    // A block called by its name, when only one has it (or only one so far out).
    let mut named: Vec<&Vec<EdgeId>> = all.iter().filter(|p| project::locate(g, p).is_some_and(|x| plain(x.name()) == plain(h))).collect();
    let outermost = named.iter().map(|p| p.len()).min().unwrap_or(0);
    named.retain(|p| p.len() == outermost);
    if let ([one], false) = (named.as_slice(), plain(h).is_empty()) {
        return Ok((*one).clone());
    }
    let there: Vec<String> = g
        .node(LOOK)
        .map(|n| n.inputs().iter().filter_map(|e| Some(format!("#{} {}", e.id, project::block_name(e, g.node(&e.source)?)))).collect())
        .unwrap_or_default();
    let there = if there.is_empty() { "the look has no blocks yet".to_owned() } else { format!("its blocks are {}", there.join(", ")) };
    Err(format!("there is no block {h:?} in the look; {there}"))
}

/// Reads a value for `spec` out of what the model wrote.
pub fn value(spec: &ParamSpec, v: &Json) -> Result<Value, String> {
    let wrong = |what: &str| format!("\"{}\" takes {what}, not {v}", spec.key);
    let read = match &spec.kind {
        ParamKind::Number { min, max, .. } => Value::Num(number(v).ok_or_else(|| wrong(&format!("a number from {min} to {max}")))?),
        ParamKind::Int { min, max, .. } => Value::Num(number(v).ok_or_else(|| wrong(&format!("a whole number from {min} to {max}")))?),
        ParamKind::Bool { .. } => Value::Bool(switch(v).ok_or_else(|| wrong("on or off"))?),
        ParamKind::Choice { options, .. } => {
            let t = text(v).unwrap_or_default();
            let found = options.iter().find(|o| plain(o) == plain(&t));
            Value::Text(found.cloned().ok_or_else(|| wrong(&format!("one of {}", options.join(", "))))?)
        }
        ParamKind::Color { .. } => Value::Color(colour(v).ok_or_else(|| wrong("a color such as #ff8800"))?),
    };
    spec.coerce(&read)
}

fn colour(v: &Json) -> Option<[f32; 3]> {
    if let Json::Array(a) = v {
        let c: Vec<f64> = a.iter().filter_map(number).collect();
        let [r, g, b] = c.as_slice() else { return None };
        let k = if [r, g, b].iter().any(|x| **x > 1.0) { 255.0 } else { 1.0 };
        return Some([r, g, b].map(|x| (x / k).clamp(0.0, 1.0) as f32));
    }
    let t = text(v)?;
    let h = t.trim_start_matches('#');
    let long: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_owned() };
    if long.len() != 6 || !long.is_ascii() {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&long[i..i + 2], 16).ok().map(|x| f32::from(x) / 255.0);
    Some([part(0)?, part(2)?, part(4)?])
}

/// The setting of `node` the model means by `key`.
pub fn setting<'a>(node: &'a Node, key: &str) -> Result<&'a ParamSpec, String> {
    let all = || node.settings().iter().filter(|s| !s.key.starts_with(project::VIA));
    all().find(|s| s.key == key).or_else(|| all().find(|s| plain(&s.key) == plain(key) || plain(&s.name) == plain(key))).ok_or_else(|| {
        let has: Vec<String> = all().map(menu::setting_line).collect();
        if has.is_empty() {
            format!("{} has no settings of its own besides {OPACITY}: look at the blocks inside it", node.name)
        } else {
            format!("{} has no setting {key:?}; it has: {}", node.name, has.join("; "))
        }
    })
}

/// Carries out `steps` on the look in `g`, which must hold the library too. All of them or none.
///
/// Returns the paths ids of the blocks it touched. Names given with `as` are added to `names`, and
/// what the model said about each block to `reasons`.
pub fn apply(g: &mut Graph, steps: &[Step], names: &mut Names, reasons: &mut Reasons) -> Result<Vec<EdgeId>, String> {
    let mut next = g.clone();
    let mut known = names.clone();
    let mut said = reasons.clone();
    let mut touched = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        let ids = one(&mut next, s, &mut known).map_err(|e| format!("step {} ({}): {e}. Nothing was changed.", i + 1, describe(s)))?;
        for id in ids {
            if !s.why.is_empty() {
                said.insert(id, s.why.clone());
            }
            touched.push(id);
        }
    }
    (*g, *names, *reasons) = (next, known, said);
    Ok(touched)
}

fn describe(s: &Step) -> String {
    let verb = Action::ALL.iter().find(|(_, a)| *a == s.action).map_or("set", |(n, _)| *n);
    let what = s.item.as_deref().or(s.block.as_deref()).unwrap_or_default();
    format!("{verb} {what}").trim().to_owned()
}

fn run(g: &mut Graph, c: Command) -> Result<neodag::Outcome, String> {
    c.apply(g).map_err(|e| e.to_string())
}

fn one(g: &mut Graph, s: &Step, names: &mut Names) -> Result<Vec<EdgeId>, String> {
    let need = |what: &Option<String>, key: &str| what.clone().ok_or_else(|| format!("it needs \"{key}\""));
    let remember = |names: &mut Names, id: EdgeId| {
        if let Some(h) = &s.handle {
            names.insert(h.clone(), id);
        }
    };
    match s.action {
        Action::Add => {
            let item = library_item(g, &need(&s.item, "use")?)?;
            if s.before.is_none() && s.after.is_none() && s.inside.is_none() && s.blend.is_none() {
                on_the_result(g)?;
            }
            let (parent, index) = target(g, s, names, None)?;
            let out = run(g, Command::BlockAdd { source: item, parent: parent.clone(), index, pos: None })?;
            let id = out.edge.ok_or("the block could not be added")?;
            remember(names, id);
            let path = project::place_of_edge(g, &parent, id).ok_or("the block got lost")?;
            shape(g, &path, s)?;
            Ok(vec![id])
        }
        Action::Set => {
            let path = find(g, names, &need(&s.block, "block")?)?;
            shape(g, &path, s)?;
            if let Some(id) = path.last() {
                remember(names, *id);
            }
            Ok(path.last().copied().into_iter().collect())
        }
        Action::Remove => {
            let (parent, edge, _) = held(g, names, &need(&s.block, "block")?)?;
            run(g, Command::BlockRemove { parent, edge })?;
            Ok(Vec::new())
        }
        Action::Move => {
            let (from, edge, _) = held(g, names, &need(&s.block, "block")?)?;
            if s.before.is_none() && s.after.is_none() && s.inside.is_none() {
                return Err("say where to with \"before\", \"after\" or \"inside\"".into());
            }
            let (to, index) = target(g, s, names, Some((&from, edge)))?;
            run(g, Command::BlockMove { parent: from, edge, to, index })?;
            Ok(vec![edge])
        }
        Action::Swap => {
            let (parent, edge, path) = held(g, names, &need(&s.block, "block")?)?;
            let source = library_item(g, &need(&s.item, "use")?)?;
            run(g, Command::BlockReplace { parent, edge, source })?;
            remember(names, edge);
            shape(g, &path, s)?;
            Ok(vec![edge])
        }
        Action::Group => {
            let list = if s.blocks.is_empty() { s.block.clone().into_iter().collect() } else { s.blocks.clone() };
            let mut parent = None;
            let mut edges = Vec::new();
            for h in &list {
                let (p, e, _) = held(g, names, h)?;
                if parent.get_or_insert_with(|| p.clone()) != &p {
                    return Err("the blocks of a new group must stand side by side in one group already".into());
                }
                edges.push(e);
            }
            let parent = parent.ok_or("it needs \"blocks\"")?;
            let mode = s.mode.unwrap_or_default();
            let out = run(g, Command::BlockGroup { parent: parent.clone(), edges, name: s.name.clone(), mode })?;
            let id = out.edge.ok_or("the group could not be made")?;
            remember(names, id);
            let path = project::place_of_edge(g, &parent, id).ok_or("the group got lost")?;
            shape(g, &path, &Step { name: None, mode: None, ..s.clone() })?;
            Ok(vec![id])
        }
        Action::Reset => {
            let (_, edge, path) = held(g, names, &need(&s.block, "block")?)?;
            run(g, Command::BlockReset { path })?;
            Ok(vec![edge])
        }
    }
}

/// Makes room for a block that works on what the look makes. In a look whose blocks all work on
/// the photo and are laid over each other, a new block would cover them: they become a group.
fn on_the_result(g: &mut Graph) -> Result<(), String> {
    let Some(look) = g.node(LOOK).filter(|n| n.mode() == Mode::Mix && n.inputs().len() > 1) else { return Ok(()) };
    let (name, edges) = (look.name.clone(), look.inputs().iter().map(|e| e.id).collect());
    run(g, Command::BlockGroup { parent: LOOK.into(), edges, name: Some(name), mode: Mode::Mix })?;
    let sequence = Command::BlockSet { path: Vec::new(), name: None, blend: None, mask: None, enabled: None, mode: Some(Mode::Chain) };
    run(g, sequence).map(|_| ())
}

/// The block a handle means, with the node and path that hold it.
fn held(g: &Graph, names: &Names, handle: &str) -> Result<(String, EdgeId, Vec<EdgeId>), String> {
    let path = find(g, names, handle)?;
    if path.is_empty() {
        return Err("that is the whole look: name one of its blocks".into());
    }
    let (parent, edge) = project::edge_at(g, &path).ok_or("that block is gone")?;
    Ok((parent, edge, path))
}

/// Where a step puts its block: the group and the position in it. `moving` is where it is now.
fn target(g: &Graph, s: &Step, names: &Names, moving: Option<(&str, EdgeId)>) -> Result<(String, Option<usize>), String> {
    for (handle, after) in [(&s.before, 0), (&s.after, 1)] {
        let Some(h) = handle else { continue };
        match h.to_ascii_lowercase().as_str() {
            "first" | "start" | "everything" if after == 0 => return Ok((LOOK.to_owned(), Some(0))),
            "last" | "end" | "everything" if after == 1 => return Ok((LOOK.to_owned(), None)),
            _ => {}
        }
        let (parent, edge, _) = held(g, names, h)?;
        let inputs = g.node(&parent).map_or(&[][..], |n| n.inputs());
        // Counted without the block that moves, which leaves its place first.
        let others: Vec<EdgeId> = inputs.iter().map(|e| e.id).filter(|e| moving.is_none_or(|(p, m)| p != parent || m != *e)).collect();
        let at = others.iter().position(|e| *e == edge).ok_or("a block cannot go next to itself")?;
        return Ok((parent, Some(at + after)));
    }
    match &s.inside {
        Some(h) => {
            let path = find(g, names, h)?;
            let node = project::node_at(g, &path).ok_or("that group is gone")?;
            if !path.is_empty() && project::is_single(g, node) {
                return Err(format!("{} is a single effect, not a group: use \"before\" or \"after\"", node.name));
            }
            Ok((node.id.clone(), None))
        }
        None => Ok((LOOK.to_owned(), None)),
    }
}

/// The library item the model means.
pub fn library_item(g: &Graph, id: &str) -> Result<String, String> {
    let id = id.trim();
    let usable = |n: &&Node| !project::is_project(&n.id) && n.part_of.is_none();
    if let Some(n) = g.node(id).filter(usable) {
        return Ok(n.id.clone());
    }
    // By its name, or without the letter in front.
    let same: Vec<&Node> =
        g.nodes().filter(usable).filter(|n| plain(&n.name) == plain(id) || n.id.split_once('.').is_some_and(|(_, r)| r == id)).collect();
    if let [one] = same.as_slice() {
        return Ok(one.id.clone());
    }
    let near = menu::closest(g, id, 5);
    let near = if near.is_empty() { String::new() } else { format!("; close to it: {}", near.join(", ")) };
    Err(format!("the library has no {id:?}{near}"))
}

/// Sets everything a step says about how its block looks and applies.
fn shape(g: &mut Graph, path: &[EdgeId], s: &Step) -> Result<(), String> {
    let node = project::node_at(g, path).ok_or("that block is gone")?.clone();
    for (key, v) in &s.values {
        // A single effect in a block of its own: its settings are the block's to the model.
        let inner = project::wrapped_effect(g, &node).map(|(e, n)| ([path, &[e.id]].concat(), n.clone()));
        let (at, spec) = match (setting(&node, key), inner) {
            (Ok(spec), _) => (path.to_vec(), spec.clone()),
            (Err(e), Some((at, effect))) => (at, setting(&effect, key).map_err(|_| e)?.clone()),
            (Err(e), None) => return Err(e),
        };
        let value = value(&spec, v)?;
        run(g, Command::BlockValue { path: at, setting: Some(spec.key.clone()), value: Some(value) })?;
    }
    if let Some(x) = s.opacity {
        run(g, Command::BlockValue { path: path.to_vec(), setting: None, value: Some(Value::Num(x.clamp(0.0, 1.0))) })?;
    }
    if s.name.is_some() || s.blend.is_some() || s.area.is_some() || s.on.is_some() || s.mode.is_some() {
        if s.mode.is_some() && !path.is_empty() && project::is_single(g, &node) {
            return Err(format!("{} is a single effect: only groups have a mode", node.name));
        }
        let name = s.name.as_ref().map(|n| n.chars().take(60).collect());
        run(g, Command::BlockSet { path: path.to_vec(), name, blend: s.blend, mask: s.area, enabled: s.on, mode: s.mode })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opened(id: &str) -> Graph {
        let mut g = neodag::stock::graph().expect("stock");
        Command::LookOpen { id: id.into() }.apply(&mut g).expect("open");
        g
    }

    fn try_steps(g: &mut Graph, steps: &Json) -> Result<(Names, Reasons), String> {
        let (mut names, mut why) = (Names::new(), Reasons::new());
        apply(g, &Step::read_all(steps)?, &mut names, &mut why)?;
        g.validate().expect("valid");
        Ok((names, why))
    }

    fn order(g: &Graph) -> Vec<String> {
        g.node(LOOK).expect("look").inputs().iter().filter_map(|e| Some(project::block_name(e, g.node(&e.source)?).to_owned())).collect()
    }

    #[test]
    fn steps_build_on_each_other() {
        let mut g = opened("l.faded_summer");
        let first = format!("#{}", g.node(LOOK).expect("look").inputs()[0].id);
        let steps = json!([
            {"do": "add", "use": "m.brighten", "as": "sun", "before": first, "opacity": "80%", "blend": "soft light", "why": "Opens the face"},
            {"do": "set", "block": "sun", "values": {"amount": 0.7}, "where": {"by": "brightness", "from": 0.5, "to": 1}},
            {"do": "move", "block": "sun", "after": "last"},
            {"do": "add", "use": "Newsprint Dots", "as": "dots"},
            {"do": "group", "blocks": ["sun", "dots"], "as": "finish", "name": "Finish", "mode": "parallel"},
            {"do": "remove", "block": "Dark Corners"},
        ]);
        let (names, why) = try_steps(&mut g, &steps).expect("apply");
        let all = order(&g);
        assert_eq!(all.last().map(String::as_str), Some("Finish"), "{all:?}");
        assert!(!all.contains(&"Dark Corners".to_owned()), "{all:?}");
        let sun = project::locate(&g, &find(&g, &names, "sun").expect("sun")).expect("place");
        assert_eq!((sun.edge.blend, sun.strength, sun.values.num("amount")), (BlendMode::SoftLight, 0.8, 0.7));
        assert!(sun.edge.mask.is_some());
        assert_eq!(why.get(&names["sun"]).map(String::as_str), Some("Opens the face"));
    }

    #[test]
    fn a_block_added_to_blocks_side_by_side_goes_on_their_result() {
        // Two blocks on the photo itself, one laid over the other.
        let two = || {
            let mut g = opened("m.neon_edges");
            let mix = json!([{"do": "add", "use": "m.poster", "before": "first"}, {"do": "set", "block": "look", "mode": "parallel"}]);
            try_steps(&mut g, &mix).expect("two");
            g
        };
        let mut g = two();
        let first = g.node(LOOK).expect("look").inputs()[0].id;
        try_steps(&mut g, &json!([{"do": "add", "use": "m.grain_fine"}, {"do": "add", "use": "m.vignette"}])).expect("apply");
        assert_eq!(order(&g)[1..], ["Fine Grain", "Dark Vignette"]);
        assert_eq!(g.node(LOOK).expect("look").mode(), Mode::Chain);
        assert_eq!(find(&g, &Names::new(), &format!("#{first}")).expect("still there").len(), 2);
        // Asked to blend, it stays beside them.
        let mut g = two();
        try_steps(&mut g, &json!([{"do": "add", "use": "m.glow", "blend": "screen"}])).expect("apply");
        assert_eq!((order(&g).len(), order(&g).last().map(String::as_str)), (3, Some("Glow")));
    }

    #[test]
    fn what_is_wrong_is_said_and_nothing_changes() {
        let mut g = opened("l.faded_summer");
        let before = g.clone();
        for (steps, hint) in [
            (json!([{"do": "add", "use": "m.film_vignette"}]), "m.vignette"),
            (json!([{"do": "add", "use": "m.brighten"}, {"do": "set", "block": "#999", "opacity": 1}]), "its blocks are"),
            (json!([{"do": "add", "use": "m.brighten", "values": [{"setting": "glow", "value": 1}]}]), "it has: amount"),
            (json!([{"do": "add", "use": "m.brighten", "values": [{"setting": "amount", "value": "a lot"}]}]), "a number from 0 to 1"),
            (json!([{"do": "add", "use": "m.brighten", "blend": "sparkle"}]), "soft light"),
            (json!([{"do": "explode"}]), "add, set, remove"),
        ] {
            let e = try_steps(&mut g, &steps).expect_err("refused");
            assert!(e.contains(hint), "{e}");
            assert!(e.starts_with("step "), "{e}");
            assert_eq!(g, before);
        }
    }

    #[test]
    fn a_wrapped_effect_takes_its_own_settings() {
        let mut g = opened("l.faded_summer");
        // Vignette is one effect in a block: `softness` belongs to the effect inside.
        let effect = g.node("g.vignette").map(|n| n.settings().to_vec()).unwrap_or_default();
        let own = effect.iter().find(|s| s.key != "amount" && s.is_linkable()).expect("a setting").clone();
        let (lo, hi) = own.range().expect("range");
        let to = lo + (hi - lo) * 0.75;
        try_steps(&mut g, &json!([{"do": "set", "block": "dark corners", "values": [{"setting": own.key, "value": to}]}])).expect("apply");
        let block = find(&g, &Names::new(), "Dark Corners").expect("block");
        let inside = |p: &Vec<EdgeId>| p.starts_with(&block) && project::locate(&g, p).is_some_and(|x| x.node.id == "g.vignette");
        let path = project::places(&g, LOOK).into_iter().find(inside).expect("inside");
        let now = project::value_at(&g, &path, Some(&own.key)).and_then(|v| v.as_f64()).expect("value");
        assert!((now - to).abs() < (hi - lo) * 0.01, "{now} {to}");
    }

    #[test]
    fn colours_and_switches_are_read_as_models_write_them() {
        let c = ParamSpec::color("tint", "Tint", [0.0; 3]);
        for v in [json!("#ff8000"), json!([255, 128, 0]), json!([1, 0.502, 0])] {
            let Ok(Value::Color([r, g, b])) = value(&c, &v) else { panic!("{v}") };
            assert!((r - 1.0).abs() < 0.01 && (g - 0.5).abs() < 0.01 && b < 0.01, "{v}: {r} {g} {b}");
        }
        assert!(value(&c, &json!("warm")).is_err());
        assert_eq!(value(&ParamSpec::boolean("x", "X", false), &json!("on")), Ok(Value::Bool(true)));
        let m = ParamSpec::choice("m", "M", &["soft_light", "hard"]);
        assert_eq!(value(&m, &json!("Soft light")), Ok(Value::Text("soft_light".into())));
        assert_eq!(value(&ParamSpec::number("a", "A", 0.0, 1.0, 0.0), &json!("40%")), Ok(Value::Num(0.4)));
    }
}
