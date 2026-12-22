//! The pictures that come with the studio, so anyone can start without one of their own.
//!
//! The photos are CC0 (see `ATTRIBUTION.md`); the scene and the chart are drawn by the engine.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use eframe::egui::{self, TextureHandle, TextureOptions};
use neofx::{Image, Matte};

/// Size of the drawn pictures.
const DRAWN: [usize; 2] = [1800, 1125];
/// Long side of the small pictures to choose from.
const SMALL: usize = 220;
/// How a project file names a picture that comes with the studio.
const PREFIX: &str = "built-in:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sample {
    Hornbill,
    Cheetah,
    Flamingos,
    Peacock,
    Scene,
    Chart,
}

impl Sample {
    pub const ALL: [Sample; 6] = [Sample::Hornbill, Sample::Cheetah, Sample::Flamingos, Sample::Peacock, Sample::Scene, Sample::Chart];
    /// The ones that show looks best.
    pub const PHOTOS: [Sample; 4] = [Sample::Hornbill, Sample::Cheetah, Sample::Flamingos, Sample::Peacock];

    pub fn label(self) -> &'static str {
        match self {
            Sample::Cheetah => "Cheetah",
            Sample::Hornbill => "Hornbill",
            Sample::Flamingos => "Flamingos",
            Sample::Peacock => "Peacock",
            Sample::Scene => "Drawn scene",
            Sample::Chart => "Test chart",
        }
    }

    fn photo(self) -> Option<&'static [u8]> {
        match self {
            Sample::Cheetah => Some(include_bytes!("../assets/pictures/cheetah.jpg")),
            Sample::Hornbill => Some(include_bytes!("../assets/pictures/hornbill.jpg")),
            Sample::Flamingos => Some(include_bytes!("../assets/pictures/flamingos.jpg")),
            Sample::Peacock => Some(include_bytes!("../assets/pictures/peacock.jpg")),
            Sample::Scene | Sample::Chart => None,
        }
    }

    pub fn load(self) -> Image {
        let [w, h] = DRAWN;
        match self.photo().map(image::load_from_memory) {
            Some(Ok(img)) => {
                let img = img.to_rgba32f();
                let (w, h) = img.dimensions();
                Image::from_pixels(w as usize, h as usize, img.pixels().map(|p| p.0).collect())
            }
            None if self == Sample::Chart => neofx::sample::chart(w, h),
            _ => neofx::sample::scene(w, h),
        }
    }

    /// What the photo is of, cut out with care: the first thing someone sees must be right.
    pub fn subject(self) -> Option<Matte> {
        let png: &[u8] = match self {
            Sample::Cheetah => include_bytes!("../assets/pictures/cheetah-subject.png"),
            Sample::Hornbill => include_bytes!("../assets/pictures/hornbill-subject.png"),
            Sample::Flamingos => include_bytes!("../assets/pictures/flamingos-subject.png"),
            Sample::Peacock => include_bytes!("../assets/pictures/peacock-subject.png"),
            Sample::Scene | Sample::Chart => return None,
        };
        let m = image::load_from_memory(png).ok()?.to_luma8();
        let (w, h) = m.dimensions();
        Some(Matte::new(w as usize, h as usize, m.pixels().map(|p| f32::from(p.0[0]) / 255.0).collect()))
    }

    /// What a project file keeps instead of a file's place.
    pub fn as_file(self) -> PathBuf {
        PathBuf::from(format!("{PREFIX}{self:?}"))
    }

    pub fn from_file(p: &Path) -> Option<Self> {
        let name = p.to_str()?.strip_prefix(PREFIX)?;
        Self::ALL.into_iter().find(|s| format!("{s:?}") == name)
    }
}

/// Small copies of the photos to choose from, read in the background once they are needed.
#[derive(Default)]
pub struct Previews {
    coming: Option<mpsc::Receiver<(Sample, egui::ColorImage)>>,
    here: HashMap<Sample, TextureHandle>,
}

impl std::fmt::Debug for Previews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Previews").field("here", &self.here.len()).finish_non_exhaustive()
    }
}

impl Previews {
    /// Takes what has arrived; starts reading at the first call.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let rx = self.coming.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            let spawned = std::thread::Builder::new().name("neoset-samples".into()).spawn(move || {
                for s in Sample::PHOTOS {
                    let img = s.load().downscale(SMALL);
                    let small = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.to_rgba8());
                    if tx.send((s, small)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            if let Err(e) = spawned {
                eprintln!("neoset: could not read the built-in pictures: {e}");
            }
            rx
        });
        while let Ok((s, img)) = rx.try_recv() {
            self.here.insert(s, ctx.load_texture("sample", img, TextureOptions::LINEAR));
        }
    }

    pub fn get(&self, s: Sample) -> Option<&TextureHandle> {
        self.here.get(&s)
    }

    pub fn is_complete(&self) -> bool {
        self.here.len() == Sample::PHOTOS.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_loads_and_finds_its_way_back_from_a_project() {
        for s in Sample::ALL {
            let img = s.load();
            assert!(img.width >= 1200 && img.height >= 800, "{s:?}");
            assert_eq!(Sample::from_file(&s.as_file()), Some(s));
        }
        for s in Sample::PHOTOS {
            let (img, m) = (s.load(), s.subject().expect("cut out"));
            assert_eq!((m.width, m.height), (img.width, img.height), "{s:?}");
            let share = m.extent().expect("something").share;
            assert!((0.03..0.7).contains(&share), "{s:?}: {share}");
        }
        // The photos are photos, not the drawn stand-in for a damaged file.
        assert_ne!(Sample::Cheetah.load().fp, Sample::Scene.load().fp);
        assert_eq!(Sample::from_file(Path::new("/home/me/cat.png")), None);
    }
}
