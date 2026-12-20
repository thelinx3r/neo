//! The payload slot: where a NeoDAG node lives inside the plug-in module.
//!
//! The compiled module carries a fixed-size block: [`MAGIC`], the lengths of two documents
//! (little-endian `u32`), the payload document (JSON: the node and what it is built from), the
//! plug-in manifest PhotoCraft reads (JSON, precomputed so loading the plug-in costs nothing), and
//! filler up to [`CAPACITY`]. Exporting a node means finding that block in a copy of the module
//! and writing new documents into it: no compiler is needed, and every exported plug-in runs the
//! same audited code.
//!
//! This file is also compiled by the crate's build script, which writes the default payload.

use serde::{Deserialize, Serialize};

/// Marks the start of the payload block.
pub const MAGIC: &[u8; 16] = b"NEOSET:PAYLOAD:1";
/// Size of the whole block, magic included.
pub const CAPACITY: usize = 512 * 1024;
/// Header bytes before the documents: magic and two lengths.
pub const HEADER: usize = 24;
/// The filler byte (non-zero, so the block is stored in the module rather than zero-initialised).
pub const FILLER: u8 = 0xA5;
/// The `format` field of a payload document.
pub const FORMAT: &str = "neoset-plugin";

/// What the plug-in is called in PhotoCraft.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginMeta {
    /// Reverse-DNS id: 1–64 characters from `A-Z a-z 0-9 . _ -`.
    pub id: String,
    /// The menu label: 1–64 characters.
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
}

impl PluginMeta {
    /// The usual meta of a plug-in made from `node`: a LINXEN id derived from the node's id, the
    /// node's name and description, and this crate's version.
    pub fn for_node(node: &neodag::Node) -> Self {
        let stem: String = node.id.chars().map(|c| if c == '.' || c == '_' { '-' } else { c }).collect();
        let id: String = format!("com.linxen.neoset.{stem}").chars().take(64).collect();
        let name: String = format!("NeoSet · {}", node.name).chars().take(64).collect();
        Self { id, name, version: env!("CARGO_PKG_VERSION").into(), author: "LINXEN".into(), description: node.description.clone() }
    }
}

/// The payload document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Payload {
    pub format: String,
    pub version: u32,
    pub plugin: PluginMeta,
    /// The node the plug-in runs.
    pub root: String,
    /// The root and every composite node it is built from (none for a genesis operation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<neodag::io::GraphFile>,
    /// Render runs of colour-only steps through one lookup table ([`neofx::Renderer::fused`]).
    /// Set by the exporter only for looks whose result it checked against NeoSet's exact render.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fuse: bool,
}

/// The two documents of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sections<'a> {
    pub payload: &'a [u8],
    pub manifest: &'a [u8],
}

/// Lays the documents out as a whole block.
pub fn encode_block(payload: &[u8], manifest: &[u8]) -> Result<Vec<u8>, String> {
    let used = HEADER + payload.len() + manifest.len();
    if used > CAPACITY {
        return Err(format!("the node is {used} bytes as a plug-in payload; the limit is {CAPACITY}"));
    }
    let mut block = vec![FILLER; CAPACITY];
    block[..16].copy_from_slice(MAGIC);
    block[16..20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    block[20..24].copy_from_slice(&(manifest.len() as u32).to_le_bytes());
    block[HEADER..HEADER + payload.len()].copy_from_slice(payload);
    block[HEADER + payload.len()..used].copy_from_slice(manifest);
    Ok(block)
}

/// Reads the documents out of a block.
pub fn decode_block(block: &[u8]) -> Option<Sections<'_>> {
    if block.len() < HEADER || &block[..16] != MAGIC {
        return None;
    }
    let len = |at: usize| u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]) as usize;
    let (p, m) = (len(16), len(20));
    let payload = block.get(HEADER..HEADER.checked_add(p)?)?;
    let manifest = block.get(HEADER + p..(HEADER + p).checked_add(m)?)?;
    Some(Sections { payload, manifest })
}
