//! Writes the default payload: the LINXEN Signature look from the stock NeoDAG, so the module built
//! from this crate is itself a working plug-in (and the template every export patches).

#[path = "src/manifest.rs"]
mod manifest;
#[path = "src/payload.rs"]
mod payload;

use std::path::PathBuf;

const ROOT: &str = "s.linxen_signature";

fn main() {
    println!("cargo::rerun-if-changed=src/payload.rs");
    println!("cargo::rerun-if-changed=src/manifest.rs");
    println!("cargo::rerun-if-changed=../../crates/neodag/stock");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into())).join("payload.bin");
    match default_block() {
        Ok(block) => {
            if let Err(e) = std::fs::write(&out, block) {
                println!("cargo::error=writing {}: {e}", out.display());
            }
        }
        Err(e) => println!("cargo::error=default NeoSet payload: {e}"),
    }
}

fn default_block() -> Result<Vec<u8>, String> {
    let g = neodag::stock::graph().map_err(|e| e.to_string())?;
    let node = g.node(ROOT).ok_or("the default node is missing from the stock library")?;
    let meta = payload::PluginMeta {
        id: "com.linxen.neoset.linxen-signature".into(),
        name: format!("NeoSet · {}", node.name),
        version: env!("CARGO_PKG_VERSION").into(),
        author: "LINXEN".into(),
        description: node.description.clone(),
    };
    let doc = payload::Payload {
        format: payload::FORMAT.into(),
        version: 1,
        plugin: meta.clone(),
        root: ROOT.into(),
        graph: Some(neodag::io::bundle(&g, ROOT).map_err(|e| e.to_string())?),
    };
    let json = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    let manifest = manifest::manifest(&meta, &g, ROOT).to_string();
    let block = payload::encode_block(&json, manifest.as_bytes())?;
    // The block must read back as written.
    match payload::decode_block(&block) {
        Some(s) if s.payload == json.as_slice() && s.manifest == manifest.as_bytes() => Ok(block),
        _ => Err("the payload block does not read back".into()),
    }
}
