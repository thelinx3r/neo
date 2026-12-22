//! Every sign of the library on one sheet, with its name: to look at them side by side.
//!
//! ```text
//! cargo run -p neoset-studio --example signs -- signs.png [basics|effects|kinds]
//! ```

#![allow(clippy::expect_used, reason = "a tool that cannot go on should say why")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Vec2, pos2, vec2};
use neodag::Category;
use neoset_studio::glyphs::{self, Sign};
use neoset_studio::theme::{self, Brightness};

struct Sheet {
    out: String,
    signs: Vec<(String, Sign)>,
    frames: u32,
    done: Arc<AtomicBool>,
}

impl eframe::App for Sheet {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = theme::tokens();
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.canvas);
        let (w, h) = (104.0, 92.0);
        let columns = ((ui.max_rect().width() - 16.0) / w).floor() as usize;
        for (i, (name, sign)) in self.signs.iter().enumerate() {
            let at = pos2(8.0 + w * (i % columns) as f32, 8.0 + h * (i / columns) as f32);
            let r = Rect::from_min_size(at, vec2(w - 8.0, 62.0));
            glyphs::tile(ui.painter(), sign, r, CornerRadius::same(7), t.canvas, 0.0);
            let small = Rect::from_min_size(pos2(r.left(), r.bottom() + 4.0), Vec2::splat(18.0));
            glyphs::tile(ui.painter(), sign, small, CornerRadius::same(4), t.canvas, 0.0);
            let words = ui.painter().with_clip_rect(Rect::from_min_size(small.min, vec2(w - 10.0, 20.0)));
            words.text(pos2(small.right() + 4.0, small.center().y), Align2::LEFT_CENTER, name, FontId::proportional(9.5), Color32::WHITE);
        }
        self.frames += 1;
        if self.frames == 4 {
            let (out, done) = (self.out.clone(), Arc::clone(&self.done));
            ctx.request_screenshot(move |img| {
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
                let [w, h] = img.size;
                image::save_buffer(&out, &bytes, w as u32, h as u32, image::ColorType::Rgb8).expect("the sheet is saved");
                done.store(true, Ordering::Release);
            });
        }
        if self.done.load(Ordering::Acquire) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "signs.png".to_owned());
    let which = args.next().unwrap_or_else(|| "basics".to_owned());
    let g = neodag::stock::graph().expect("the stock library");
    let mut nodes: Vec<&neodag::Node> = g.nodes().collect();
    nodes.sort_by_key(|n| (Category::ALL.iter().position(|c| Some(*c) == g.category_of(&n.id)), n.name.clone()));
    let mut signs: Vec<(String, Sign)> = match which.as_str() {
        "effects" => nodes
            .iter()
            .filter(|n| n.id.starts_with("m."))
            .map(|n| (n.name.clone(), glyphs::of_node(&g, n, g.category_of(&n.id))))
            .collect(),
        "kinds" => Category::ALL.into_iter().map(|c| (c.label().to_owned(), glyphs::of_family(Some(c)))).collect(),
        _ => nodes.iter().filter(|n| n.is_genesis()).map(|n| (n.name.clone(), glyphs::of_node(&g, n, g.category_of(&n.id)))).collect(),
    };
    if which == "kinds" {
        signs.extend(neodag::stock::GENRES.iter().map(|(n, _)| ((*n).to_owned(), glyphs::of_genre(n))));
        signs.push(("Group".to_owned(), glyphs::of_family(None)));
        signs.push(("Yours".to_owned(), glyphs::of_genre("")));
    }
    let size = [1472.0, 8.0 + 92.0 * signs.len().div_ceil(14) as f32];
    let native = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size(size), ..Default::default() };
    let sheet = Sheet { out, signs, frames: 0, done: Arc::default() };
    let start = move |cc: &eframe::CreationContext<'_>| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, Brightness::Dark);
        Ok(Box::new(sheet))
    };
    eframe::run_native("Signs", native, Box::new(start)).expect("the window opens");
}
