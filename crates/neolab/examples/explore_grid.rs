//! Walks through the grids of Explore and draws them as one contact sheet:
//! `cargo run -p neolab --release --example explore_grid -- photo.jpg out.jpg [seed] [spread] [preset]`.
//! One row a grid: nine presets first, then the variations around a pick, three picks deep. With a
//! preset, the walk starts from it.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use neodag::project;
use neofx::{Image, Renderer, files};
use neolab::Watch;
use neolab::explore::{MIDDLE, Survey, Trail, grid};

const ROUNDS: usize = 4;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [photo, out, rest @ ..] = args.as_slice() else { return Err("photo out.jpg [seed] [spread] [preset]".into()) };
    let photo = Arc::new(files::read(Path::new(photo))?.downscale(300));
    let g = neodag::stock::graph()?;
    let stop = AtomicBool::new(false);
    let t = Instant::now();
    let survey = Survey::new(&g, &photo, Watch::quiet(&stop))?;
    println!("survey of {} presets: {:?}", survey.presets.len(), t.elapsed());
    let seed: u64 = rest.first().map_or(Ok(1), |s| s.parse())?;
    let mut trail = Trail::new(seed * 1000);
    trail.spread = rest.get(1).map_or(Ok(trail.spread), |s| s.parse())?;
    let mut around = match rest.get(2) {
        None => None,
        Some(id) => {
            let mut lib = g.clone();
            project::open(&mut lib, id)?;
            Some(Arc::new(project::extract(&lib)))
        }
    };
    let (w, h, gap) = (photo.width, photo.height, 6);
    let (sw, sh) = (9 * (w + gap), ROUNDS * (h + gap));
    let mut sheet = vec![[1.0f32; 4]; sw * sh];
    let mut r = Renderer::default();
    for round in 0..ROUNDS {
        let ask = trail.ask(around.clone());
        let t = Instant::now();
        let tiles = grid(&g, &survey, &ask, Watch::quiet(&stop))?;
        println!("grid {round} (spread {:.2}): {:?}", trail.spread, t.elapsed());
        for (i, tile) in tiles.iter().enumerate() {
            println!("  {i}: {}", tile.words.join(" · "));
            let p = neolab::picture(&tile.look, &photo, &mut r)?;
            for y in 0..h {
                let at = (round * (h + gap) + y) * sw + i * (w + gap);
                sheet[at..at + w].copy_from_slice(&p.data[y * w..(y + 1) * w]);
            }
        }
        trail.show(&ask, tiles);
        // A person would pick the best one; this walk takes one after the other.
        let pick = (seed as usize + round * 5) % 9;
        let pick = if round > 0 && pick == MIDDLE { 0 } else { pick };
        println!("  picks {pick}");
        around = trail.pick(pick);
    }
    files::write(&Image::from_pixels(sw, sh, sheet), Path::new(out))?;
    Ok(())
}
