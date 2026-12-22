//! How the library is laid out for people: four kinds of things, each on shelves with plain
//! names.
//!
//! | Kind | What it is | Level in the NeoDAG |
//! |---|---|---|
//! | Preset | a finished look | 3 and up |
//! | Block | a part of a look, made of several effects | 2 |
//! | Effect | one effect, tuned and ready | 1 |
//! | Basic | a raw tool with every setting | 0 (genesis) |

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

    pub fn of_level(level: u32) -> Self {
        match level {
            0 => Sort::Basic,
            1 => Sort::Effect,
            2 => Sort::Block,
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

/// A shelf of presets: its name and the tags that put a preset on it.
struct Shelf {
    name: &'static str,
    tags: &'static [&'static str],
}

/// The shelves of finished looks, in the order they are tried: the first with a matching tag
/// (looked up tag by tag, the preset's most telling tag first) holds the preset.
const SHELVES: [Shelf; 11] = [
    Shelf { name: "Cut-out and collage", tags: &["cutout", "collage", "sticker", "scrapbook", "subject", "fashion"] },
    Shelf {
        name: "Neon and night",
        tags: &["neon", "cyberpunk", "night", "noir", "electric", "futuristic", "festival", "starry", "retro", "vaporwave", "synth", "80s"],
    },
    Shelf {
        name: "Film and memory",
        tags: &[
            "film",
            "analog",
            "instant",
            "old",
            "darkroom",
            "sepia",
            "antique",
            "toy",
            "cinema",
            "cinematic",
            "editorial",
            "flash",
            "infrared",
            "duotone",
        ],
    },
    Shelf {
        name: "Drawing and painting",
        tags: &[
            "charcoal",
            "graphite",
            "pencil",
            "ink",
            "watercolour",
            "oil",
            "painting",
            "impasto",
            "pointillism",
            "sketchbook",
            "woodcut",
            "linocut",
            "engraving",
            "drawing",
            "pen",
            "museum",
            "notebook",
        ],
    },
    Shelf {
        name: "Print and paper",
        tags: &[
            "print",
            "zine",
            "poster",
            "halftone",
            "letterpress",
            "silkscreen",
            "comic",
            "photocopy",
            "receipt",
            "stencil",
            "paper",
            "blueprint",
            "pop",
            "ascii",
            "type",
            "map",
        ],
    },
    Shelf {
        name: "Glitch and signal",
        tags: &[
            "glitch",
            "vhs",
            "corrupted",
            "signal",
            "static",
            "interference",
            "ghost",
            "shattered",
            "sort",
            "broken",
            "tape",
            "datamosh",
            "pulse",
        ],
    },
    Shelf {
        name: "Screens and pixels",
        tags: &["pixels", "pixel", "crt", "led", "screen", "dither", "terminal", "console", "lcd", "hud", "scope", "thermal"],
    },
    Shelf {
        name: "Glass, light and metal",
        tags: &["glass", "crystal", "prism", "stained", "chrome", "mercury", "holographic", "foil", "sparkle", "rainbow", "gem"],
    },
    Shelf { name: "Textile and surface", tags: &["knit", "tapestry", "stitch", "embroidery", "mosaic", "woven", "moss", "fibre"] },
    Shelf {
        name: "Bent and unreal",
        tags: &[
            "planet",
            "kaleidoscope",
            "whirlpool",
            "melt",
            "op",
            "spiral",
            "concentric",
            "dispersion",
            "miniature",
            "dream",
            "surreal",
            "dreamscape",
            "psychedelic",
            "liquid",
        ],
    },
    Shelf { name: "More looks", tags: &[] },
];

/// The person's own presets.
pub const OWN: &str = "Yours";
/// Flagship looks made of several others.
pub const SIGNATURE: &str = "Signature collection";

/// The shelf a library node stands on.
pub fn shelf(n: &Node, facts: &Facts) -> &'static str {
    let sort = Sort::of_level(facts.level(&n.id));
    if n.origin != Origin::Stock && !n.is_genesis() {
        return OWN;
    }
    if sort != Sort::Preset {
        return facts.category.get(&n.id).copied().flatten().map_or("Other", Category::label);
    }
    if facts.level(&n.id) > 3 || n.family == "Signature" {
        return SIGNATURE;
    }
    for t in &n.tags {
        if let Some(s) = SHELVES.iter().find(|s| s.tags.contains(&t.as_str())) {
            return s.name;
        }
    }
    "More looks"
}

/// Where a shelf stands among the others.
pub fn shelf_order(name: &str) -> usize {
    if name == OWN {
        return 0;
    }
    if let Some(i) = SHELVES.iter().position(|s| s.name == name) {
        return 1 + i;
    }
    if name == SIGNATURE {
        return 19;
    }
    20 + Category::ALL.iter().position(|c| c.label() == name).unwrap_or(Category::ALL.len())
}

/// Whether `n` matches every word of `query` (already in lower case) by name, tag, family or what
/// it says about itself.
pub fn matches(n: &Node, query: &str) -> bool {
    query.split_whitespace().all(|w| {
        n.name.to_lowercase().contains(w)
            || n.tags.iter().any(|t| t.contains(w))
            || n.family.to_lowercase().contains(w)
            || n.description.to_lowercase().contains(w)
            || n.spec().is_some_and(|s| s.category.label().to_lowercase().contains(w))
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
        for n in g.nodes().filter(|n| facts.level(&n.id) >= 3) {
            count.entry(shelf(n, &facts)).or_default().push(&n.name);
        }
        assert!(count.len() >= 9, "{count:?}");
        assert!(count.get("More looks").is_none_or(|v| v.len() <= 4), "{count:?}");
        assert!(count.values().all(|v| v.len() <= 20), "{count:?}");
    }

    #[test]
    fn search_takes_every_word_in_any_order() {
        let g = neodag::stock::graph().expect("stock");
        let n = g.node("l.cyber_neon").expect("node");
        assert!(matches(n, "neon cyber") && matches(n, "city") && !matches(n, "neon watercolour"));
    }
}
