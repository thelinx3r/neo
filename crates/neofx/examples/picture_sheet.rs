//! Renders presets onto your own pictures, reading the stock library from disk, so a preset can be
//! edited and judged by eye again without rebuilding anything:
//!
//! `cargo run --release -p neofx --features files --example picture_sheet -- OUT_DIR SIDE NODES PICTURE…`
//!
//! `NODES` is a comma-separated list of node ids; an id ending in `*` takes every node it starts. It can
//! also be a `.neodag.json` file, whose nodes may use the stock library: a draft to try out. Its nodes
//! that no other of its nodes is built from are rendered.
//! Each result is written to `OUT_DIR/<node>@<picture>.png` with its shorter side at most `SIDE`.

use std::path::Path;
use std::sync::Arc;

use neodag::{Graph, Params, io};
use neofx::{Ctx, Image, Renderer, files};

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

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, side, nodes, pictures @ ..] = args.as_slice() else {
        return Err("usage: picture_sheet OUT_DIR SIDE NODES PICTURE…".into());
    };
    let side: usize = side.parse().map_err(|e| format!("side: {e}"))?;
    let mut draft_ids: Vec<String> = Vec::new();
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut g = library()?;
    if nodes.ends_with(".json") {
        let text = std::fs::read_to_string(nodes).map_err(|e| format!("{nodes}: {e}"))?;
        let draft = io::parse(&text).map_err(|e| format!("{nodes}: {e}"))?;
        // The parts of a draft are seen in the nodes made of them.
        let parts: Vec<&str> = draft.nodes.iter().flat_map(|n| n.inputs().iter().map(|e| e.source.as_str())).collect();
        draft_ids = draft.nodes.iter().filter(|n| !parts.contains(&n.id.as_str())).map(|n| n.id.clone()).collect();
        io::merge(&mut g, draft).map_err(|e| format!("{nodes}: {e}"))?;
    }
    let wanted: Vec<String> = g
        .composites()
        .iter()
        .map(|n| n.id.clone())
        .filter(|id| draft_ids.contains(id) || nodes.split(',').any(|w| w.strip_suffix('*').map_or(id == w, |start| id.starts_with(start))))
        .collect();
    for picture in pictures {
        let path = Path::new(picture);
        let img = files::read(path).map_err(|e| format!("{picture}: {e}"))?;
        let long = side * img.width.max(img.height) / img.width.min(img.height).max(1);
        let img: Arc<Image> = Arc::new(img.downscale(long));
        let ctx = Ctx::look(&img);
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut r = Renderer::default();
        for id in &wanted {
            let t = std::time::Instant::now();
            let o = r.render(&g, id, &Params::default(), &img, &ctx).map_err(|e| format!("{id}: {e}"))?;
            let file = Path::new(out).join(format!("{id}@{stem}.png"));
            files::write(&o, &file).map_err(|e| format!("{}: {e}", file.display()))?;
            println!("{id} {stem} {:.2}s", t.elapsed().as_secs_f32());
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
