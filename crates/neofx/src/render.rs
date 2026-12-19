//! Rendering a NeoDAG node onto an image, with a cache that makes live tweaking cheap.
//!
//! Every intermediate result is cached under a key made of the node's *structure* (its paths,
//! values and everything below it), the values it was given, the input's identity and the
//! context. Changing one value deep in a stack re-renders only what depends on it: the steps
//! before it in a chain come straight from the cache.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use neodag::hash::Fnv;
use neodag::{Binding, Graph, Mask, MaskSource, Mode, NodeKind, ParamKind, ParamSpec, Params, resolve, resolve_opacity};

use crate::blend;
use crate::color::{luma, saturation};
use crate::image::{Ctx, Image};
use crate::ops;
use crate::par;

/// Why a render failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderError {
    NoNode(String),
    NoKernel(String),
    TooDeep,
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::NoNode(n) => write!(f, "no node {n:?}"),
            RenderError::NoKernel(op) => write!(f, "no kernel for operation {op:?}"),
            RenderError::TooDeep => write!(f, "the graph is too deep to render"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Deepest nesting rendered (the graph is acyclic; this only bounds pathological files).
pub const MAX_DEPTH: usize = 512;

/// A renderer with a byte-bounded, least-recently-used cache.
#[derive(Debug)]
pub struct Renderer {
    cache: HashMap<u64, Arc<Image>>,
    order: VecDeque<u64>,
    bytes: usize,
    budget: usize,
    pub hits: u64,
    pub misses: u64,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new(512 << 20)
    }
}

impl Renderer {
    /// A renderer whose cache holds at most `budget` bytes of pixels.
    pub fn new(budget: usize) -> Self {
        Self { cache: HashMap::new(), order: VecDeque::new(), bytes: 0, budget, hits: 0, misses: 0 }
    }

    /// Empties the cache.
    pub fn clear(&mut self) {
        self.cache.clear();
        self.order.clear();
        self.bytes = 0;
    }

    /// Bytes of pixels held.
    pub fn cached_bytes(&self) -> usize {
        self.bytes
    }

    /// Renders node `id` with `values` (a genesis node's parameters, or a composite node's macro
    /// values; missing keys take their defaults) onto `input`.
    pub fn render(&mut self, graph: &Graph, id: &str, values: &Params, input: &Arc<Image>, ctx: &Ctx) -> Result<Arc<Image>, RenderError> {
        self.render_hashed(graph, &structure_hashes_of(graph, id), id, values, input, ctx)
    }

    /// [`Renderer::render`] with the graph's [`structure_hashes`] computed once by the caller (for
    /// many renders of an unchanged graph).
    pub fn render_hashed(
        &mut self,
        graph: &Graph,
        hashes: &BTreeMap<String, u64>,
        id: &str,
        values: &Params,
        input: &Arc<Image>,
        ctx: &Ctx,
    ) -> Result<Arc<Image>, RenderError> {
        let node = graph.node(id).ok_or_else(|| RenderError::NoNode(id.to_owned()))?;
        let mut full = Params::defaults(node.settings());
        for (k, v) in &values.0 {
            if let Some(spec) = node.settings().iter().find(|s| &s.key == k)
                && let Ok(c) = spec.coerce(v)
            {
                full.set(k, c);
            }
        }
        let ctx_hash = ctx_hash(ctx);
        self.eval(graph, hashes, ctx_hash, id, &full, input.clone(), ctx, 0)
    }

    fn eval(
        &mut self,
        g: &Graph,
        hs: &BTreeMap<String, u64>,
        ch: u64,
        id: &str,
        values: &Params,
        input: Arc<Image>,
        ctx: &Ctx,
        depth: usize,
    ) -> Result<Arc<Image>, RenderError> {
        if depth > MAX_DEPTH {
            return Err(RenderError::TooDeep);
        }
        let node = g.node(id).ok_or_else(|| RenderError::NoNode(id.to_owned()))?;
        let mut h = Fnv::new();
        h.write_u64(hs.get(id).copied().unwrap_or(0));
        h.write_u64(values.fingerprint());
        h.write_u64(input.fp);
        h.write_u64(ch);
        let key = h.finish();
        if let Some(img) = self.cache.get(&key) {
            self.hits += 1;
            return Ok(img.clone());
        }
        self.misses += 1;
        let out = match &node.kind {
            NodeKind::Genesis { op } => {
                let k = ops::kernel(op).ok_or_else(|| RenderError::NoKernel(op.clone()))?;
                let mut o = k(&input, values, ctx);
                sanitize(&mut o, &input);
                o.fp = key;
                Arc::new(o)
            }
            NodeKind::Composite { mode, inputs, macros } => {
                let mut result = input.clone();
                for e in inputs.iter().filter(|e| e.enabled) {
                    let child = g.node(&e.source).ok_or_else(|| RenderError::NoNode(e.source.clone()))?;
                    let opacity = resolve_opacity(e, macros, values);
                    if opacity <= 0.0 {
                        continue;
                    }
                    let cv = resolve(child, e, macros, values);
                    let base = match mode {
                        Mode::Chain => result.clone(),
                        Mode::Mix => input.clone(),
                    };
                    let layer = self.eval(g, hs, ch, &e.source, &cv, base.clone(), ctx, depth + 1)?;
                    result = if e.blend == neodag::BlendMode::Normal && opacity >= 1.0 && e.mask.is_none() {
                        layer
                    } else {
                        Arc::new(composite(&result, &layer, &base, e.blend, opacity, e.mask.as_ref(), ctx))
                    };
                }
                result
            }
        };
        self.put(key, out.clone());
        Ok(out)
    }

    fn put(&mut self, key: u64, img: Arc<Image>) {
        let size = img.data.len() * 16;
        if size > self.budget {
            return;
        }
        if self.cache.insert(key, img).is_none() {
            self.order.push_back(key);
            self.bytes += size;
        }
        while self.bytes > self.budget {
            let Some(old) = self.order.pop_front() else { break };
            if let Some(x) = self.cache.remove(&old) {
                self.bytes = self.bytes.saturating_sub(x.data.len() * 16);
            }
        }
    }
}

/// Replaces NaN or infinite samples with the input's (a kernel must never poison what follows).
fn sanitize(out: &mut Image, input: &Image) {
    if out.data.len() != input.data.len() {
        out.data.resize(input.data.len(), [0.0; 4]);
        out.width = input.width;
        out.height = input.height;
    }
    for (o, i) in out.data.iter_mut().zip(&input.data) {
        for c in 0..4 {
            if !o[c].is_finite() {
                o[c] = i[c];
            }
        }
        o[3] = o[3].clamp(0.0, 1.0);
    }
}

/// How much of a path applies at one pixel of its base.
fn mask_weight(m: &Mask, ctx: &Ctx, x: usize, y: usize, p: [f32; 4]) -> f32 {
    let v = match m.source {
        MaskSource::Luma => luma(p),
        MaskSource::Saturation => saturation(p),
        MaskSource::Radial => {
            let (u, v) = ctx.uv(x, y);
            ((((u - 0.5) * 2.0).powi(2) + ((v - 0.5) * 2.0).powi(2)).sqrt() / std::f64::consts::SQRT_2) as f32
        }
    };
    m.weight(v)
}

/// Composites `layer` over `below` with a blend mode, an opacity and an optional mask measured on
/// `base` (what the path was applied to).
pub fn composite(
    below: &Image,
    layer: &Image,
    base: &Image,
    mode: neodag::BlendMode,
    opacity: f32,
    mask: Option<&Mask>,
    ctx: &Ctx,
) -> Image {
    let w = below.width;
    let data = par::build(w, below.height, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let a = match mask {
                Some(m) => opacity * mask_weight(m, ctx, x, y, base.data[i]),
                None => opacity,
            };
            *o = blend::composite(mode, below.data[i], layer.data[i], a);
        }
    });
    let mut h = Fnv::new();
    h.write_u64(below.fp);
    h.write_u64(layer.fp);
    h.write_u64(u64::from(opacity.to_bits()));
    h.write_str(mode.label());
    if let Some(m) = mask {
        h.write_str(&format!("{m:?}"));
    }
    Image { width: below.width, height: below.height, data, fp: h.finish() }
}

fn ctx_hash(ctx: &Ctx) -> u64 {
    let mut h = Fnv::new();
    h.write(&ctx.scale.to_bits().to_le_bytes());
    h.write(&ctx.origin[0].to_le_bytes());
    h.write(&ctx.origin[1].to_le_bytes());
    h.write(&ctx.canvas[0].to_bits().to_le_bytes());
    h.write(&ctx.canvas[1].to_bits().to_le_bytes());
    h.write_u64(ctx.seed);
    h.finish()
}

/// A hash of every node's structure: what it is, and recursively everything it is built from.
pub fn structure_hashes(g: &Graph) -> BTreeMap<String, u64> {
    let mut memo = BTreeMap::new();
    for id in g.topo_order() {
        let h = node_hash(g, &id, &memo);
        memo.insert(id, h);
    }
    memo
}

/// [`structure_hashes`] of `root` and the nodes it is built from only (what rendering `root`
/// needs; cheaper on a large graph).
pub fn structure_hashes_of(g: &Graph, root: &str) -> BTreeMap<String, u64> {
    let mut memo = BTreeMap::new();
    // Post-order walk: a node is hashed once everything it is built from has been.
    let mut stack = vec![(root.to_owned(), false)];
    while let Some((id, ready)) = stack.pop() {
        if memo.contains_key(&id) || stack.len() > 1 << 16 {
            continue;
        }
        let Some(n) = g.node(&id) else { continue };
        if ready {
            let h = node_hash(g, &id, &memo);
            memo.insert(id, h);
        } else {
            let pending: Vec<String> = n.inputs().iter().map(|e| e.source.clone()).filter(|s| !memo.contains_key(s)).collect();
            stack.push((id, true));
            stack.extend(pending.into_iter().map(|s| (s, false)));
        }
    }
    memo
}

fn node_hash(g: &Graph, id: &str, memo: &BTreeMap<String, u64>) -> u64 {
    let Some(n) = g.node(id) else { return 0 };
    let mut h = Fnv::new();
    match &n.kind {
        NodeKind::Genesis { op } => {
            h.write_str("genesis");
            h.write_str(op);
        }
        NodeKind::Composite { mode, inputs, macros } => {
            h.write_str("composite");
            h.write_str(match mode {
                Mode::Chain => "chain",
                Mode::Mix => "mix",
            });
            h.write_u64(macros.len() as u64);
            for m in macros {
                hash_spec(&mut h, m);
            }
            for e in inputs {
                h.write_u64(memo.get(&e.source).copied().unwrap_or(0));
                h.write_str(&e.source);
                h.write_u64(e.values.len() as u64);
                for (k, b) in &e.values {
                    h.write_str(k);
                    hash_binding(&mut h, b);
                }
                hash_binding(&mut h, &e.opacity);
                h.write_u64(e.blend as u64);
                match &e.mask {
                    None => h.write(&[0]),
                    Some(m) => {
                        h.write(&[1, m.source as u8, u8::from(m.invert)]);
                        for v in [m.lo, m.hi, m.soft] {
                            h.write(&v.to_bits().to_le_bytes());
                        }
                    }
                }
                h.write(&[u8::from(e.enabled)]);
            }
        }
    }
    h.finish()
}

// Structure hashes write values' bits directly: formatting numbers as text would cost more than
// the rest of setting up a render (it shows in the interpreted plug-in).

fn hash_binding(h: &mut Fnv, b: &Binding) {
    match b {
        Binding::Const(v) => {
            h.write(&[0]);
            v.hash_into(h);
        }
        Binding::Link(l) => {
            h.write(&[1, l.curve as u8]);
            h.write_str(&l.macro_key);
            h.write_u64(l.from.to_bits());
            h.write_u64(l.to.to_bits());
        }
    }
}

fn hash_spec(h: &mut Fnv, s: &ParamSpec) {
    h.write_str(&s.key);
    match &s.kind {
        ParamKind::Number { min, max, default, unit, scale } => {
            h.write(&[1, *unit as u8, *scale as u8]);
            for v in [min, max, default] {
                h.write_u64(v.to_bits());
            }
        }
        ParamKind::Int { min, max, default, unit } => {
            h.write(&[2, *unit as u8]);
            for v in [min, max, default] {
                h.write_u64(*v as u64);
            }
        }
        ParamKind::Bool { default } => h.write(&[3, u8::from(*default)]),
        ParamKind::Choice { options, default } => {
            h.write(&[4]);
            for o in options {
                h.write_str(o);
            }
            h.write_str(default);
        }
        ParamKind::Color { default } => {
            h.write(&[5]);
            for v in default {
                h.write(&v.to_bits().to_le_bytes());
            }
        }
    }
}

/// How far (document pixels) the output of `id` with `values` depends on its input.
pub fn reach(g: &Graph, id: &str, values: &Params) -> f64 {
    reach_inner(g, id, values, 0)
}

fn reach_inner(g: &Graph, id: &str, values: &Params, depth: usize) -> f64 {
    let Some(n) = g.node(id) else { return 0.0 };
    if depth > MAX_DEPTH {
        return 0.0;
    }
    match &n.kind {
        NodeKind::Genesis { .. } => {
            let Some(spec) = n.spec() else { return 0.0 };
            spec.reach.fixed + spec.reach.terms.iter().map(|(k, f)| f * values.num(k).abs()).sum::<f64>()
        }
        NodeKind::Composite { mode, inputs, macros } => {
            let parts = inputs.iter().filter(|e| e.enabled).filter_map(|e| {
                let child = g.node(&e.source)?;
                Some(reach_inner(g, &e.source, &resolve(child, e, macros, values), depth + 1))
            });
            match mode {
                Mode::Chain => parts.sum(),
                Mode::Mix => parts.fold(0.0, f64::max),
            }
        }
    }
}

/// The largest reach of `id` over its macros' minimum, default and maximum values.
pub fn max_reach(g: &Graph, id: &str) -> f64 {
    let Some(n) = g.node(id) else { return 0.0 };
    let specs = n.settings().to_vec();
    let mut best = reach(g, id, &Params::defaults(&specs));
    for t in [0.0, 1.0] {
        let mut v = Params::defaults(&specs);
        for s in &specs {
            if let Some(x) = s.from_unit(t) {
                v.set(&s.key, neodag::Value::Num(x));
            }
        }
        best = best.max(reach(g, id, &v));
    }
    best
}
