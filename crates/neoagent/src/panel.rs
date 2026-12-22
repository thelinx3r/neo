//! Controls made for a wish: "late summer" becomes *Sun warmth*, *Haze* and *Nostalgia*, each of
//! which moves several settings at once.
//!
//! They are ordinary controls of the look, so they stay with it, show in the Controls view, and
//! can be renamed or taken off like any other.

use neodag::project::{self, LOOK};
use neodag::{Binding, Curve, EdgeId, Graph, Link, ParamSpec, controls};
use serde_json::Value as Json;

use crate::change::{self, Names, OPACITY};

/// Most controls in one panel.
const MAX_CONTROLS: usize = 6;

/// A panel as the model asked for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub title: String,
    pub controls: Vec<ControlPlan>,
    pub pad: Option<(String, String)>,
    pub stops: Vec<(String, Vec<(String, f64)>)>,
}

/// One control of a [`Plan`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControlPlan {
    pub name: String,
    /// What its two ends are called.
    pub ends: [String; 2],
    pub start: f64,
    pub moves: Vec<Move>,
}

/// A setting a control moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub block: String,
    pub setting: String,
    pub from: f64,
    pub to: f64,
}

/// A finished panel: the look's controls it shows, and other ways to move them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub title: String,
    /// The controls, by key.
    pub dials: Vec<Dial>,
    /// Two controls (places in `dials`) moved together on a pad: across, and up.
    pub pad: Option<[usize; 2]>,
    /// Positions of all the controls with a name of their own.
    pub stops: Vec<Stop>,
}

/// One control of a [`Panel`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dial {
    pub key: String,
    pub name: String,
    pub ends: [String; 2],
    pub start: f64,
}

/// A named position of a panel's controls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stop {
    pub name: String,
    /// Control keys and values.
    pub values: Vec<(String, f64)>,
}

fn words(v: Option<&Json>, most: usize) -> String {
    v.and_then(change::text).unwrap_or_default().chars().take(most).collect()
}

impl Plan {
    /// Reads a panel; `None` when there is none.
    pub fn read(v: Option<&Json>) -> Result<Option<Self>, String> {
        let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(None) };
        let list = v.get("dials").or_else(|| v.get("controls")).and_then(Json::as_array).ok_or("\"panel\" needs \"dials\"")?;
        if list.is_empty() {
            return Ok(None);
        }
        let mut dials = Vec::new();
        for (i, c) in list.iter().take(MAX_CONTROLS).enumerate() {
            let name = words(c.get("name"), 32);
            if name.is_empty() {
                return Err(format!("dial {} needs a \"name\"", i + 1));
            }
            let mut moves = Vec::new();
            for m in c.get("moves").and_then(Json::as_array).into_iter().flatten() {
                let get = |k: &str| m.get(k).and_then(change::text);
                let end = |k: &str| m.get(k).and_then(change::number);
                let (Some(block), Some(setting), Some(from), Some(to)) = (get("block"), get("setting"), end("from"), end("to")) else {
                    return Err(format!("each of the moves of \"{name}\" needs block, setting, from and to"));
                };
                moves.push(Move { block, setting, from, to });
            }
            if moves.is_empty() {
                return Err(format!("\"{name}\" moves nothing: give it \"moves\""));
            }
            dials.push(ControlPlan {
                name,
                ends: [words(c.get("low"), 24), words(c.get("high"), 24)],
                start: c.get("start").and_then(change::number).unwrap_or(0.5).clamp(0.0, 1.0),
                moves,
            });
        }
        let pad = v.get("pad").and_then(|p| Some((change::text(p.get("across")?)?, change::text(p.get("up")?)?)));
        let stops = v
            .get("stops")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .take(5)
            .filter_map(|s| {
                let values = s.get("values")?.as_array()?.iter();
                let values = values
                    .filter_map(|x| Some((change::text(x.get("dial")?)?, change::number(x.get("value")?)?.clamp(0.0, 1.0))))
                    .collect();
                Some((words(s.get("name"), 28), values))
            })
            .filter(|(n, v): &(String, Vec<_>)| !n.is_empty() && !v.is_empty())
            .collect();
        Ok(Some(Self { title: words(v.get("title"), 40), controls: dials, pad, stops }))
    }

    /// Adds the panel's controls to the look in `g`. Nothing changes unless all of them work.
    pub fn build(&self, g: &mut Graph, names: &Names) -> Result<Panel, String> {
        let mut next = g.clone();
        let mut out = Panel { title: self.title.clone(), ..Panel::default() };
        for c in &self.controls {
            let mut spec = ParamSpec::number("dial", &c.name, 0.0, 1.0, c.start).in_group(&self.title);
            if c.ends.iter().all(|e| !e.is_empty()) {
                spec = spec.help(&format!("From {} to {}", c.ends[0], c.ends[1]));
            }
            let key = controls::create(&mut next, spec).map_err(|e| e.to_string())?;
            for m in &c.moves {
                attach(&mut next, names, &key, m).map_err(|e| format!("dial \"{}\": {e}", c.name))?;
            }
            out.dials.push(Dial { key, name: c.name.clone(), ends: c.ends.clone(), start: c.start });
        }
        let at = |name: &str| out.dials.iter().position(|d| d.name.eq_ignore_ascii_case(name.trim()));
        let pad = self.pad.as_ref().and_then(|(x, y)| Some([at(x)?, at(y)?]).filter(|[x, y]| x != y));
        let stops = self
            .stops
            .iter()
            .map(|(name, values)| Stop {
                name: name.clone(),
                values: values.iter().filter_map(|(d, x)| Some((out.dials[at(d)?].key.clone(), *x))).collect(),
            })
            .filter(|s| !s.values.is_empty())
            .collect();
        (out.pad, out.stops) = (pad, stops);
        *g = next;
        Ok(out)
    }
}

fn attach(g: &mut Graph, names: &Names, key: &str, m: &Move) -> Result<(), String> {
    let path = change::find(g, names, &m.block)?;
    if path.is_empty() {
        return Err("a dial moves settings of blocks, not of the look itself".into());
    }
    if g.edge(LOOK, path[0]).is_none() {
        return Err(format!("{} is not connected to the look", m.block));
    }
    let node = project::node_at(g, &path).ok_or("that block is gone")?.clone();
    let strength = m.setting.eq_ignore_ascii_case(OPACITY);
    let (path, spec) = if strength {
        (path, controls::strength_spec(""))
    } else {
        // A single effect in a block of its own: its settings are the block's.
        let inner = project::wrapped_effect(g, &node).map(|(e, n)| ([path.as_slice(), &[e.id]].concat(), n.clone()));
        match (change::setting(&node, &m.setting), inner) {
            (Ok(s), _) => (path, s.clone()),
            (Err(e), Some((at, effect))) => (at, change::setting(&effect, &m.setting).map_err(|_| e)?.clone()),
            (Err(e), None) => return Err(e),
        }
    };
    let (lo, hi) = spec.range().ok_or_else(|| format!("{} is not a number, so a dial cannot move it", spec.name))?;
    let setting = (!strength).then_some(spec.key.as_str());
    let link = Link { macro_key: key.to_owned(), from: m.from.clamp(lo, hi), to: m.to.clamp(lo, hi), curve: Curve::Linear };
    if (link.from - link.to).abs() < 1e-9 {
        return Err(format!("{} of {} goes from {} to {}, which moves nothing", spec.key, m.block, m.from, m.to));
    }
    controls::detach(g, &path, setting).map_err(|e| e.to_string())?;
    controls::thread(g, &path, setting, Binding::Link(link)).map_err(|e| e.to_string())
}

/// The blocks a control of the look moves, outermost first and each once.
pub fn moved_by(g: &Graph, key: &str) -> Vec<Vec<EdgeId>> {
    let mut out: Vec<Vec<EdgeId>> = Vec::new();
    for t in controls::targets(g, key) {
        if !out.contains(&t.path) {
            out.push(t.path);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::Step;
    use neodag::{Command, Value};
    use serde_json::json;

    fn blank() -> Graph {
        let mut g = neodag::stock::graph().expect("stock");
        Command::LookNew { name: None }.apply(&mut g).expect("new");
        g
    }

    #[test]
    fn a_wish_becomes_controls_that_move_several_blocks() {
        let mut g = blank();
        let (mut names, mut why) = (Names::new(), change::Reasons::new());
        let steps = json!([
            {"do": "add", "use": "m.vignette", "as": "edges"},
            {"do": "add", "use": "m.brighten", "as": "sun", "values": [{"setting": "amount", "value": "0.2"}]},
        ]);
        change::apply(&mut g, &Step::read_all(&steps).expect("steps"), &mut names, &mut why).expect("apply");
        let plan = json!({"title": "Late summer", "dials": [
            {"name": "Sun warmth", "low": "Overcast", "high": "Golden", "start": 0.5, "moves": [
                {"block": "sun", "setting": "amount", "from": "0", "to": "0.8"},
                {"block": "edges", "setting": "opacity", "from": 0.2, "to": 1}]},
            {"name": "Edges", "start": 0.25, "moves": [{"block": "edges", "setting": "amount", "from": 0, "to": 1}]}],
            "pad": {"across": "sun warmth", "up": "Edges"},
            "stops": [{"name": "Noon", "values": [{"dial": "Sun warmth", "value": 0}, {"dial": "nothing", "value": 1}]}]});
        let plan = Plan::read(Some(&plan)).expect("read").expect("some");
        let panel = plan.build(&mut g, &names).expect("build");
        g.validate().expect("valid");
        assert_eq!(panel.dials.len(), 2);
        assert_eq!(panel.pad, Some([0, 1]));
        assert_eq!(panel.stops[0].values, vec![("sun_warmth".to_owned(), 0.0)]);
        let sun = change::find(&g, &names, "sun").expect("sun");
        let amount = |g: &Graph| project::value_at(g, &sun, Some("amount")).and_then(|v| v.as_f64()).expect("amount");
        assert!((amount(&g) - 0.4).abs() < 1e-9, "half way between its ends");
        Command::BlockValue { path: vec![], setting: Some("sun_warmth".into()), value: Some(Value::Num(1.0)) }.apply(&mut g).expect("set");
        assert!((amount(&g) - 0.8).abs() < 1e-9);
        assert_eq!(moved_by(&g, "sun_warmth").len(), 2);
    }

    #[test]
    fn a_dial_for_a_block_that_is_not_there_changes_nothing() {
        let mut g = blank();
        let before = g.clone();
        let plan = json!({"dials": [{"name": "A", "moves": [{"block": "#99", "setting": "amount", "from": 0, "to": 1}]}]});
        let plan = Plan::read(Some(&plan)).expect("read").expect("some");
        assert!(plan.build(&mut g, &Names::new()).unwrap_err().contains("no block"));
        assert_eq!(g, before);
    }
}
