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

    /// Puts every control where the settings it moves stand in `g` now, so that adding the panel
    /// leaves the picture as it is (as far as its moves agree on a place).
    pub fn settle(&mut self, g: &Graph, names: &Names) {
        for c in &mut self.controls {
            let places: Vec<f64> = c.moves.iter().filter_map(|m| place(g, names, m)).collect();
            if !places.is_empty() {
                c.start = places.iter().sum::<f64>() / places.len() as f64;
            }
        }
    }

    /// Adds the panel's controls to the look in `g`. Nothing changes unless all of them work.
    pub fn build(&self, g: &mut Graph, names: &Names) -> Result<Panel, String> {
        let mut next = g.clone();
        let mut out = Panel { title: self.title.clone(), ..Panel::default() };
        let busy = |g: &Graph| -> Vec<String> {
            let all = g.node(LOOK).map_or(&[][..], |n| n.settings()).iter().map(|m| m.key.clone());
            all.filter(|k| !controls::targets(g, k).is_empty()).collect()
        };
        let before = busy(&next);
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
        // Controls whose settings have all gone over to the new ones would do nothing any more.
        let after = busy(&next);
        for key in before.iter().filter(|k| !after.contains(k)) {
            controls::remove(&mut next, key).map_err(|e| e.to_string())?;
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

/// The setting a move is about: the path to it, and what it takes. An empty path means one of the
/// look's own controls.
fn moved(g: &Graph, names: &Names, m: &Move) -> Result<(Vec<EdgeId>, ParamSpec), String> {
    let path = change::find(g, names, &m.block)?;
    let node = project::node_at(g, &path).ok_or("that block is gone")?;
    if m.setting.eq_ignore_ascii_case(OPACITY) {
        if path.is_empty() {
            return Err("a dial cannot move the opacity of the whole look: move that of its blocks".into());
        }
        return Ok((path, controls::strength_spec("")));
    }
    // A single effect in a block of its own: its settings are the block's.
    let inner = project::wrapped_effect(g, node).map(|(e, n)| ([path.as_slice(), &[e.id]].concat(), n));
    match (change::setting(node, &m.setting), inner) {
        (Ok(s), _) => Ok((path, s.clone())),
        (Err(e), Some((at, effect))) => Ok((at, change::setting(effect, &m.setting).map_err(|_| e)?.clone())),
        (Err(e), None) => Err(e),
    }
}

/// Where a dial would have to stand for the setting to keep the value it has.
fn place(g: &Graph, names: &Names, m: &Move) -> Option<f64> {
    let (path, spec) = moved(g, names, m).ok()?;
    let setting = (!m.setting.eq_ignore_ascii_case(OPACITY)).then_some(spec.key.as_str());
    let now = project::value_at(g, &path, setting)?.as_f64()?;
    let far = m.to - m.from;
    (far.abs() > 1e-9).then(|| ((now - m.from) / far).clamp(0.0, 1.0))
}

fn attach(g: &mut Graph, names: &Names, key: &str, m: &Move) -> Result<(), String> {
    let (path, spec) = moved(g, names, m)?;
    let (lo, hi) = spec.range().ok_or_else(|| format!("{} is not a number, so a dial cannot move it", spec.name))?;
    let Some(first) = path.first() else { return take_over(g, key, m, &spec) };
    if g.edge(LOOK, *first).is_none() {
        return Err(format!("{} is not connected to the look", m.block));
    }
    let setting = (!m.setting.eq_ignore_ascii_case(OPACITY)).then_some(spec.key.as_str());
    let link = Link { macro_key: key.to_owned(), from: m.from.clamp(lo, hi), to: m.to.clamp(lo, hi), curve: Curve::Linear };
    if (link.from - link.to).abs() < 1e-9 {
        return Err(format!("{} of {} goes from {} to {}, which moves nothing", spec.key, m.block, m.from, m.to));
    }
    controls::detach(g, &path, setting).map_err(|e| e.to_string())?;
    controls::thread(g, &path, setting, Binding::Link(link)).map_err(|e| e.to_string())
}

/// Makes everything that follows the look's own control `old` follow the dial instead, as if the
/// dial moved that control from one of its ends to the other.
fn take_over(g: &mut Graph, key: &str, m: &Move, old: &ParamSpec) -> Result<(), String> {
    if old.key == key {
        return Err("a dial cannot move itself".into());
    }
    let (Some(a), Some(b)) = (old.to_unit(m.from), old.to_unit(m.to)) else {
        return Err(format!("{} is not a number, so a dial cannot move it", old.name));
    };
    if (a - b).abs() < 1e-9 {
        return Err(format!("{} goes from {} to {}, which moves nothing", old.key, m.from, m.to));
    }
    let targets = controls::targets(g, &old.key);
    if targets.is_empty() {
        return Err(format!("nothing follows \"{}\", or another dial of this panel has taken it over", old.name));
    }
    for t in targets {
        // Where the setting stands at a place of the old control.
        let at = |x: f64| match t.link.curve {
            Curve::Direct => old.from_unit(x).unwrap_or(x),
            c => t.link.from + (t.link.to - t.link.from) * c.apply(x),
        };
        // Over its whole way the old curve still holds; over a part of it a straight line is close.
        let whole = a.min(b) < 1e-9 && a.max(b) > 1.0 - 1e-9 && a < b;
        let curve = if whole && t.link.curve != Curve::Direct { t.link.curve } else { Curve::Linear };
        let link = Link { macro_key: key.to_owned(), from: at(a), to: at(b), curve };
        let setting = t.setting.as_deref();
        controls::detach(g, &t.path, setting).map_err(|e| e.to_string())?;
        controls::thread(g, &t.path, setting, Binding::Link(link)).map_err(|e| e.to_string())?;
    }
    Ok(())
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
    fn a_dial_can_take_over_a_control_the_look_has() {
        let mut g = neodag::stock::graph().expect("stock");
        Command::LookOpen { id: "l.dark_cocoa".into() }.apply(&mut g).expect("open");
        let looks = |g: &Graph| g.node(LOOK).expect("look").settings().iter().map(|m| m.key.clone()).collect::<Vec<_>>();
        let (key, moves) = looks(&g)
            .into_iter()
            .map(|k| (k.clone(), controls::targets(&g, &k)))
            .find(|(k, t)| t.len() > 1 && change::setting(g.node(LOOK).expect("look"), k).is_ok_and(|s| s.range() == Some((0.0, 1.0))))
            .expect("a control that moves several settings");
        let mut there = g.clone();
        Command::BlockValue { path: vec![], setting: Some(key.clone()), value: Some(Value::Num(0.2)) }.apply(&mut there).expect("set");
        let dial = |block: &str, setting: &str| json!({"name": "Evening", "start": 0, "moves": [{"block": block, "setting": setting, "from": 0.2, "to": 0.9}]});
        let mut plan = Plan::read(Some(&json!({"title": "Evening", "dials": [dial("look", &key)]}))).expect("read").expect("some");
        let mut built = g.clone();
        let panel = plan.build(&mut built, &Names::new()).expect("build");
        built.validate().expect("valid");
        assert!(!looks(&built).contains(&key), "the old control would do nothing, so it goes");
        assert_eq!(controls::targets(&built, &panel.dials[0].key).len(), moves.len());
        for t in &moves {
            let value = |g: &Graph| project::value_at(g, &t.path, t.setting.as_deref()).and_then(|v| v.as_f64()).expect("a number");
            assert!((value(&built) - value(&there)).abs() < 1e-6, "{:?}", t.setting);
        }
        // Settled, it stands where the old control stood, and the look stays as it is.
        plan.settle(&g, &Names::new());
        let now = project::value_at(&g, &[], Some(&key)).and_then(|v| v.as_f64()).expect("a number");
        assert!((plan.controls[0].start - (now - 0.2) / 0.7).abs() < 1e-6, "{}", plan.controls[0].start);
        // One control cannot follow two dials.
        let twice = json!({"title": "x", "dials": [dial("look", &key), dial("look", &key)]});
        let twice = Plan::read(Some(&twice)).expect("read").expect("some");
        assert!(twice.build(&mut g.clone(), &Names::new()).unwrap_err().contains("another dial"));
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
