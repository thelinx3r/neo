//! The look as text: every block with its handle, its settings, and what it does to the picture.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use neodag::project::{self, LOOK, LOOSE, VIA};
use neodag::{Binding, BlendMode, EdgeId, Graph, MaskSource, Mode, Node, Value, controls};

use crate::measure::Touch;
use crate::menu;

/// What each block of the look, by its path id, does to the picture it gets.
pub type Touches = BTreeMap<EdgeId, Touch>;

/// Most lines an outline takes.
const MAX_LINES: usize = 90;

/// The whole look: its controls, then its blocks in the order they run.
pub fn look(g: &Graph, touches: &Touches) -> String {
    let Some(look) = g.node(LOOK) else { return "There is no look yet.".into() };
    let mut out = format!("Look \"{}\"", look.name);
    if let Some(base) = project::origin(g) {
        let _ = write!(out, ", opened from {} ({})", base.id, base.name);
    }
    if look.inputs().is_empty() {
        out.push_str(". It has no blocks: the photo shows as it is.\n");
        return out;
    }
    out.push_str(if look.mode() == Mode::Mix { ". Its blocks run in parallel" } else { ". Its blocks run in sequence" });
    if let Some(Value::Num(x)) = project::value_at(g, &[], None)
        && x < 0.995
    {
        let _ = write!(out, ", all at opacity {}", short(x));
    }
    out.push_str(".\n");
    let dials: Vec<String> =
        look.settings().iter().take(24).map(|m| format!("{} \"{}\" {}", m.key, m.name, plain(&m.default_value()))).collect();
    if !dials.is_empty() {
        let _ = writeln!(out, "Controls (set them with block \"look\"): {}", dials.join("; "));
    }
    let mut lines = 0;
    for e in look.inputs() {
        block(g, &[e.id], 0, touches.get(&e.id), &mut lines, &mut out);
    }
    if let Some(loose) = g.node(LOOSE).filter(|n| !n.inputs().is_empty()) {
        let _ = writeln!(out, "({} more blocks are put aside and change nothing)", loose.inputs().len());
    }
    out
}

/// One block and what is inside it, with everything that can be set.
pub fn closer(g: &Graph, path: &[EdgeId]) -> Option<String> {
    if path.is_empty() {
        return Some(look(g, &Touches::new()));
    }
    let mut out = String::new();
    block(g, path, 0, None, &mut 0, &mut out);
    let p = project::locate(g, path)?;
    for s in p.node.settings().iter().filter(|s| !s.key.starts_with(VIA)) {
        let _ = writeln!(out, "  can set {}", menu::setting_line(s));
    }
    if let Some((e, inner)) = project::wrapped_effect(g, p.node) {
        for s in inner.settings().iter().filter(|s| is_free(p.node, e, &s.key)) {
            let _ = writeln!(out, "  can set {}", menu::setting_line(s));
        }
    }
    let base = p.node.based_on.as_deref().and_then(|b| g.node(b)).unwrap_or(p.node);
    if !base.description.is_empty() {
        let _ = writeln!(out, "  {}", base.description);
    }
    Some(out)
}

fn short(x: f64) -> String {
    let t = format!("{x:.3}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.to_owned() }
}

/// A value the way the model writes it back.
fn plain(v: &Value) -> String {
    match v {
        Value::Num(x) => short(*x),
        Value::Bool(b) => if *b { "on" } else { "off" }.into(),
        Value::Text(t) => t.clone(),
        Value::Color(c) => {
            let [r, g, b] = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
            format!("#{r:02x}{g:02x}{b:02x}")
        }
    }
}

/// Whether a setting of the effect inside `block` is worth telling: not one that the block's own
/// setting of that name hides, nor one that another of the block's settings moves.
fn is_free(block: &Node, inner: &neodag::Edge, key: &str) -> bool {
    let shadowed = || block.settings().iter().any(|s| s.key == key);
    let moved = || matches!(inner.values.get(key), Some(Binding::Link(l)) if !l.macro_key.starts_with(VIA));
    !key.starts_with(VIA) && !shadowed() && !moved()
}

fn block(g: &Graph, path: &[EdgeId], depth: usize, touch: Option<&Touch>, lines: &mut usize, out: &mut String) {
    let Some(p) = project::locate(g, path) else { return };
    if *lines >= MAX_LINES {
        if *lines == MAX_LINES {
            out.push_str("… more inside: look_closer at a block to see it\n");
        }
        *lines += 1;
        return;
    }
    *lines += 1;
    let single = project::is_single(g, p.node);
    let _ = write!(out, "{}#{} {}", "  ".repeat(depth), p.edge.id, p.name());
    let source = if p.node.is_genesis() { Some(p.node.id.as_str()) } else { p.node.based_on.as_deref() };
    if let Some(id) = source {
        let _ = write!(out, " [{id}]");
    }
    if !p.edge.enabled {
        out.push_str(" OFF");
    }
    if let Some(t) = touch {
        let _ = write!(out, " ({})", t.line());
    }
    let follows = |path: &[EdgeId], key: Option<&str>| {
        controls::trace(g, path, key)
            .and_then(|l| g.node(LOOK)?.settings().iter().find(|m| m.key == l.macro_key).map(|m| format!(" (follows \"{}\")", m.name)))
    };
    let mut facts: Vec<String> = Vec::new();
    let by = follows(path, None);
    if p.strength < 0.995 || by.is_some() {
        facts.push(format!("opacity {}{}", short(f64::from(p.strength)), by.unwrap_or_default()));
    }
    if p.edge.blend != BlendMode::Normal {
        facts.push(format!("blend {}", p.edge.blend.label().to_ascii_lowercase()));
    }
    if let Some(m) = p.edge.mask {
        let by = match m.source {
            MaskSource::Luma => Some("brightness"),
            MaskSource::Saturation => Some("colorfulness"),
            MaskSource::Radial => Some("distance"),
            MaskSource::Subject => None,
        };
        facts.push(match by {
            Some(by) => {
                format!("only where {by} is {}{}..{}", if m.invert { "not " } else { "" }, short(f64::from(m.lo)), short(f64::from(m.hi)))
            }
            None => format!("only the {}", if m.invert { "background" } else { "subject" }),
        });
    }
    let mut set = |path: &[EdgeId], told: &dyn Fn(&str) -> bool| {
        let Some(p) = project::locate(g, path) else { return };
        for s in p.node.settings().iter().filter(|s| told(&s.key)) {
            let Some(v) = p.values.0.get(&s.key) else { continue };
            let by = follows(path, Some(&s.key));
            // Inside a group only what was chosen matters; the rest are defaults.
            if depth == 0 || by.is_some() || p.edge.values.contains_key(&s.key) {
                facts.push(format!("{} {}{}", s.key, plain(v), by.unwrap_or_default()));
            }
        }
    };
    set(path, &|k| !k.starts_with(VIA));
    if let Some((e, _)) = project::wrapped_effect(g, p.node) {
        set(&[path, &[e.id]].concat(), &|k| is_free(p.node, e, k));
    }
    if !facts.is_empty() {
        let _ = write!(out, ": {}", facts.join(", "));
    }
    if !single {
        out.push_str(if p.node.mode() == Mode::Mix { " | in parallel:" } else { " | in sequence:" });
    }
    out.push('\n');
    if !single && depth < 3 {
        for e in p.node.inputs() {
            block(g, &[path, &[e.id]].concat(), depth + 1, None, lines, out);
        }
    }
}
