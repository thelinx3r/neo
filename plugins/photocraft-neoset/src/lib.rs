//! NeoSet for PhotoCraft: one WebAssembly filter plug-in that can run any NeoDAG node.
//!
//! PhotoCraft runs filter plug-ins in a sandbox (plug-in ABI v1: no imports, fresh instance per
//! band, interleaved `f32` samples). This crate is that plug-in. The node it runs travels in a
//! *payload slot* inside the module ([`payload`]), so NeoSet can export any look, from a single
//! genesis operation to a whole signature, as its own `.wasm` filter without a compiler: it copies
//! this module and writes the node into the slot ([`export`]).
//!
//! Everything here is ordinary safe Rust that also runs natively (and is tested natively); only
//! `abi.rs`, compiled for `wasm32`, declares the exported functions.
//!
//! How NeoDAG maps onto the ABI:
//!
//! * the node's settings (a composite's macros, a genesis operation's parameters) become the
//!   plug-in's parameters, in order; colour settings stay at their defaults;
//! * an extra `effect_size` parameter (a length, 100 by default) carries the document scale: the
//!   host divides length parameters by its preview reduction, so previews show the same sizes as
//!   the final render, and a person can scale every length of the look at once;
//! * `overlap` is the node's reach (how far its output depends on its input), so bands join
//!   without seams: every NeoSet kernel works in absolute canvas coordinates;
//! * nodes that need the whole frame at once (lens distortion, radial blur, mirror, kaleidoscope)
//!   cannot run in bands and are refused at export.

pub mod manifest;
#[cfg(not(target_arch = "wasm32"))]
pub mod measure;
pub mod payload;

#[cfg(target_arch = "wasm32")]
mod abi;

use std::sync::Arc;

use neodag::{Graph, NodeId, ParamKind, ParamSpec, Params, Unit, Value};
use neofx::{Ctx, Image, Renderer};
use serde_json::{Map, Value as Json};

pub use manifest::{MAX_OVERLAP, SIZE_KEY, host_key};
pub use payload::{Payload, PluginMeta, Sections};

/// ABI version implemented.
pub const ABI_VERSION: i32 = 1;

static BLOCK: [u8; payload::CAPACITY] = *include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));

/// The documents this module carries (patched by [`export`]).
pub fn embedded() -> Option<Sections<'static>> {
    // Read through `black_box`: the block is rewritten after compilation, so the optimiser must
    // not fold its build-time contents into the code.
    payload::decode_block(std::hint::black_box(&BLOCK[..]))
}

/// The payload document this module carries.
pub fn embedded_document() -> Option<&'static [u8]> {
    embedded().map(|s| s.payload)
}

/// Why a plug-in call failed. Each maps to a non-zero ABI return code.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The payload is missing or unreadable.
    Payload(String),
    /// A colour mode the plug-in does not process (PSD mode number).
    Mode(u32),
    /// The pixel buffer does not match its description.
    Buffer(String),
    /// The parameters are not valid JSON of the expected shape.
    Params(String),
    /// Rendering failed.
    Render(String),
    /// The node cannot become a plug-in.
    Export(String),
}

impl Error {
    /// The ABI return code.
    pub fn code(&self) -> i32 {
        match self {
            Error::Payload(_) => 2,
            Error::Mode(_) => 3,
            Error::Buffer(_) => 4,
            Error::Params(_) => 5,
            Error::Render(_) => 6,
            Error::Export(_) => 7,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Payload(s) => write!(f, "plug-in payload: {s}"),
            Error::Mode(m) => write!(f, "colour mode {m} is not supported (RGB, indexed, grayscale and duotone are)"),
            Error::Buffer(s) => write!(f, "pixel buffer: {s}"),
            Error::Params(s) => write!(f, "parameters: {s}"),
            Error::Render(s) => write!(f, "render: {s}"),
            Error::Export(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

/// A loaded payload: the node to run and the graph it lives in.
#[derive(Debug)]
pub struct Look {
    pub meta: PluginMeta,
    pub graph: Graph,
    pub root: NodeId,
}

impl Look {
    /// Reads a payload document.
    pub fn from_document(bytes: &[u8]) -> Result<Self, Error> {
        let p: Payload = serde_json::from_slice(bytes).map_err(|e| Error::Payload(e.to_string()))?;
        if p.format != payload::FORMAT || p.version != 1 {
            return Err(Error::Payload(format!("unknown payload {:?} v{}", p.format, p.version)));
        }
        let mut graph = Graph::new();
        if let Some(file) = p.graph {
            neodag::io::merge(&mut graph, file).map_err(|e| Error::Payload(e.to_string()))?;
        }
        if graph.node(&p.root).is_none() {
            return Err(Error::Payload(format!("the node {:?} is not in the payload", p.root)));
        }
        Ok(Self { meta: p.plugin, graph, root: p.root })
    }

    /// The look this module carries.
    pub fn embedded() -> Result<Self, Error> {
        Self::from_document(embedded_document().ok_or_else(|| Error::Payload("no payload block".into()))?)
    }

    fn settings(&self) -> &[ParamSpec] {
        self.graph.node(&self.root).map_or(&[], |n| n.settings())
    }

    /// How far (document pixels, at effect size 100) the output depends on the input.
    pub fn reach(&self) -> f64 {
        manifest::reach(&self.graph, &self.root)
    }

    /// The overlap the host should give each band.
    pub fn overlap(&self) -> u32 {
        manifest::overlap(self.reach())
    }

    /// Largest effect size that still fits the overlap (so bands always join without seams).
    pub fn max_size(&self) -> f64 {
        manifest::max_size(self.reach())
    }

    /// The plug-in manifest (ABI v1).
    pub fn manifest(&self) -> Json {
        manifest::manifest(&self.meta, &self.graph, &self.root)
    }

    /// Filters one band in place: `samples` holds `width × height × channels` interleaved values,
    /// `format` is `depth | alpha << 8 | mode << 16`, `params` the host's JSON.
    pub fn run(&self, samples: &mut [f32], width: usize, height: usize, channels: usize, format: u32, params: &[u8]) -> Result<(), Error> {
        let mode = (format >> 16) & 0xff;
        let alpha = format & (1 << 8) != 0;
        let colour = channels.checked_sub(usize::from(alpha)).ok_or_else(|| Error::Buffer("no channels".into()))?;
        let gray = match (mode, colour) {
            (2 | 3, 3) => false,
            (1 | 8, 1) => true,
            _ => return Err(Error::Mode(mode)),
        };
        let n = width.checked_mul(height).and_then(|p| p.checked_mul(channels)).ok_or_else(|| Error::Buffer("size overflows".into()))?;
        if samples.len() < n || width == 0 || height == 0 {
            return Err(Error::Buffer(format!("{} samples for {width}×{height}×{channels}", samples.len())));
        }
        let p: Map<String, Json> = serde_json::from_slice(params).map_err(|e| Error::Params(e.to_string()))?;
        let img = p.get("_image").cloned().unwrap_or(Json::Null);
        let num = |v: &Json, k: &str, d: f64| v.get(k).and_then(Json::as_f64).unwrap_or(d);
        let scale = (p.get(SIZE_KEY).and_then(Json::as_f64).unwrap_or(100.0) / 100.0).max(1e-3);
        let (x, y) = (num(&img, "x", 0.0) as i64, num(&img, "y", 0.0) as i64);
        let canvas = [num(&img, "canvasWidth", width as f64), num(&img, "canvasHeight", height as f64)];
        let crop = Crop::new(x, y, width, height, num(&img, "overlap", 0.0) as i64, canvas);
        let ctx = Ctx { scale: scale as f32, origin: [x + crop.x0 as i64, y + crop.y0 as i64], canvas, seed: 0 };
        let values = self.values(&p, scale)?;
        let mut px = Vec::with_capacity(crop.w * crop.h);
        for row in samples[..n].chunks_exact(width * channels).skip(crop.y0).take(crop.h) {
            px.extend(row.chunks_exact(channels).skip(crop.x0).take(crop.w).map(|c| {
                let a = if alpha { c[channels - 1] } else { 1.0 };
                if gray { [c[0], c[0], c[0], a] } else { [c[0], c[1], c[2], a] }
            }));
        }
        // One render per band: no cache, so the input needs no content hash.
        let input = Arc::new(Image::with_identity(crop.w, crop.h, px, 0));
        let mut r = Renderer::new(0);
        let out = r.render(&self.graph, &self.root, &values, &input, &ctx).map_err(|e| Error::Render(format!("{e:?}")))?;
        let rows = samples[..n].chunks_exact_mut(width * channels).skip(crop.y0).take(crop.h);
        for (row, o) in rows.zip(out.data.chunks_exact(crop.w)) {
            for (c, o) in row.chunks_exact_mut(channels).skip(crop.x0).zip(o) {
                if gray {
                    c[0] = neofx::color::luma(*o);
                } else {
                    c[..3].copy_from_slice(&o[..3]);
                }
                if alpha {
                    c[channels - 1] = o[3];
                }
            }
        }
        Ok(())
    }
}

impl Look {
    /// The node's settings from the host's parameters.
    fn values(&self, p: &Map<String, Json>, scale: f64) -> Result<Params, Error> {
        let mut values = Params::default();
        for s in self.settings() {
            let Some(v) = p.get(&host_key(&s.key)) else { continue };
            let v = match (&s.kind, v) {
                // Lengths of the node itself arrive already scaled for the preview; the kernels
                // scale them again by the effect size, so hand them over in document units.
                (ParamKind::Number { unit: Unit::Px, .. }, Json::Number(x)) => Value::Num(x.as_f64().unwrap_or(0.0) / scale),
                (_, Json::Number(x)) => Value::Num(x.as_f64().unwrap_or(0.0)),
                (_, Json::Bool(b)) => Value::Bool(*b),
                (_, Json::String(t)) => Value::Text(t.clone()),
                _ => return Err(Error::Params(format!("{} has the wrong type", s.key))),
            };
            values.set(&s.key, v);
        }
        Ok(values)
    }
}

/// The part of a band that is rendered.
///
/// The host pads every band by the overlap and, at the canvas border, fills that padding with
/// copies of the edge pixels. NeoSet's kernels already treat the picture's edge that way, and a
/// chain of them treats every intermediate result that way too, which copied padding cannot
/// reproduce. So padding that lies outside the canvas, beside a band that lies inside it, is left
/// out: the band is rendered exactly as NeoSet renders the whole picture, and bands still join
/// without seams because their inner margins hold real pixels. (Layer content outside the canvas
/// keeps the host's padding, so it is filtered too.)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Crop {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
}

impl Crop {
    fn new(x: i64, y: i64, width: usize, height: usize, overlap: i64, canvas: [f64; 2]) -> Self {
        let axis = |at: i64, len: usize, size: f64| {
            let len = len as i64;
            let size = size as i64;
            let (inner0, inner1) = (at + overlap, at + len - overlap);
            let lo = if inner0 >= 0 { (-at).clamp(0, len) } else { 0 };
            let hi = if inner1 <= size { (size - at).clamp(lo, len) } else { len };
            if hi > lo { (lo as usize, (hi - lo) as usize) } else { (0, len as usize) }
        };
        let (x0, w) = axis(x, width, canvas[0]);
        let (y0, h) = axis(y, height, canvas[1]);
        Self { x0, y0, w, h }
    }
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// A plug-in made by [`export`].
#[derive(Clone, Debug)]
pub struct Exported {
    /// The `.wasm` module.
    pub module: Vec<u8>,
    /// Its manifest, as PhotoCraft will read it.
    pub manifest: Json,
    /// What a person should know before installing it (empty when it runs exactly as in NeoSet).
    pub warnings: Vec<String>,
    /// What it costs to run, when [`export_checked`] measured it.
    #[cfg(not(target_arch = "wasm32"))]
    pub cost: Option<measure::Cost>,
}

/// Makes a PhotoCraft plug-in that runs `root`: a copy of `template` (a module built from this
/// crate) with the node written into its payload slot.
pub fn export(template: &[u8], graph: &Graph, root: &str, meta: PluginMeta) -> Result<Exported, Error> {
    let node = graph.node(root).ok_or_else(|| Error::Export(format!("no node {root:?}")))?;
    if !valid_id(&meta.id) {
        return Err(Error::Export(format!("plug-in id {:?}: use 1-64 characters from A-Z a-z 0-9 . _ -", meta.id)));
    }
    if meta.name.trim().is_empty() || meta.name.chars().count() > 64 {
        return Err(Error::Export("the plug-in name must be 1-64 characters".into()));
    }
    if graph.needs_full_frame(root) {
        let ops: Vec<String> = graph
            .genesis_ops(root)
            .into_iter()
            .filter(|op| neodag::catalog().get(op).is_some_and(|s| s.full_frame))
            .filter_map(|op| neodag::catalog().get(&op).map(|s| s.name.clone()))
            .collect();
        return Err(Error::Export(format!(
            "{} uses {}, which needs the whole frame at once; PhotoCraft plug-ins work in bands",
            node.name,
            ops.join(", ")
        )));
    }
    let graph_file =
        if node.is_genesis() { None } else { Some(neodag::io::bundle(graph, root).map_err(|e| Error::Export(e.to_string()))?) };
    let doc = Payload { format: payload::FORMAT.into(), version: 1, plugin: meta, root: root.to_owned(), graph: graph_file };
    let json = serde_json::to_vec(&doc).map_err(|e| Error::Export(e.to_string()))?;
    // The payload must load, and its manifest must fit the host's limit.
    let look = Look::from_document(&json)?;
    let manifest = look.manifest();
    let manifest_text = manifest.to_string();
    if manifest_text.len() > 64 * 1024 {
        return Err(Error::Export("the plug-in description is over PhotoCraft's 64 KiB limit".into()));
    }
    let mut warnings = Vec::new();
    let reach = look.reach();
    if reach > MAX_OVERLAP {
        warnings.push(format!(
            "{} can reach {reach:.0} px across the picture; PhotoCraft pads each band by at most {MAX_OVERLAP:.0} px, so its longest \
             streaks or blurs may show a faint seam where bands meet",
            node.name
        ));
    }
    let block = payload::encode_block(&json, manifest_text.as_bytes()).map_err(Error::Export)?;
    let at = find_slot(template)?;
    let mut module = template.to_vec();
    module[at..at + payload::CAPACITY].copy_from_slice(&block);
    Ok(Exported {
        module,
        manifest,
        warnings,
        #[cfg(not(target_arch = "wasm32"))]
        cost: None,
    })
}

/// Largest share of PhotoCraft's instruction allowance an exported plug-in may need (the rest is
/// headroom for pictures that cost more than the test bands).
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_BUDGET_SHARE: f64 = 0.9;

/// [`export`], then runs the new plug-in the way PhotoCraft will (same interpreter, same
/// instruction metering) at its default, lowest and highest settings, and refuses it when it
/// would run out of PhotoCraft's instruction allowance. `template` must be a real module built
/// from this crate.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_checked(template: &[u8], graph: &Graph, root: &str, meta: PluginMeta) -> Result<Exported, Error> {
    let mut out = export(template, graph, root, meta)?;
    let settings = extreme_settings(&out.manifest);
    let cost = measure::measure(&out.module, &settings)?;
    let share = cost.budget_share();
    let name = graph.node(root).map_or(root, |n| n.name.as_str());
    if share > MAX_BUDGET_SHARE {
        return Err(Error::Export(format!(
            "{name} needs about {:.0} instructions per pixel, {:.0}% of what PhotoCraft allows a plug-in ({:.0} per RGBA pixel); \
             export a lighter node, or the parts of this one as separate filters",
            cost.per_pixel,
            share * 100.0,
            4.0 * measure::FUEL_PER_SAMPLE
        )));
    }
    if share > MAX_BUDGET_SHARE / 2.0 {
        out.warnings.push(format!(
            "{name} uses {:.0}% of PhotoCraft's allowance on RGBA documents; on grayscale documents (half the samples per pixel) \
             it may run out",
            share * 100.0
        ));
    }
    out.cost = Some(cost);
    Ok(out)
}

/// Host parameter sets to measure: defaults, every setting at its lowest, every one at its highest.
#[cfg(not(target_arch = "wasm32"))]
fn extreme_settings(manifest: &Json) -> Vec<Json> {
    let mut lo = Map::new();
    let mut hi = Map::new();
    for (k, p) in manifest["params"].as_object().into_iter().flatten() {
        let (a, b) = match p["type"].as_str() {
            Some("number" | "int") => (p["min"].clone(), p["max"].clone()),
            Some("bool") => (Json::Bool(false), Json::Bool(true)),
            Some("choice") => {
                let o = p["options"].as_array().cloned().unwrap_or_default();
                (o.first().cloned().unwrap_or(Json::Null), o.last().cloned().unwrap_or(Json::Null))
            }
            _ => continue,
        };
        lo.insert(k.clone(), a);
        hi.insert(k.clone(), b);
    }
    vec![Json::Object(Map::new()), Json::Object(lo), Json::Object(hi)]
}

/// Where the payload block is in a module.
pub fn find_slot(module: &[u8]) -> Result<usize, Error> {
    let hits: Vec<usize> = module.windows(payload::MAGIC.len()).enumerate().filter(|(_, w)| *w == payload::MAGIC).map(|(i, _)| i).collect();
    match hits.as_slice() {
        [at] if module.len() >= at + payload::CAPACITY && payload::decode_block(&module[*at..]).is_some() => Ok(*at),
        [] => Err(Error::Export("the template has no NeoSet payload slot".into())),
        _ => Err(Error::Export("the template's payload slot is damaged or ambiguous".into())),
    }
}

/// The payload a module carries.
pub fn read_payload(module: &[u8]) -> Result<Look, Error> {
    let at = find_slot(module)?;
    Look::from_document(payload::decode_block(&module[at..]).ok_or_else(|| Error::Payload("unreadable slot".into()))?.payload)
}

#[cfg(test)]
mod tests;
