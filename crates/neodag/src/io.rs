//! The `.neodag` file format: UTF-8 JSON, versioned, holding composite nodes only (genesis nodes
//! come from the catalog of the reading program, so files stay small and forward-compatible).
//!
//! ```json
//! {"format": "neodag", "version": 1, "meta": {"name": "My looks"},
//!  "nodes": [{"id": "user.warm", "name": "Warm", "kind": "composite", "mode": "chain",
//!             "macros": [{"key": "strength", "name": "Strength", "type": "number", "min": 0, "max": 1, "default": 0.5}],
//!             "inputs": [{"source": "g.white_balance", "values": {"temperature": {"macro": "strength", "from": 0, "to": 0.8}}}]}]}
//! ```

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::graph::{Graph, Meta, Node, NodeId};

/// The format tag.
pub const FORMAT: &str = "neodag";
/// The version this crate writes; it reads this and every earlier one.
pub const VERSION: u32 = 1;
/// Largest file read (8 MiB).
pub const MAX_BYTES: usize = 8 << 20;
/// Most composite nodes in a file.
pub const MAX_NODES: usize = 20_000;

/// A file on disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub meta: Meta,
    pub nodes: Vec<Node>,
}

/// Writes the composite nodes of `graph` (all of them, or only `only`).
pub fn to_file(graph: &Graph, only: Option<&BTreeSet<NodeId>>) -> GraphFile {
    let order = graph.topo_order();
    let nodes = order
        .iter()
        .filter_map(|id| graph.node(id))
        .filter(|n| !n.is_genesis())
        .filter(|n| only.is_none_or(|s| s.contains(&n.id)))
        .cloned()
        .collect();
    GraphFile { format: FORMAT.to_owned(), version: VERSION, meta: graph.meta.clone(), nodes }
}

/// `to_file` as pretty JSON.
pub fn to_json(graph: &Graph, only: Option<&BTreeSet<NodeId>>) -> String {
    serde_json::to_string_pretty(&to_file(graph, only)).unwrap_or_default()
}

/// A node and every composite node it is built from: the smallest file that reproduces it.
pub fn bundle(graph: &Graph, root: &str) -> Result<GraphFile> {
    if graph.node(root).is_none() {
        return Err(Error::NoNode(root.to_owned()));
    }
    let mut ids = graph.descendants(root);
    ids.insert(root.to_owned());
    let mut f = to_file(graph, Some(&ids));
    root.clone_into(&mut f.meta.name);
    Ok(f)
}

/// Parses a file into a new graph (catalog genesis nodes plus the file's nodes), checking every
/// invariant. Paths without an id get one.
pub fn from_json(text: &str) -> Result<Graph> {
    let file = parse(text)?;
    let mut g = Graph::new();
    g.meta = file.meta.clone();
    merge(&mut g, file)?;
    Ok(g)
}

/// Parses and checks the envelope of a file.
pub fn parse(text: &str) -> Result<GraphFile> {
    if text.len() > MAX_BYTES {
        return Err(Error::File(format!("file is {} bytes (limit {MAX_BYTES})", text.len())));
    }
    let file: GraphFile = serde_json::from_str(text).map_err(|e| Error::File(e.to_string()))?;
    if file.format != FORMAT {
        return Err(Error::File(format!("not a NeoDAG file (format {:?})", file.format)));
    }
    if file.version == 0 || file.version > VERSION {
        return Err(Error::File(format!("version {} is newer than this program reads ({VERSION})", file.version)));
    }
    if file.nodes.len() > MAX_NODES {
        return Err(Error::File(format!("{} nodes (limit {MAX_NODES})", file.nodes.len())));
    }
    Ok(file)
}

/// Adds (or replaces, by id) the file's nodes in `graph`. All or nothing: on error the graph is
/// unchanged.
pub fn merge(graph: &mut Graph, file: GraphFile) -> Result<Vec<NodeId>> {
    let mut next = graph.clone();
    let mut ids = Vec::new();
    for mut n in file.nodes {
        if n.is_genesis() || n.id.starts_with("g.") {
            return Err(Error::File(format!("{}: genesis nodes are not stored in files", n.id)));
        }
        if let Some(inputs) = n.inputs_mut() {
            for e in inputs.iter_mut() {
                e.id = 0;
            }
        }
        ids.push(n.id.clone());
        next.raw_insert(n);
    }
    next.reseat_edge_counter();
    // Give every path a fresh id (files may come from anywhere, so ids are not trusted).
    for id in &ids {
        let count = next.node(id).map(|n| n.inputs().len()).unwrap_or(0);
        for i in 0..count {
            let fresh = next.fresh_edge_id();
            if let Some(e) = next.node_mut(id).and_then(|n| n.inputs_mut()).and_then(|v| v.get_mut(i)) {
                e.id = fresh;
            }
        }
    }
    next.validate()?;
    *graph = next;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Edge, Mode};

    #[test]
    fn a_file_round_trips_and_a_cyclic_file_is_refused() {
        let mut g = Graph::new();
        let mut a = Node::composite("t.a", "A", Mode::Chain);
        if let Some(i) = a.inputs_mut() {
            i.push(Edge::to("g.blur").set("radius", 2.0));
        }
        g.insert(a).expect("insert");
        let text = to_json(&g, None);
        let back = from_json(&text).expect("parse");
        assert_eq!(back.node("t.a").map(|n| n.inputs().len()), Some(1));

        let cyclic = r#"{"format":"neodag","version":1,"nodes":[
            {"id":"x.a","name":"A","kind":"composite","inputs":[{"source":"x.b"}]},
            {"id":"x.b","name":"B","kind":"composite","inputs":[{"source":"x.a"}]}]}"#;
        assert!(matches!(from_json(cyclic), Err(Error::Cycle { .. })));
        let future = r#"{"format":"neodag","version":99,"nodes":[]}"#;
        assert!(from_json(future).is_err());
    }
}
