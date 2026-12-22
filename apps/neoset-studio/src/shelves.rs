//! How the library is laid out for people: four kinds of things, each on shelves with plain
//! names.
//!
//! | Kind | What it is | In the NeoDAG |
//! |---|---|---|
//! | Preset | a finished look | a genre as its family, or your own of level 3 and up |
//! | Block | a part of a look, made of several effects | more than one input, or level 2 and up |
//! | Effect | one effect, tuned and ready | level 1 with one input |
//! | Basic | a raw tool with every setting | level 0 (genesis) |

use neodag::search::folded;
use neodag::{Category, Node, Origin};

use crate::panels::Facts;

/// What a library node is to the person using it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sort {
    #[default]
    Preset,
    Block,
    Effect,
    Basic,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Preset, Sort::Block, Sort::Effect, Sort::Basic];

    /// What `n`, of this level, is. Ours are what they were made to be, however many levels they
    /// stand on; a node from the person goes by how much is in it.
    pub fn of(n: &Node, level: u32) -> Self {
        match level {
            0 => Sort::Basic,
            _ if neodag::stock::is_preset(n) => Sort::Preset,
            1 if n.inputs().len() < 2 => Sort::Effect,
            1 | 2 => Sort::Block,
            _ if n.origin == Origin::Stock => Sort::Block,
            _ => Sort::Preset,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::Preset => "Preset",
            Sort::Block => "Block",
            Sort::Effect => "Effect",
            Sort::Basic => "Basic",
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Sort::Preset => "Presets",
            Sort::Block => "Blocks",
            Sort::Effect => "Effects",
            Sort::Basic => "Basics",
        }
    }

    /// One line for someone who sees the word for the first time.
    pub fn explain(self) -> &'static str {
        match self {
            Sort::Preset => "Finished looks. Click one to put it on your picture.",
            Sort::Block => "Ready-made parts of looks. Click or drag one into yours.",
            Sort::Effect => "Single effects, already tuned. Click or drag one into your look.",
            Sort::Basic => "The raw tools everything else is made of, with every setting.",
        }
    }
}

/// A stock preset stands on the shelf of its genre.
const GENRES: [(&str, &str); 10] = neodag::stock::GENRES;

/// The person's own presets.
pub const OWN: &str = "Yours";
/// Presets of no genre of ours: from a file, or an older NeoSet.
const MORE: &str = "More looks";

/// The shelf a library node stands on.
pub fn shelf(n: &Node, facts: &Facts) -> &'static str {
    if n.origin != Origin::Stock && !n.is_genesis() {
        return OWN;
    }
    if Sort::of(n, facts.level(&n.id)) != Sort::Preset {
        return facts.category.get(&n.id).copied().flatten().map_or("Other", Category::label);
    }
    GENRES.iter().find(|(g, _)| *g == n.family).map_or(MORE, |(g, _)| g)
}

/// Where a shelf stands among the others.
pub fn shelf_order(name: &str) -> usize {
    if name == OWN {
        return 0;
    }
    if let Some(i) = GENRES.iter().position(|(g, _)| *g == name) {
        return 1 + i;
    }
    if name == MORE {
        return 19;
    }
    20 + Category::ALL.iter().position(|c| c.label() == name).unwrap_or(Category::ALL.len())
}

/// Whether `n` matches every word of `query` by name, tag, family or what it says about itself.
/// British and American spellings find the same things.
pub fn matches(n: &Node, query: &str) -> bool {
    let says = |t: &str, w: &str| folded(t).contains(w);
    folded(query).split_whitespace().all(|w| {
        says(&n.name, w)
            || n.tags.iter().any(|t| says(t, w))
            || says(&n.family, w)
            || says(&n.description, w)
            || n.spec().is_some_and(|s| says(s.category.label(), w))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn every_stock_preset_finds_a_shelf_and_no_shelf_is_a_dumping_ground() {
        let g = neodag::stock::graph().expect("stock");
        let facts = Facts::of(&g);
        let mut count: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for n in g.nodes().filter(|n| Sort::of(n, facts.level(&n.id)) == Sort::Preset) {
            count.entry(shelf(n, &facts)).or_default().push(&n.name);
        }
        assert_eq!(count.len(), GENRES.len(), "{count:?}");
        assert!(!count.contains_key(MORE), "{count:?}");
        assert!(count.values().all(|v| v.len() <= 20), "{count:?}");
    }

    #[test]
    fn a_block_stands_where_it_is_for_and_one_tool_is_an_effect() {
        let g = neodag::stock::graph().expect("stock");
        let facts = Facts::of(&g);
        let place = |id: &str| {
            let n = g.node(id).expect("node");
            (Sort::of(n, facts.level(id)), shelf(n, &facts))
        };
        assert_eq!(place("c.neon_night"), (Sort::Block, "Color"));
        assert_eq!(place("c.neon_tubing").0, Sort::Block, "several tools at once are a block, also at the first level");
        assert_eq!(place("m.dusk_ramp"), (Sort::Effect, "Color"));
        for n in g.nodes() {
            let one = Sort::of(n, facts.level(&n.id)) >= Sort::Effect;
            assert_eq!(one, crate::glyphs::is_one(&g, n), "{}: only what is one tool shows as a sign", n.id);
            assert_ne!(shelf(n, &facts), "Other", "{}", n.id);
        }
    }

    #[test]
    fn search_takes_every_word_in_any_order() {
        let g = neodag::stock::graph().expect("stock");
        let n = g.node("l.cyber_neon").expect("node");
        assert!(matches(n, "neon cyber") && matches(n, "city") && !matches(n, "neon watercolor"));
    }

    #[test]
    fn search_takes_both_spellings() {
        let g = neodag::stock::graph().expect("stock");
        let n = g.node("l.watercolour_journal").expect("node");
        assert!(matches(n, "Watercolour") && matches(n, "watercolor"));
    }
}
