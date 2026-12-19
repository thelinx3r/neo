//! A plug-in pack: every ready-made look of a NeoDAG as PhotoCraft filters, in one folder.
//!
//! PhotoCraft installs every `*.wasm` in its *Additional Plug-ins Folder* (Edit › Preferences ›
//! Plug-ins) at startup and whenever the preference changes, so pointing that preference at a pack
//! installs the whole set at once, and re-making the pack in the same folder updates it.

use neodag::{Graph, NodeId};

use crate::{Error, Exported, PluginMeta, export_checked};

/// One node offered to a pack.
#[derive(Debug)]
pub struct PackItem {
    pub node: NodeId,
    /// The node's name.
    pub name: String,
    /// The file name the plug-in is written under (`neoset-thermal-vision.wasm`).
    pub file: String,
    /// The plug-in, or why the node cannot be one (it needs the whole frame, or more than
    /// PhotoCraft's instruction allowance).
    pub result: Result<Exported, Error>,
}

/// The nodes a pack offers by default: the finished looks and signatures, in library order.
pub fn ready_made(graph: &Graph) -> Vec<NodeId> {
    graph.nodes().filter(|n| matches!(n.family.as_str(), "Look" | "Signature")).map(|n| n.id.clone()).collect()
}

/// The file name of a node's plug-in.
pub fn file_name(node: &str) -> String {
    let stem = node.split_once('.').map_or(node, |(_, rest)| rest);
    let slug: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    format!("neoset-{slug}.wasm")
}

/// Makes a checked plug-in of each of `nodes`. Nodes that cannot become plug-ins are kept in the
/// list with the reason, for the pack's read-me.
pub fn pack(template: &[u8], graph: &Graph, nodes: &[NodeId]) -> Vec<PackItem> {
    nodes
        .iter()
        .filter_map(|id| graph.node(id))
        .map(|n| PackItem {
            node: n.id.clone(),
            name: n.name.clone(),
            file: file_name(&n.id),
            result: export_checked(template, graph, &n.id, PluginMeta::for_node(n)),
        })
        .collect()
}

/// The pack's `READ ME.txt`: how to install it and what is in it.
pub fn read_me(items: &[PackItem]) -> String {
    let made: Vec<&PackItem> = items.iter().filter(|i| i.result.is_ok()).collect();
    let mut s = String::new();
    s.push_str("NeoSet plug-in pack for PhotoCraft, by LINXEN\n");
    s.push_str("==============================================\n\n");
    s.push_str(&format!("{} NeoSet looks as PhotoCraft filter plug-ins.\n\n", made.len()));
    s.push_str("Install all of them at once\n");
    s.push_str("  1. In PhotoCraft, open Edit > Preferences > Plug-ins.\n");
    s.push_str("  2. Turn on \"Use Additional Plug-ins Folder\" and choose this folder.\n");
    s.push_str("  3. The looks appear under Filter > Plug-ins, each with its own settings, a live preview,\n");
    s.push_str("     and the option to keep it as a smart filter.\n");
    s.push_str("Making the pack again in this folder updates every look; PhotoCraft reloads them.\n\n");
    s.push_str("Install one\n");
    s.push_str("  Filter > Plug-ins > Install Plug-in..., then pick its .wasm file.\n\n");
    s.push_str("Every filter has an \"Effect size\" setting: 100% is the look as designed, measured on the\n");
    s.push_str("picture's shorter side, so it looks the same on a small or a large picture.\n\n");
    s.push_str("In this pack\n");
    for i in &made {
        s.push_str(&format!("  {:<34} {}\n", i.name, i.file));
    }
    let left: Vec<&PackItem> = items.iter().filter(|i| i.result.is_err()).collect();
    if !left.is_empty() {
        s.push_str("\nOnly in NeoSet Studio (they cannot run as PhotoCraft plug-ins yet)\n");
        for i in left {
            if let Err(e) = &i.result {
                s.push_str(&format!("  {}: {}\n", i.name, e));
            }
        }
    }
    s
}
