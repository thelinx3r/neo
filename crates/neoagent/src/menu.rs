//! The library as text: what the model can choose from.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use neodag::project;
use neodag::{Graph, Node, Origin, ParamKind, ParamSpec};

/// One setting: its key, what it takes and what it starts at.
pub fn setting_line(s: &ParamSpec) -> String {
    let mut out = s.key.clone();
    match &s.kind {
        ParamKind::Number { min, max, default, unit, .. } => {
            let _ = write!(out, " {min}..{max}{} = {}", unit.suffix(), short(*default));
        }
        ParamKind::Int { min, max, default, unit } => {
            let _ = write!(out, " {min}..{max}{} whole = {default}", unit.suffix());
        }
        ParamKind::Bool { default } => {
            let _ = write!(out, " on/off = {}", if *default { "on" } else { "off" });
        }
        ParamKind::Choice { options, default } => {
            let _ = write!(out, " one of {} = {default}", options.join("/"));
        }
        ParamKind::Color { default } => {
            let _ = write!(out, " color = {}", s.show(&neodag::Value::Color(*default)));
        }
    }
    if !s.help.is_empty() {
        let _ = write!(out, " ({})", s.help.trim_end_matches('.'));
    }
    out
}

fn short(x: f64) -> String {
    let t = format!("{x:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Whether a library node is an item people and the model can pick (not a preset's private part).
pub fn is_item(n: &Node) -> bool {
    !project::is_project(&n.id) && n.part_of.is_none()
}

/// The built-in library: whole looks first, then the blocks to build with, then the basic effects.
///
/// The same library always gives the same text, byte for byte, so providers can cache it.
pub fn stock(g: &Graph) -> String {
    let levels = g.levels();
    let mut looks = String::new();
    let mut blocks: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut basics: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for n in g.nodes().filter(|n| is_item(n) && matches!(n.origin, Origin::Stock | Origin::Genesis)) {
        if n.is_genesis() {
            basics.entry(n.family.as_str()).or_default().push(format!("{} {}", n.id, n.description));
        } else if is_look(n, levels.get(&n.id).copied().unwrap_or(0)) {
            let _ = writeln!(looks, "{}", item_line(n));
        } else {
            blocks.entry(n.family.as_str()).or_default().push(item_line(n));
        }
    }
    let mut out = String::from("## Whole looks (start from one, or use one as a block)\n");
    out.push_str(&looks);
    for (title, group) in [("Blocks", &blocks), ("Basic effects (for exact work; ask look_closer for their settings)", &basics)] {
        let _ = writeln!(out, "\n## {title}");
        for (family, lines) in group {
            let _ = writeln!(out, "### {family}\n{}", lines.join("\n"));
        }
    }
    out
}

fn is_look(n: &Node, level: u32) -> bool {
    matches!(n.id.split('.').next(), Some("l" | "s" | "x")) || (!matches!(n.id.split('.').next(), Some("m" | "c")) && level >= 3)
}

/// The presets the person made or brought in, as one line each.
pub fn own(g: &Graph) -> Vec<String> {
    g.nodes()
        .filter(|n| is_item(n) && !n.is_genesis() && n.origin != Origin::Stock)
        .map(|n| item_line(n).chars().take(200).collect())
        .take(80)
        .collect()
}

/// `m.brighten Brighten: Opens up the exposure… [amount 0.4]`; a setting without a value runs from
/// 0 to 1 and starts at 0.5.
fn item_line(n: &Node) -> String {
    let mut out = format!("{} {}", n.id, n.name);
    if !n.description.is_empty() {
        let _ = write!(out, ": {}", n.description.trim_end_matches('.').replace('\n', " "));
    }
    let dials: Vec<String> = n
        .settings()
        .iter()
        .filter(|s| !s.key.starts_with(project::VIA))
        .take(6)
        .map(|s| match (&s.kind, s.default_value().as_f64(), s.range()) {
            // What most settings are is said once, before the library.
            (_, Some(x), Some((lo, hi))) if (lo, hi) == (0.0, 1.0) && (x - 0.5).abs() < 1e-9 => s.key.clone(),
            (_, Some(x), Some((lo, hi))) if (lo, hi) == (0.0, 1.0) => format!("{} {}", s.key, short(x)),
            (_, Some(x), Some((lo, hi))) => format!("{} {} of {lo}..{hi}", s.key, short(x)),
            (ParamKind::Color { .. }, ..) => format!("{} (color)", s.key),
            (ParamKind::Bool { .. }, ..) => format!("{} (on/off)", s.key),
            _ => format!("{} (option)", s.key),
        })
        .collect();
    if !dials.is_empty() {
        let _ = write!(out, " [{}]", dials.join(", "));
    }
    out
}

/// Everything about one library item: its settings and what it is made of.
pub fn sheet(g: &Graph, id: &str) -> Option<String> {
    let n = g.node(id).filter(|n| is_item(n))?;
    let mut out = format!("{} {}: {}\n", n.id, n.name, n.description);
    for s in n.settings() {
        let _ = writeln!(out, "  {}", setting_line(s));
    }
    if !n.inputs().is_empty() {
        let how = if n.mode() == neodag::Mode::Mix { "in parallel" } else { "in sequence" };
        let parts: Vec<String> = n.inputs().iter().map(|e| e.source.clone()).collect();
        let _ = writeln!(out, "  made of, {how}: {}", parts.join(", "));
    }
    Some(out)
}

fn words(s: &str) -> BTreeSet<String> {
    neodag::search::folded(s).split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.len() > 1).map(str::to_owned).collect()
}

/// The library items whose id, name or tags come closest to `what`: rare words count most, and an
/// item of the kind the id asks for (`m.`, `l.`) comes before others.
pub fn closest(g: &Graph, what: &str, count: usize) -> Vec<String> {
    let wanted = words(what);
    let kind = what.split_once('.').map(|(k, _)| k);
    let items: Vec<(&Node, BTreeSet<String>)> = g
        .nodes()
        .filter(|n| is_item(n))
        .map(|n| {
            let mut have = words(&n.id);
            have.extend(words(&n.name));
            (n, have)
        })
        .collect();
    let near = |a: &str, b: &str| a == b || (a.len() > 3 && b.len() > 3 && (b.starts_with(a) || a.starts_with(b)));
    let weight: BTreeMap<&String, f32> = wanted
        .iter()
        .map(|w| {
            let holders = items.iter().filter(|(_, have)| have.iter().any(|b| near(w, b))).count();
            (w, (items.len() as f32 / holders.max(1) as f32).ln())
        })
        .collect();
    let mut scored: Vec<(f32, &str)> = items
        .iter()
        .filter_map(|(n, have)| {
            let score: f32 = weight
                .iter()
                .map(|(w, x)| {
                    if have.iter().any(|b| near(w, b)) {
                        x * 3.0
                    } else if n.tags.contains(w) {
                        *x
                    } else {
                        0.0
                    }
                })
                .sum();
            let same_kind = kind.is_some_and(|k| n.id.split_once('.').is_some_and(|(o, _)| o == k));
            (score > 0.0).then_some((if same_kind { score * 1.3 } else { score }, n.id.as_str()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
    scored.into_iter().take(count).map(|(_, id)| id.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_names_every_stock_item_once_and_stays_the_same() {
        let g = neodag::stock::graph().expect("stock");
        let text = stock(&g);
        assert_eq!(text, stock(&g.clone()));
        for n in g.nodes().filter(|n| is_item(n)) {
            let lines = text.lines().filter(|l| l.split(' ').next() == Some(n.id.as_str())).count();
            assert_eq!(lines, 1, "{}", n.id);
        }
        assert!(text.len() < 90_000, "{}", text.len());
    }

    #[test]
    fn a_wrong_id_finds_its_neighbours() {
        let g = neodag::stock::graph().expect("stock");
        assert!(closest(&g, "m.film_vignette", 5).iter().any(|i| i == "m.vignette"), "{:?}", closest(&g, "m.film_vignette", 5));
    }
}
