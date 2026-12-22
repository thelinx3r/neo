//! The stock NeoDAG: the library of configurations that ships with NeoSet, from micro
//! configurations of single genesis nodes up to signature blends of whole looks.
//!
//! It is plain `.neodag` data (`stock/*.neodag.json`), embedded at build time and checked by
//! the tests below and by `neofx` (which renders every node).

use crate::error::Result;
use crate::graph::{Graph, Node, Origin};
use crate::io;

/// The stock files, in dependency order (each may use nodes of the ones before it).
pub const FILES: &[(&str, &str)] = &[
    ("micro", include_str!("../stock/1-micro.neodag.json")),
    ("components", include_str!("../stock/2-components.neodag.json")),
    ("looks", include_str!("../stock/3-looks.neodag.json")),
    ("signature", include_str!("../stock/4-signature.neodag.json")),
    ("cut-outs", include_str!("../stock/5-cutouts.neodag.json")),
];

/// The genres of the finished looks (each preset's family), in the order a library shows them, with
/// one line about each.
pub const GENRES: [(&str, &str); 10] = [
    ("Signature", "The showpieces: several looks at once, turned all the way up."),
    ("Cut-out & Collage", "The one in front, lifted out: stickers, halos, neon outlines and new worlds behind."),
    ("Film & Memory", "Sun-faded prints, party flashes, darkroom paper and tin plates."),
    ("Cinematic", "Stills from films that were never made: neon rain, last light, first snow."),
    ("Dreamy", "Soft air, petals, stardust and light falling through windows and leaves."),
    ("Fine Art", "Painted, drawn, stitched and engraved, stroke by stroke."),
    ("Poster & Print", "Screen prints, cut paper, torn collage, comics and travel posters."),
    ("Retro Digital", "Pixels, tapes, tubes and neon from the screens we grew up with."),
    ("Dark & Surreal", "Gold-veined stone, mirror worlds, embers and open space."),
    ("Clean Editorial", "Calm, matte, magazine-ready tones with room to breathe."),
];

/// Whether a node is a finished look, rather than a block to build looks from: its family is a
/// genre.
pub fn is_preset(n: &Node) -> bool {
    !n.is_genesis() && GENRES.iter().any(|(g, _)| *g == n.family)
}

/// A graph holding the genesis nodes and the whole stock library.
pub fn graph() -> Result<Graph> {
    let mut g = Graph::new();
    for (_, text) in FILES {
        let file = io::parse(text)?;
        let ids = io::merge(&mut g, file)?;
        for id in ids {
            if let Some(n) = g.node_mut(&id) {
                n.origin = Origin::Stock;
            }
        }
    }
    "NeoDAG stock library".clone_into(&mut g.meta.name);
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_library_loads_and_reaches_several_levels() {
        let g = graph().expect("stock graph");
        g.validate().expect("valid");
        let levels = g.levels();
        let top = levels.values().copied().max().unwrap_or(0);
        assert!(top >= 4, "the stock NeoDAG climbs at least four levels above genesis (got {top})");
        let mut skips = 0;
        for n in g.nodes() {
            let l = levels.get(&n.id).copied().unwrap_or(0);
            for e in n.inputs() {
                if levels.get(&e.source).copied().unwrap_or(0) + 1 < l {
                    skips += 1;
                }
            }
        }
        assert!(skips > 10, "plenty of paths skip levels, so the hierarchy is a true DAG (got {skips})");
    }

    #[test]
    fn every_genre_has_presets_and_every_preset_has_a_handful_of_controls() {
        let g = graph().expect("stock graph");
        for (genre, line) in GENRES {
            assert!(!line.is_empty());
            let n = g.nodes().filter(|n| n.family == genre).count();
            assert!((6..=18).contains(&n), "{genre}: {n}");
        }
        for n in g.nodes().filter(|n| is_preset(n)) {
            assert!((3..=6).contains(&n.settings().len()), "{} has {} controls", n.id, n.settings().len());
            assert!(g.level(&n.id) >= 3, "{} is no more than a block", n.id);
        }
    }

    #[test]
    fn every_stock_composite_has_a_name_tags_and_a_description() {
        let g = graph().expect("stock graph");
        for n in g.composites() {
            assert!(!n.name.is_empty() && !n.tags.is_empty() && !n.description.is_empty(), "{} is under-described", n.id);
            assert!(!n.inputs().is_empty(), "{} is empty", n.id);
        }
    }
}
