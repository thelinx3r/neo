//! Measures how far each main control of the presets reaches on real pictures: a control that barely
//! changes the picture from one end to the other looks broken to whoever moves it.
//!
//! `cargo run --release -p neofx --features files --example control_reach -- SIDE NODES PICTURE… [--strips DIR]`
//!
//! `NODES` is as in `picture_sheet`: ids with commas, or `*` for every preset. For each control it prints
//! the mean change in percent on the picture where it does the most: from end to end, and from the
//! preset as designed down to the lowest and up to the highest setting. With `--strips`, that picture at
//! the lowest, designed and highest setting is written side by side. A gray `NAME-subject.png` beside a
//! picture `NAME.…`, white where the subject is, is its subject.

use std::path::Path;
use std::sync::Arc;

use neodag::{Graph, Params, Value, io, stock};
use neofx::{Ctx, Image, Matte, Renderer, files};

fn library() -> Result<Graph, String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../neodag/stock");
    let mut names: Vec<_> = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    names.sort();
    let mut g = Graph::new();
    for path in names {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let file = io::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        io::merge(&mut g, file).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(g)
}

/// The mean difference of two pictures in percent of full brightness.
fn change(a: &Image, b: &Image) -> f32 {
    let sum: f32 =
        a.data.iter().zip(&b.data).map(|(a, b)| (0..3).map(|k| (a[k].clamp(0.0, 1.0) - b[k].clamp(0.0, 1.0)).abs()).sum::<f32>()).sum();
    100.0 * sum / (3 * a.data.len().max(1)) as f32
}

/// What one control does to the picture it changes most.
struct Reach<'a> {
    ends: f32,
    down: f32,
    up: f32,
    picture: &'a str,
    /// At the lowest, the designed and the highest setting.
    renders: [Arc<Image>; 3],
}

fn side_by_side(of: &[Arc<Image>]) -> Image {
    let (w, h) = (of[0].width, of[0].height);
    let data = (0..h).flat_map(|y| of.iter().flat_map(move |i| i.data[y * w..(y + 1) * w].iter().copied())).collect();
    Image { width: w * of.len(), height: h, ..of[0].with_data(data) }
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let strips = args.iter().position(|a| a == "--strips").map(|i| args.drain(i..).nth(1).unwrap_or_else(|| ".".into()));
    let [side, nodes, pictures @ ..] = args.as_slice() else {
        return Err("usage: control_reach SIDE NODES PICTURE… [--strips DIR]".into());
    };
    let side: usize = side.parse().map_err(|e| format!("side: {e}"))?;
    if let Some(dir) = &strips {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let g = library()?;
    let mut loaded = Vec::new();
    for p in pictures {
        let path = Path::new(p);
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut img = files::read(path).map_err(|e| format!("{p}: {e}"))?.downscale(side);
        let outline = path.with_file_name(format!("{name}-subject.png"));
        if outline.exists() {
            let gray = files::read(&outline).map_err(|e| format!("{}: {e}", outline.display()))?;
            let subject = Matte::new(gray.width, gray.height, gray.data.iter().map(|c| c[0]).collect());
            img = img.with_subject(Some(Arc::new(subject)));
        }
        loaded.push((name, Arc::new(img)));
    }
    let mut r = Renderer::default();
    println!("{:<28}{:<22}{:>8}{:>8}{:>8}  picture", "preset", "control", "ends", "down", "up");
    for n in g.nodes().filter(|n| stock::is_preset(n) && nodes.split(',').any(|w| w == "*" || w == n.id)) {
        for m in n.settings() {
            let mut best: Option<Reach> = None;
            for (name, img) in &loaded {
                let ctx = Ctx::look(img);
                let mut at = |unit: Option<f64>| {
                    let mut p = Params::default();
                    if let Some(v) = unit.and_then(|u| m.from_unit(u)) {
                        p.set(&m.key, Value::Num(v));
                    }
                    r.render(&g, &n.id, &p, img, &ctx).map_err(|e| format!("{}: {e}", n.id))
                };
                let (lo, mid, hi) = (at(Some(0.0))?, at(None)?, at(Some(1.0))?);
                let ends = change(&lo, &hi);
                if best.as_ref().is_none_or(|b| ends > b.ends) {
                    best = Some(Reach { ends, down: change(&lo, &mid), up: change(&mid, &hi), picture: name, renders: [lo, mid, hi] });
                }
            }
            let Some(b) = best else { continue };
            println!("{:<28}{:<22}{:>8.2}{:>8.2}{:>8.2}  {}", n.id, m.key, b.ends, b.down, b.up, b.picture);
            if let Some(dir) = &strips {
                let file = Path::new(dir).join(format!("{}~{}.png", n.id, m.key));
                files::write(&side_by_side(&b.renders), &file).map_err(|e| format!("{}: {e}", file.display()))?;
            }
        }
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
