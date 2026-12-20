//! The plug-in manifest PhotoCraft reads (ABI v1), built from a NeoDAG node.
//!
//! This file is also compiled by the crate's build script, for the default payload.

use neodag::{Graph, ParamKind, ParamSpec};
use serde_json::{Map, Value as Json, json};

use crate::payload::PluginMeta;

/// The parameter that carries the document scale (PhotoCraft's dialog reads camelCase names as
/// words: "Effect Size").
pub const SIZE_KEY: &str = "effectSize";
/// The host's largest overlap.
pub const MAX_OVERLAP: f64 = 256.0;

/// Parameter names PhotoCraft keeps for itself.
const HOST_KEYS: [&str; 4] = ["id", "layer", "target", "channel"];

/// The names `specs` have in PhotoCraft, in order. PhotoCraft's dialog labels a parameter with its
/// name, reading camelCase as Title Case words, so each setting is named after its English label
/// ("Film Grain Size" is `filmGrainSize`), made unique, and kept clear of the names the host and
/// NeoSet reserve.
pub fn host_keys(specs: &[ParamSpec]) -> Vec<String> {
    let mut taken = vec![SIZE_KEY.to_owned()];
    specs
        .iter()
        .map(|s| {
            let mut k = camel(&s.name);
            if k.is_empty() {
                k = camel(&s.key.replace('_', " "));
            }
            if !k.starts_with(|c: char| c.is_ascii_alphabetic()) {
                k.insert_str(0, "setting");
            }
            if HOST_KEYS.contains(&k.as_str()) {
                k.push_str("Value");
            }
            k.truncate(60);
            let mut unique = k.clone();
            for n in 2.. {
                if !taken.contains(&unique) {
                    break;
                }
                unique = format!("{k}{n}");
            }
            taken.push(unique.clone());
            unique
        })
        .collect()
}

/// `text`'s ASCII words in camelCase ("Film Grain · Size" is `filmGrainSize`).
fn camel(text: &str) -> String {
    let mut out = String::new();
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(if out.is_empty() { first.to_ascii_lowercase() } else { first.to_ascii_uppercase() });
            out.extend(chars.map(|c| c.to_ascii_lowercase()));
        }
    }
    out
}

/// Whether `key` is the macro key of a building-block dial (`dial<block>_<n>`, see `dials`).
pub fn is_dial(key: &str) -> bool {
    key.strip_prefix("dial").and_then(|r| r.split_once('_')).is_some_and(|(b, n)| {
        !b.is_empty() && !n.is_empty() && b.bytes().all(|c| c.is_ascii_digit()) && n.bytes().all(|c| c.is_ascii_digit())
    })
}

/// How far (document pixels, at effect size 100) the output of `root` depends on its input.
pub fn reach(graph: &Graph, root: &str) -> f64 {
    neofx::max_reach(graph, root)
}

/// Canvas sizes, as multiples of NeoSet's reference picture (a 1000-pixel shorter side), that the
/// overlap leaves room for before a far-reaching look is held back. PhotoCraft's bands are one tile
/// row tall and padded by the overlap on every side, so a larger room makes every band slower:
/// 2 keeps lengths true up to a 2000-pixel shorter side (a 3000 × 2000 photo); on larger canvases
/// the longest reaches stop growing at what the overlap carries.
pub const OVERLAP_ROOM: f64 = 2.0;

/// The overlap the host should give each band.
pub fn overlap(reach: f64) -> u32 {
    (reach * OVERLAP_ROOM).clamp(0.0, MAX_OVERLAP).ceil() as u32
}

/// Largest effect size that still fits the overlap (so bands always join without seams).
pub fn max_size(reach: f64) -> f64 {
    if reach <= 1.0 { 1000.0 } else { (100.0 * MAX_OVERLAP / reach).clamp(100.0, 1000.0).floor() }
}

/// The manifest of a plug-in that runs `root`: the node's own settings, then Effect Size, then
/// the dials of its building blocks.
pub fn manifest(meta: &PluginMeta, graph: &Graph, root: &str) -> Json {
    let specs = graph.node(root).map_or(&[][..], |n| n.settings());
    let keys = host_keys(specs);
    let r = reach(graph, root);
    let mut params = Map::new();
    let mut dials = Map::new();
    for (s, key) in specs.iter().zip(keys) {
        let spec = match &s.kind {
            // Lengths follow the canvas (a reduced preview's canvas is reduced too), so none is
            // marked for the host's length scaling.
            ParamKind::Number { min, max, default, .. } => json!({"type": "number", "min": min, "max": max, "default": default}),
            ParamKind::Int { min, max, default, .. } => json!({"type": "int", "min": min, "max": max, "default": default}),
            ParamKind::Bool { default } => json!({"type": "bool", "default": default}),
            ParamKind::Choice { options, default } => json!({"type": "choice", "options": options, "default": default}),
            // PhotoCraft v1 has no colour parameter: colours keep the node's values.
            ParamKind::Color { .. } => continue,
        };
        if is_dial(&s.key) {
            dials.insert(key, spec)
        } else {
            params.insert(key, spec)
        };
    }
    params.insert(SIZE_KEY.into(), json!({"type": "number", "min": 1, "max": max_size(r), "default": 100}));
    params.extend(dials);
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    json!({
        "id": meta.id,
        "name": clip(&meta.name, 64),
        "version": clip(&meta.version, 32),
        "kind": "filter",
        "author": clip(&meta.author, 128),
        "description": clip(&meta.description, 1024),
        "params": params,
        "overlap": overlap(r),
        "area": "content",
    })
}
