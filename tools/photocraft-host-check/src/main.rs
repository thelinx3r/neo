//! Runs NeoSet plug-ins in PhotoCraft's own plug-in host and checks them against NeoSet.
//!
//! The host is the `photocraft-plugins` crate at the PhotoCraft commit pinned in `Cargo.toml`: the
//! same validation, sandbox limits (fuel, memory, no imports) and band-by-band execution PhotoCraft
//! uses for Filter › Plug-ins. For each module it checks that the host accepts it, runs it on a
//! test picture, and compares the result with NeoSet's own renderer on the same picture.
//!
//! ```sh
//! cargo build -p photocraft-neoset --target wasm32-unknown-unknown --profile plugin
//! cargo run --release --manifest-path tools/photocraft-host-check/Cargo.toml -- \
//!     target/wasm32-unknown-unknown/plugin/photocraft_neoset.wasm [--all] [--size 1200x800] [node ...]
//! ```
//!
//! Without node ids it checks the module as built plus a sample of stock nodes; `--all` checks
//! every stock node that runs in bands.

mod cost;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use neodag::{Graph, Params};
use neofx::{Ctx, Image, Renderer};
use photocraft_color::PixelFormat;
use photocraft_geom::Rect;
use photocraft_neoset::{PluginMeta, export, export_checked, measure, read_payload};
use photocraft_plugins::{Limits, Plugin};
use photocraft_raster::Surface;
use serde_json::json;

/// Nodes checked by default: one per family of kernels (tone, colour, neighbourhood, position,
/// seeded noise, glitch) and the signatures.
const SAMPLE: &[&str] = &[
    "m.punch",
    "m.teal_shadows",
    "m.glow",
    "m.vignette",
    "m.grain_fine",
    "m.rgb_split",
    "m.oil",
    "m.newsprint",
    "m.scan_heavy",
    "m.sort_bright",
    "c.teal_orange",
    "c.tape_signal",
    "l.cinema_night",
    "l.vapor_dream",
    "s.neon_noir",
    "x.linxen_odyssey",
];

/// Largest allowed difference, in 8-bit levels (both sides are rounded to 8 bits).
const MAX_LEVELS: i32 = 2;

struct Row {
    label: String,
    overlap: u32,
    ms: f64,
    max_levels: i32,
    mean_levels: f64,
    /// 1 when it fits PhotoCraft's instruction budget; otherwise how many times that budget it needs.
    fuel_factor: u64,
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut module_path = None;
    let mut all = false;
    let mut costs = false;
    let (mut w, mut h) = (960, 640);
    let mut nodes = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--all" => all = true,
            "--cost" => costs = true,
            "--bench" => {
                let path = args.next().unwrap_or_default();
                return cost::bench(&path);
            }
            "--size" => {
                let s = args.next().unwrap_or_default();
                let mut it = s.split('x').filter_map(|v| v.parse::<i32>().ok());
                (w, h) = (it.next().unwrap_or(w).max(8), it.next().unwrap_or(h).max(8));
            }
            _ if a.ends_with(".wasm") => module_path = Some(a),
            _ => nodes.push(a),
        }
    }
    let path = module_path.unwrap_or_else(|| "target/wasm32-unknown-unknown/plugin/photocraft_neoset.wasm".into());
    let template = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!(
                "cannot read {path}: {e} (build it with `cargo build -p photocraft-neoset --target wasm32-unknown-unknown --profile plugin`)"
            );
            return ExitCode::FAILURE;
        }
    };
    let graph = match neodag::stock::graph() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("stock library: {e}");
            return ExitCode::FAILURE;
        }
    };
    if all {
        let in_bands = |id: &str| !graph.unmeasured(id).as_ref().unwrap_or(&graph).needs_full_frame(id);
        nodes = graph.nodes().filter(|n| !n.is_genesis() && in_bands(&n.id)).map(|n| n.id.clone()).collect();
    } else if nodes.is_empty() {
        nodes = SAMPLE.iter().map(|s| (*s).to_owned()).collect();
    }
    if costs {
        return cost_table(&template, &graph, &nodes);
    }
    println!("module {path}: {} bytes; picture {w}×{h} RGBA 8-bit; host limits = PhotoCraft defaults", template.len());
    let picture = picture(w, h);
    let mut rows = Vec::new();
    let mut failures = Vec::new();
    match check(&template, "(as built)", &picture, w, h) {
        Ok(r) => rows.push(r),
        Err(e) => failures.push(format!("(as built): {e}")),
    }
    let mut refused = Vec::new();
    for id in &nodes {
        match export_checked(&template, &graph, id, meta(&graph, id)) {
            Ok(e) => match check(&e.module, id, &picture, w, h) {
                Ok(r) => rows.push(r),
                Err(e) => failures.push(format!("{id}: {e}")),
            },
            // Refusing a node that would run out of PhotoCraft's allowance is the exporter
            // working; the runs below check that the ones it accepts never do.
            Err(e) if e.to_string().contains("instructions per pixel") => refused.push(format!("{id}: {e}")),
            Err(e) => failures.push(format!("{id}: {e}")),
        }
    }
    println!("{:<22} {:>7} {:>9} {:>8} {:>9} {:>9} {:>6}", "node", "overlap", "time ms", "MP/s", "max diff", "mean diff", "budget");
    let mp = f64::from(w) * f64::from(h) / 1e6;
    for r in &rows {
        println!(
            "{:<22} {:>7} {:>9.0} {:>8.2} {:>9} {:>9.3} {:>6}",
            r.label,
            r.overlap,
            r.ms,
            mp / (r.ms / 1e3),
            r.max_levels,
            r.mean_levels,
            if r.fuel_factor == 1 { "ok".to_owned() } else { format!("×{}", r.fuel_factor) }
        );
        if r.max_levels > MAX_LEVELS {
            failures.push(format!("{}: differs from NeoSet by {} levels", r.label, r.max_levels));
        }
        if r.fuel_factor > 1 {
            failures.push(format!("{}: needs {}× PhotoCraft's instruction budget", r.label, r.fuel_factor));
        }
    }
    for r in &refused {
        println!("not exported (over budget) {r}");
    }
    if failures.is_empty() {
        println!(
            "all {} modules loaded, ran within PhotoCraft's default limits and matched NeoSet within {MAX_LEVELS} levels; {} refused at export",
            rows.len(),
            refused.len()
        );
        ExitCode::SUCCESS
    } else {
        for f in &failures {
            eprintln!("FAILED {f}");
        }
        ExitCode::FAILURE
    }
}

fn meta(graph: &Graph, id: &str) -> PluginMeta {
    graph.node(id).map_or_else(
        || PluginMeta { id: "com.linxen.neoset.missing".into(), name: id.into(), version: String::new(), author: String::new(), description: String::new() },
        PluginMeta::for_node,
    )
}

/// Instruction counts for every genesis operation and the chosen nodes, heaviest first.
fn cost_table(template: &[u8], graph: &Graph, nodes: &[String]) -> ExitCode {
    let mut ids: Vec<String> = neodag::catalog().all().iter().filter(|s| !s.full_frame).map(|s| format!("g.{}", s.op)).collect();
    ids.extend(nodes.iter().cloned());
    let mut rows = Vec::new();
    for id in &ids {
        let r = export(template, graph, id, meta(graph, id)).and_then(|e| measure::measure(&e.module, &[])).map_err(|e| e.to_string());
        match r {
            Ok(c) => rows.push((id.clone(), c)),
            Err(e) => eprintln!("{id}: {e}"),
        }
    }
    rows.sort_by(|a, b| b.1.per_pixel.total_cmp(&a.1.per_pixel));
    println!("{:<28} {:>12} {:>10} {:>7}", "node", "per band", "per pixel", "budget");
    for (id, c) in &rows {
        println!("{:<28} {:>12.0} {:>10.0} {:>6.0}%", id, c.per_band, c.per_pixel, c.budget_share() * 100.0);
    }
    ExitCode::SUCCESS
}

/// A test picture: a sky gradient, a sun, hard-edged blocks, fine stripes and a dark corner.
fn picture(w: i32, h: i32) -> Surface {
    let mut s = Surface::new(PixelFormat::RGBA8);
    for y in 0..h {
        let row: Vec<f32> = (0..w)
            .flat_map(|x| {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                let sun = ((u - 0.68).powi(2) + (v - 0.3).powi(2)).sqrt() < 0.09;
                let block = (0.1..0.35).contains(&u) && (0.55..0.9).contains(&v);
                let stripes = (0.45..0.6).contains(&u) && (x / 3) % 2 == 0;
                let mut c = [0.2 + 0.5 * v, 0.35 + 0.3 * (1.0 - v), 0.85 - 0.5 * v];
                if sun {
                    c = [1.0, 0.92, 0.7];
                } else if block {
                    c = [0.8, 0.25 + 0.3 * u, 0.15];
                } else if stripes && v > 0.5 {
                    c = [0.05, 0.05, 0.08];
                }
                let shade = 1.0 - 0.6 * (u * v).powi(3);
                [c[0] * shade, c[1] * shade, c[2] * shade, 1.0]
            })
            .collect();
        s.write_region(Rect::new(0, y, w, y + 1), &row);
    }
    s
}

fn check(module: &[u8], label: &str, picture: &Surface, w: i32, h: i32) -> Result<Row, String> {
    let plugin = Plugin::load(module, Limits::default()).map_err(|e| format!("host refused the module: {e}"))?;
    let canvas = Rect::new(0, 0, w, h);
    // Run under the default limits; when the instruction budget runs out, find out how much more
    // it would need (reported, and counted as a failure).
    let mut fuel_factor = 1;
    let (out, ms) = loop {
        let mut limits = Limits::default();
        limits.fuel_per_sample *= fuel_factor;
        limits.fuel_base *= fuel_factor;
        limits.wall_time_ms *= fuel_factor;
        let p = Plugin::load(module, limits).map_err(|e| format!("host refused the module: {e}"))?;
        let t = Instant::now();
        match p.apply(picture, canvas, None, &json!({})) {
            Ok(out) => break (out, t.elapsed().as_secs_f64() * 1e3),
            Err(e) if e.to_string().contains("budget") && fuel_factor < 64 => fuel_factor *= 2,
            Err(e) => return Err(format!("host run: {e}")),
        }
    };

    // NeoSet's own renderer on the same (8-bit) picture, with the same defaults.
    let look = read_payload(module).map_err(|e| e.to_string())?;
    let src = picture.read_region(canvas);
    let px = src.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    let input = Arc::new(Image::from_pixels(w as usize, h as usize, px));
    let defaults = defaults(&look.graph, &look.root);
    // Lengths follow the picture, as in the plug-in (effect size 100%).
    let ctx = Ctx { scale: look.scale(1.0, [f64::from(w), f64::from(h)]) as f32, ..Ctx::full(&input) };
    let reference = Renderer::new(64 << 20).fused(look.fuse).render(&look.graph, &look.root, &defaults, &input, &ctx).map_err(|e| format!("{e:?}"))?;
    let got = out.read_region(canvas);
    let level = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as i32;
    let (mut max, mut sum) = (0, 0i64);
    for (g, r) in got.chunks_exact(4).zip(&reference.data) {
        for c in 0..4 {
            let d = (level(g[c]) - level(r[c])).abs();
            max = max.max(d);
            sum += i64::from(d);
        }
    }
    let mean = sum as f64 / (got.len().max(1)) as f64;
    Ok(Row { label: label.to_owned(), overlap: plugin.manifest().overlap, ms, max_levels: max, mean_levels: mean, fuel_factor })
}

fn defaults(g: &Graph, root: &str) -> Params {
    Params::defaults(g.node(root).map(|n| n.settings()).unwrap_or(&[]))
}
