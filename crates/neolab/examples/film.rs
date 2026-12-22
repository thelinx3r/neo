//! Takes presets apart and draws their steps as contact sheets, with what each step says:
//! `cargo run -p neolab --release --example film -- photo.jpg out-folder [--effects] l.analog_summer …`.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use neodag::project;
use neofx::{Image, Renderer, files};
use neolab::playback::{Detail, Impact, opening, steps};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let detail = if args.iter().any(|a| a == "--effects") { Detail::Effects } else { Detail::Blocks };
    args.retain(|a| a != "--effects");
    let [photo, out, ids @ ..] = args.as_slice() else { return Err("photo out-folder [--effects] preset …".into()) };
    let photo = Arc::new(files::read(Path::new(photo))?.downscale(300));
    let g = neodag::stock::graph()?;
    std::fs::create_dir_all(out)?;
    let (w, h, gap) = (photo.width, photo.height, 6);
    for id in ids {
        let mut lib = g.clone();
        project::open(&mut lib, id)?;
        let look = project::extract(&lib);
        let film = steps(&look, detail, &if detail == Detail::Blocks { opening(&look) } else { BTreeSet::new() });
        println!("{id}: {} steps", film.len());
        let mut r = Renderer::default();
        let sw = (film.len() + 1) * (w + gap);
        let mut sheet = vec![[1.0f32; 4]; sw * h];
        let mut put = |i: usize, p: &Image| {
            for y in 0..h {
                let at = y * sw + i * (w + gap);
                sheet[at..at + w].copy_from_slice(&p.data[y * w..(y + 1) * w]);
            }
        };
        put(0, &photo);
        let mut last = Arc::clone(&photo);
        for (i, s) in film.iter().enumerate() {
            let p = neolab::picture(&s.look, &photo, &mut r)?;
            let within = s.within.iter().map(|w| format!("{w} › ")).collect::<String>();
            println!("  {}. {within}{}: {} [{}]", i + 1, s.name, s.says, Impact::between(&last, &p).says());
            put(i + 1, &p);
            last = p;
        }
        files::write(&Image::from_pixels(sw, h, sheet), &Path::new(out).join(format!("{id}.jpg")))?;
    }
    Ok(())
}
