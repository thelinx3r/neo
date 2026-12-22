//! Draws the blend pad of pairs of presets as contact sheets:
//! `cargo run -p neolab --release --example blend_pad -- photo.jpg out-folder l.cyber_neon l.oil_canvas …`.
//! Each sheet is the pad: colours from left to right, style from bottom to top.

use std::path::Path;
use std::sync::Arc;

use neofx::{Image, Renderer, files};
use neolab::blend::{At, Blend};

const STEPS: usize = 5;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [photo, out, ids @ ..] = args.as_slice() else { return Err("photo out-folder preset preset …".into()) };
    let photo = Arc::new(files::read(Path::new(photo))?.downscale(320));
    let g = neodag::stock::graph()?;
    std::fs::create_dir_all(out)?;
    let (w, h, gap) = (photo.width, photo.height, 6);
    for pair in ids.chunks_exact(2) {
        let mut r = Renderer::default();
        let blend = Blend::new(&g, &pair[0], &pair[1], &photo, &mut r)?;
        let (sw, sh) = (STEPS * (w + gap), STEPS * (h + gap));
        let mut sheet = vec![[1.0f32; 4]; sw * sh];
        for (row, col) in (0..STEPS).flat_map(|y| (0..STEPS).map(move |x| (y, x))) {
            let t = |i: usize| i as f64 / (STEPS - 1) as f64;
            let look = blend.look(&g, At { style: 1.0 - t(row), colours: t(col) })?;
            let p = neolab::picture(&look, &photo, &mut r)?;
            for y in 0..h {
                let at = (row * (h + gap) + y) * sw + col * (w + gap);
                sheet[at..at + w].copy_from_slice(&p.data[y * w..(y + 1) * w]);
            }
        }
        let path = Path::new(out).join(format!("{}+{}.jpg", pair[0], pair[1]));
        files::write(&Image::from_pixels(sw, sh, sheet), &path)?;
        println!("{} (second on top: {}, starts at {:?})", path.display(), blend.second_on_top(), blend.start());
        let start = neolab::picture(&blend.look(&g, blend.start())?, &photo, &mut r)?;
        files::write(&start, &path.with_extension("start.jpg"))?;
    }
    Ok(())
}
