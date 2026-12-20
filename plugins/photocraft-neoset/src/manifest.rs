//! The plug-in manifest PhotoCraft reads (ABI v1), built from a NeoDAG node.
//!
//! This file is also compiled by the crate's build script, for the default payload.

use neodag::{Graph, ParamKind};
use serde_json::{Map, Value as Json, json};

use crate::payload::PluginMeta;

/// The parameter that carries the document scale.
pub const SIZE_KEY: &str = "effect_size";
/// The host's largest overlap.
pub const MAX_OVERLAP: f64 = 256.0;

/// The name a setting has in PhotoCraft (a few names are reserved by the host or by NeoSet).
pub fn host_key(key: &str) -> String {
    if matches!(key, "id" | "layer" | SIZE_KEY) { format!("n_{key}") } else { key.to_owned() }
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

/// The manifest of a plug-in that runs `root`.
pub fn manifest(meta: &PluginMeta, graph: &Graph, root: &str) -> Json {
    let mut params = Map::new();
    for s in graph.node(root).map_or(&[][..], |n| n.settings()) {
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
        params.insert(host_key(&s.key), spec);
    }
    let r = reach(graph, root);
    params.insert(SIZE_KEY.into(), json!({"type": "number", "min": 1, "max": max_size(r), "default": 100}));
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
