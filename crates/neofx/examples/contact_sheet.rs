//! Renders every genesis operation at its defaults onto the sample scene, as one labelled-by-order
//! contact sheet: `cargo run -p neofx --example contact_sheet -- out.png`.

use neodag::{Params, catalog};
use neofx::{Ctx, ops::kernel, sample};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "contact.png".into());
    let (tw, th) = (240usize, 160usize);
    let src = sample::scene(tw, th);
    let specs = catalog().all();
    let cols = 8;
    let rows = (specs.len() + 1).div_ceil(cols);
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
    for (i, s) in specs.iter().enumerate() {
        if let Some(k) = kernel(&s.op) {
            let o = k(&src, &Params::defaults(&s.params), &Ctx::full(&src));
            put(i + 1, &o);
        }
        println!("{:>2} {}", i + 1, s.op);
    }
    if let Err(e) = image::save_buffer(&out, &sheet, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
        eprintln!("could not write {out}: {e}");
    }
}
