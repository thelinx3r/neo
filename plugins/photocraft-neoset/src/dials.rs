//! Building-block dials: the settings of the blocks a look is made of, offered as extra settings
//! in PhotoCraft's filter dialog.
//!
//! A look's own macros are the few big dials its author chose. In NeoSet's studio a designer can
//! also open each building block and tune it; in PhotoCraft the plug-in dialog is the only place
//! to do that, so an exported look also carries, after its own settings, each block's opacity and
//! every number the look leaves fixed on that block ("Film Grain Opacity", "Film Grain Size", …).
//!
//! The dials are ordinary macros of the exported root, linked one-to-one to the values its paths
//! carried: at their defaults the plug-in renders exactly the look as designed, and every check an
//! export runs (reach, instruction budget at the lowest and highest settings, colour-run fusion)
//! sees them like any other setting. Settings the look already drives from one of its own macros
//! are left to that macro; switches, choices and colours stay as designed (a link carries numbers
//! only, and PhotoCraft's plug-in dialog has no colour field).

use std::collections::BTreeMap;

use neodag::{Binding, Curve, Graph, Link, NodeId, ParamKind, ParamSpec, Params, Scale, Value};

/// PhotoCraft's limit on the settings of one plug-in.
pub const MAX_PARAMS: usize = 64;

/// How far the dials may stretch the look's reach. The reach sets the band overlap, which every
/// band of every render pays for, so a dial's range stops where its blur or shift would need more
/// than half again the overlap of the look as designed.
pub const REACH_GROWTH: f64 = 1.5;

/// Settings that get no dial of their own: twice the value is four times the work, and one such dial at
/// its end would keep a whole look out of PhotoCraft. A look's own settings still reach them.
const HEAVY: &[&str] = &["grow"];

pub use crate::manifest::is_dial;

/// How deep into the hierarchy dials go: the look's blocks, their blocks, and theirs.
pub const MAX_DEPTH: usize = 3;

/// One dial before it is placed: the path to the setting it turns, and its specification.
struct Candidate {
    /// Edge index at each level, from the root down.
    path: Vec<usize>,
    /// The composite at each level: `parents[0]` is the root, `parents[k]` holds edge `path[k]`.
    parents: Vec<NodeId>,
    /// The setting on the last edge, or `None` for that edge's opacity.
    setting: Option<String>,
    spec: ParamSpec,
}

/// `graph` with dials added to `root` for the settings of its building blocks, down to `depth`
/// levels, as many as PhotoCraft's dialog has room for: the look's blocks first (their opacities,
/// then their settings), then the blocks inside them, taking from each block in turn so every
/// part of the look gets some.
pub fn with_dials(graph: &Graph, root: &str, depth: usize) -> Graph {
    let mut g = graph.clone();
    let Some(node) = graph.node(root) else { return g };
    if node.is_genesis() || depth == 0 {
        return g;
    }
    let own = node.settings().iter().filter(|s| !matches!(s.kind, ParamKind::Color { .. })).count();
    // The look's own settings and the effect size come first.
    let room = MAX_PARAMS.saturating_sub(own + 1);
    let mut chosen = Vec::new();
    for level in candidates(graph, root, depth.min(MAX_DEPTH)) {
        if chosen.len() >= room {
            break;
        }
        chosen.extend(level.into_iter().take(room - chosen.len()));
    }
    // In the dialog, each block's dials sit together: its opacity, its settings, then the blocks
    // inside it.
    chosen.sort_by(|a, b| (&a.path, a.setting.is_some()).cmp(&(&b.path, b.setting.is_some())));
    let mut made = BTreeMap::<(NodeId, Vec<usize>, Option<String>), String>::new();
    let mut per_block = BTreeMap::<usize, usize>::new();
    for c in &chosen {
        let n = per_block.entry(c.path[0]).or_default();
        let root_key = format!("dial{}_{n}", c.path[0]);
        *n += 1;
        place(&mut g, c, root_key, &mut made);
    }
    hold_reach(&mut g, graph, root);
    g
}

/// The dials `root` could offer, one list per level of priority: the look's blocks' opacities,
/// their settings, then for each deeper level its settings and its opacities, each taken from the
/// look's blocks in turn.
fn candidates(graph: &Graph, root: &str, depth: usize) -> Vec<Vec<Candidate>> {
    struct Site {
        path: Vec<usize>,
        parents: Vec<NodeId>,
        names: Vec<String>,
    }
    let mut levels = Vec::new();
    let mut frontier = vec![Site { path: Vec::new(), parents: vec![root.to_owned()], names: Vec::new() }];
    for d in 1..=depth {
        let mut next = Vec::new();
        let (mut opacities, mut settings) = (Vec::new(), Vec::new());
        for site in &frontier {
            let Some(parent) = site.parents.last().and_then(|p| graph.node(p)) else { continue };
            let mut seen = BTreeMap::<String, usize>::new();
            for (i, e) in parent.inputs().iter().enumerate().filter(|(_, e)| e.enabled) {
                let Some(child) = graph.node(&e.source) else { continue };
                let name = e.label.clone().filter(|l| !l.trim().is_empty()).unwrap_or_else(|| child.name.clone());
                // A block used twice is told apart by a number ("Grain", "Grain 2").
                let uses = seen.entry(name.clone()).or_default();
                *uses += 1;
                let block = if *uses > 1 { format!("{name} {uses}") } else { name };
                let mut path = site.path.clone();
                path.push(i);
                let mut names = site.names.clone();
                names.push(block);
                let label = place_name(&names);
                if let Binding::Const(Value::Num(o)) = &e.opacity {
                    let spec = ParamSpec::number("", &format!("{label} Opacity"), 0.0, 100.0, (o * 100.0).clamp(0.0, 100.0))
                        .help(&format!("How much of {} shows (100 = fully)", names.last().map_or("", String::as_str)));
                    opacities.push((path[0], Candidate { path: path.clone(), parents: site.parents.clone(), setting: None, spec }));
                }
                for s in child.settings().iter().filter(|s| !HEAVY.contains(&s.key.as_str())) {
                    let current = match e.values.get(&s.key) {
                        Some(Binding::Link(_)) => continue,
                        Some(Binding::Const(v)) => v.as_f64(),
                        None => s.default_value().as_f64(),
                    };
                    let Some(x) = current else { continue };
                    let kind = match &s.kind {
                        ParamKind::Number { min, max, unit, .. } => {
                            ParamKind::Number { min: min.min(x), max: max.max(x), default: x, unit: *unit, scale: Scale::Linear }
                        }
                        ParamKind::Int { min, max, unit, .. } => {
                            let x = x.round() as i64;
                            ParamKind::Int { min: (*min).min(x), max: (*max).max(x), default: x, unit: *unit }
                        }
                        _ => continue,
                    };
                    let mut spec = ParamSpec::number("", &format!("{label} {}", s.name), 0.0, 1.0, 0.0);
                    spec.kind = kind;
                    spec.help.clone_from(&s.help);
                    let c = Candidate { path: path.clone(), parents: site.parents.clone(), setting: Some(s.key.clone()), spec };
                    settings.push((path[0], c));
                }
                if !child.is_genesis() {
                    let mut parents = site.parents.clone();
                    parents.push(e.source.clone());
                    next.push(Site { path, parents, names });
                }
            }
        }
        if d == 1 {
            levels.push(opacities.into_iter().map(|(_, c)| c).collect());
            levels.push(settings.into_iter().map(|(_, c)| c).collect());
        } else {
            levels.push(in_turn(settings));
            levels.push(in_turn(opacities));
        }
        frontier = next;
    }
    levels
}

/// Where a dial is, from the names of the blocks on its path: the two innermost ("Neon Tubes
/// Bloom"), or one when the inner block only repeats the end of the outer one's name ("Fine
/// Scanlines" for its Scanlines step).
fn place_name(names: &[String]) -> String {
    match names {
        [.., outer, inner] => {
            let (o, i) = (outer.to_lowercase(), inner.to_lowercase());
            if o.ends_with(&i) { outer.clone() } else { format!("{outer} {inner}") }
        }
        [one] => one.clone(),
        [] => String::new(),
    }
}

/// Candidates taken from each of the look's blocks in turn (keyed by that block's index).
fn in_turn(items: Vec<(usize, Candidate)>) -> Vec<Candidate> {
    let mut groups = BTreeMap::<usize, std::collections::VecDeque<Candidate>>::new();
    for (block, c) in items {
        groups.entry(block).or_default().push_back(c);
    }
    let mut out = Vec::new();
    while groups.values().any(|q| !q.is_empty()) {
        for q in groups.values_mut() {
            out.extend(q.pop_front());
        }
    }
    out
}

/// Adds the dial `c` as macro `root_key` of the root, threaded down to its setting through a
/// macro on each block in between (`made` remembers those, so a block's setting reached by two
/// paths is threaded once and each path sets it on its own).
fn place(g: &mut Graph, c: &Candidate, root_key: String, made: &mut BTreeMap<(NodeId, Vec<usize>, Option<String>), String>) {
    let Some((lo, hi)) = c.spec.range() else { return };
    let mut inner: Option<String> = None;
    for k in (0..c.path.len()).rev() {
        let at = (c.parents[k].clone(), c.path[k..].to_vec(), c.setting.clone());
        if k > 0
            && let Some(key) = made.get(&at)
        {
            inner = Some(key.clone());
            continue;
        }
        let Some(n) = g.node_mut(&c.parents[k]) else { return };
        let key = if k == 0 {
            root_key.clone()
        } else {
            let taken: Vec<String> = n.settings().iter().map(|s| s.key.clone()).collect();
            (0..).map(|i| format!("dial{}_{i}", c.path[k])).find(|k| !taken.contains(k)).unwrap_or_default()
        };
        let Some(edge) = n.inputs_mut().and_then(|inputs| inputs.get_mut(c.path[k])) else { return };
        match (&inner, &c.setting) {
            (Some(below), _) => {
                edge.values.insert(below.clone(), Binding::Link(Link { macro_key: key.clone(), from: lo, to: hi, curve: Curve::Linear }));
            }
            (None, Some(setting)) => {
                edge.values.insert(setting.clone(), Binding::Link(Link { macro_key: key.clone(), from: lo, to: hi, curve: Curve::Linear }));
            }
            // An opacity dial reads 0-100; the path's opacity is 0-1.
            (None, None) => edge.opacity = Binding::Link(Link { macro_key: key.clone(), from: 0.0, to: 1.0, curve: Curve::Linear }),
        }
        let mut spec = c.spec.clone();
        spec.key.clone_from(&key);
        if let Some(m) = n.macros_mut() {
            m.push(spec);
        }
        if k > 0 {
            made.insert(at, key.clone());
        }
        inner = Some(key);
    }
}

/// How far a look whose reach is `base` may reach with its dials turned: half again as far (a few
/// pixels for a short reach), and never past the host's largest band overlap unless the look as
/// designed already does.
pub fn allowed_reach(base: f64) -> f64 {
    (base * REACH_GROWTH).max(base + 4.0).min(crate::MAX_OVERLAP.max(base))
}

/// Narrows the dials whose extremes would stretch the look's reach past [`REACH_GROWTH`] times
/// the reach of the look as designed (the band overlap), keeping each dial's default.
fn hold_reach(g: &mut Graph, original: &Graph, root: &str) {
    let allowed = allowed_reach(neofx::max_reach(original, root));
    let Some(specs) = g.node(root).map(|n| n.settings().to_vec()) else { return };
    let defaults = Params::defaults(&specs);
    for (i, s) in specs.iter().enumerate().filter(|(_, s)| is_dial(&s.key)) {
        let Some((lo, hi)) = s.range() else { continue };
        let d = s.default_value().as_f64().unwrap_or(lo);
        let reach_at = |g: &Graph, x: f64| {
            let mut v = defaults.clone();
            v.set(&s.key, Value::Num(x));
            neofx::reach(g, root, &v)
        };
        let mut narrowed = (lo, hi);
        for (end, far) in [(0, lo), (1, hi)] {
            if reach_at(g, far) <= allowed {
                continue;
            }
            // The farthest value toward this end that keeps the reach within bounds.
            let (mut ok, mut bad) = (d, far);
            for _ in 0..24 {
                let mid = (ok + bad) / 2.0;
                if reach_at(g, mid) <= allowed { ok = mid } else { bad = mid }
            }
            if end == 0 { narrowed.0 = nice(ok, d) } else { narrowed.1 = nice(ok, d) }
        }
        if narrowed != (lo, hi) {
            set_range(g, root, i, narrowed);
        }
    }
    // Dials on several blocks of a chain add up: draw all of them in until the whole fits.
    for _ in 0..20 {
        if neofx::max_reach(g, root) <= allowed {
            break;
        }
        let Some(specs) = g.node(root).map(|n| n.settings().to_vec()) else { return };
        for (i, s) in specs.iter().enumerate().filter(|(_, s)| is_dial(&s.key)) {
            let Some((lo, hi)) = s.range() else { continue };
            let d = s.default_value().as_f64().unwrap_or(lo);
            let (mut a, mut b) = (lo, hi);
            for (at, far) in [(&mut a, lo), (&mut b, hi)] {
                let mut v = Params::defaults(&specs);
                v.set(&s.key, Value::Num(far));
                if neofx::reach(g, root, &v) > neofx::reach(g, root, &Params::defaults(&specs)) {
                    *at = nice(d + (far - d) * 0.7, d);
                }
            }
            if (a, b) != (lo, hi) {
                set_range(g, root, i, (a, b));
            }
        }
    }
}

/// `x` rounded toward `toward` to two significant digits of their distance, so a narrowed range
/// ends on a number a person can read (5.5, not 5.593333).
fn nice(x: f64, toward: f64) -> f64 {
    let span = (x - toward).abs();
    if span <= 0.0 || !span.is_finite() {
        return x;
    }
    let step = 10f64.powf(span.log10().floor() - 1.0);
    let r = toward + ((x - toward) / step).trunc() * step;
    // Clean decimal digits (0.1 steps print as 5.5, not 5.500000000000001).
    let places = (-step.log10().round()).max(0.0) as i32;
    let k = 10f64.powi(places);
    (r * k).round() / k
}

/// Sets the range of the `i`-th macro of `root` (a setting's dial: opacities never reach) and
/// re-links its path so the macro still sets the same value at every position.
fn set_range(g: &mut Graph, root: &str, i: usize, (lo, hi): (f64, f64)) {
    let Some(n) = g.node_mut(root) else { return };
    let Some(spec) = n.macros_mut().and_then(|m| m.get_mut(i)) else { return };
    match &mut spec.kind {
        ParamKind::Number { min, max, .. } => (*min, *max) = (lo, hi),
        ParamKind::Int { min, max, .. } => (*min, *max) = (lo.ceil() as i64, hi.floor() as i64),
        _ => return,
    }
    let Some((lo, hi)) = spec.range() else { return };
    let key = spec.key.clone();
    for e in n.inputs_mut().into_iter().flatten() {
        let targets = e.values.values_mut().chain(std::iter::once(&mut e.opacity));
        for b in targets {
            if let Binding::Link(l) = b
                && l.macro_key == key
            {
                (l.from, l.to) = (lo, hi);
            }
        }
    }
}
