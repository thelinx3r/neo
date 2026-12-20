//! Renders stock composite nodes (level ≥ `min_level`) onto the sample scene as a contact sheet:
//! `cargo run -p neofx --example stock_sheet -- out.png 2`.

use std::sync::Arc;

use neodag::{Params, stock};
use neofx::{Ctx, Renderer, sample};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "stock.png".into());
    let min_level: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2);
    let max_level: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(99);
    let g = match stock::graph() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("stock: {e}");
            return;
        }
    };
    let levels = g.levels();
    let nodes: Vec<_> =
        g.composites().into_iter().filter(|n| (min_level..=max_level).contains(&levels.get(&n.id).copied().unwrap_or(0))).collect();
    let (tw, th) = (240usize, 160usize);
    let src = Arc::new(sample::scene(tw, th));
    let cols = 8;
    let rows = (nodes.len() + 1).div_ceil(cols);
    let (w, h) = (cols * tw, rows * th);
    let mut sheet = vec![0u8; w * h * 4];
    let mut put = |idx: usize, img: &neofx::Image| {
        let (cx, cy) = ((idx % cols) * tw, (idx / cols) * th);
        let bytes = img.to_rgba8();
        for y in 0..th {
            let d = ((cy + y) * w + cx) * 4;
            sheet[d..d + tw * 4].copy_from_slice(&bytes[y * tw * 4..(y + 1) * tw * 4]);
        }
    };
    put(0, &src);
    let mut r = Renderer::default();
    let ctx = Ctx::full(&src);
    for (i, n) in nodes.iter().enumerate() {
        let t = std::time::Instant::now();
        match r.render(&g, &n.id, &Params::default(), &src, &ctx) {
            Ok(o) => put(i + 1, &o),
            Err(e) => eprintln!("{}: {e}", n.id),
        }
        println!("{:>3} L{} {:<24} {:>5.1} ms", i + 1, levels.get(&n.id).copied().unwrap_or(0), n.name, t.elapsed().as_secs_f64() * 1000.0);
    }
    if let Err(e) = image::save_buffer(&out, &sheet, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
        eprintln!("could not write {out}: {e}");
    }
}
