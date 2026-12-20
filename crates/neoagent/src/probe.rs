//! The image the agent looks through, and how it tries stacks on it.
//!
//! A probe keeps two views of one image: a reduced copy (tone, colour, vignette; rendered at its
//! preview scale, so lengths in settings stay true to the document) and a full-resolution crop of
//! the centre with a margin (texture; rendered at its real position on the canvas, which the
//! band-safe kernels make exact). Trying a stack costs two small renders, and the renderer's cache
//! makes trying a change to its last block cheaper still.

use std::collections::BTreeMap;
use std::sync::Arc;

use neodag::{BlendMode, Graph, NodeId, Params};
use neofx::render::composite;
use neofx::{Ctx, Image, RenderError, Renderer};

use crate::descriptor::{Descriptor, Dim, TEXTURE_CROP, TONAL_SIDE, describe_parts};

/// Pixels rendered around the texture crop so filters reaching outside it see real neighbours.
const MARGIN: usize = 24;

/// One block of a stack being tried: a node, its own settings, and how much of it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub node: NodeId,
    pub values: Params,
    pub opacity: f32,
}

impl Step {
    pub fn new(node: &str, values: Params, opacity: f32) -> Self {
        Self { node: node.to_owned(), values, opacity }
    }

    /// A genesis operation with the given settings (the rest at their defaults).
    pub fn genesis(op: &str, set: &[(&str, f64)]) -> Self {
        let mut values = neodag::catalog().get(op).map(|s| Params::defaults(&s.params)).unwrap_or_default();
        for (k, v) in set {
            values.set(k, neodag::Value::Num(*v));
        }
        Self { node: format!("g.{op}"), values, opacity: 1.0 }
    }

    /// Sets one number setting.
    pub fn with(mut self, key: &str, v: f64) -> Self {
        self.values.set(key, neodag::Value::Num(v));
        self
    }
}

/// An image as the agent sees it.
#[derive(Clone, Debug)]
pub struct Probe {
    pub small: Arc<Image>,
    pub small_ctx: Ctx,
    pub crop: Arc<Image>,
    pub crop_ctx: Ctx,
    /// x, y, width, height of the measured part of `crop`.
    inner: [usize; 4],
    /// The image's own description.
    pub base: Descriptor,
}

impl Probe {
    pub fn new(img: &Image) -> Self {
        let small = Arc::new(img.downscale(TONAL_SIDE));
        // Lengths follow the picture's size, as when the look is used.
        let unit = neofx::look_scale(img.width, img.height);
        let scale = small.width as f32 / img.width.max(1) as f32 * unit;
        let small_ctx = Ctx::preview(&small, scale);
        let cw = img.width.min(TEXTURE_CROP + 2 * MARGIN);
        let ch = img.height.min(TEXTURE_CROP + 2 * MARGIN);
        let (x0, y0) = ((img.width - cw) / 2, (img.height - ch) / 2);
        let mut data = Vec::with_capacity(cw * ch);
        for y in y0..y0 + ch {
            data.extend_from_slice(&img.data[y * img.width + x0..y * img.width + x0 + cw]);
        }
        let crop = Arc::new(Image::from_pixels(cw, ch, data));
        let crop_ctx = Ctx { scale: unit, origin: [x0 as i64, y0 as i64], canvas: [img.width as f64, img.height as f64], seed: 0 };
        let (iw, ih) = (cw.min(TEXTURE_CROP), ch.min(TEXTURE_CROP));
        let inner = [(cw - iw) / 2, (ch - ih) / 2, iw, ih];
        let mut p = Self { small, small_ctx, crop, crop_ctx, inner, base: Descriptor::default() };
        p.base = p.describe(&p.small.clone(), &p.crop.clone());
        p
    }

    /// The built-in sample scene, used to measure the library when no image is open.
    pub fn sample() -> Self {
        Self::new(&neofx::sample::scene(960, 600))
    }

    fn inner_of(&self, crop: &Image) -> Image {
        let [x0, y0, w, h] = self.inner;
        let mut data = Vec::with_capacity(w * h);
        for y in y0..y0 + h {
            data.extend_from_slice(&crop.data[y * crop.width + x0..y * crop.width + x0 + w]);
        }
        Image::from_pixels(w, h, data)
    }

    /// Describes a rendered pair of views.
    pub fn describe(&self, small: &Image, crop: &Image) -> Descriptor {
        describe_parts(small, &self.inner_of(crop))
    }

    /// Renders a stack on both views and describes the result.
    pub fn measure(&self, r: &mut Renderer, g: &Graph, hashes: &BTreeMap<String, u64>, steps: &[Step]) -> Result<Descriptor, RenderError> {
        let s = run(r, g, hashes, steps, &self.small, &self.small_ctx)?;
        let c = run(r, g, hashes, steps, &self.crop, &self.crop_ctx)?;
        Ok(self.describe(&s, &c))
    }

    /// Renders a stack on the reduced view only: tone and colour are measured, texture is taken
    /// from the untouched image (for fast fitting of tone and colour).
    pub fn measure_tone(
        &self,
        r: &mut Renderer,
        g: &Graph,
        hashes: &BTreeMap<String, u64>,
        steps: &[Step],
    ) -> Result<Descriptor, RenderError> {
        let s = run(r, g, hashes, steps, &self.small, &self.small_ctx)?;
        let mut d = describe_parts(&s, &Image::filled(1, 1, [0.0; 4]));
        for dim in Dim::ALL {
            if !dim.is_tonal() && dim != Dim::Vignette {
                d.set(dim, self.base.get(dim));
            }
        }
        Ok(d)
    }

    /// Renders a stack on the reduced view.
    pub fn render_small(
        &self,
        r: &mut Renderer,
        g: &Graph,
        hashes: &BTreeMap<String, u64>,
        steps: &[Step],
    ) -> Result<Arc<Image>, RenderError> {
        run(r, g, hashes, steps, &self.small, &self.small_ctx)
    }
}

/// Renders steps one after another onto `input`.
pub fn run(
    r: &mut Renderer,
    g: &Graph,
    hashes: &BTreeMap<String, u64>,
    steps: &[Step],
    input: &Arc<Image>,
    ctx: &Ctx,
) -> Result<Arc<Image>, RenderError> {
    let mut cur = input.clone();
    for s in steps {
        if s.opacity <= 0.0 {
            continue;
        }
        let layer = r.render_hashed(g, hashes, &s.node, &s.values, &cur, ctx)?;
        cur = if s.opacity >= 1.0 { layer } else { Arc::new(composite(&cur, &layer, &cur, BlendMode::Normal, s.opacity, None, ctx)) };
    }
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_probe_measures_what_a_whole_image_render_shows() {
        let g = Graph::new();
        let hashes = neofx::render::structure_hashes(&g);
        let img = neofx::sample::scene(640, 400);
        let probe = Probe::new(&img);
        let mut r = Renderer::default();
        let steps = [Step::genesis("grain", &[("amount", 0.7)]), Step::genesis("white_balance", &[("temperature", 0.7)])];
        let m = probe.measure(&mut r, &g, &hashes, &steps).expect("measure");
        let whole = run(&mut r, &g, &hashes, &steps, &Arc::new(img.clone()), &Ctx::look(&img)).expect("render");
        let d = crate::descriptor::describe(&whole);
        assert!(m.get(Dim::Warmth) > probe.base.get(Dim::Warmth) + 0.05);
        assert!((m.get(Dim::Warmth) - d.get(Dim::Warmth)).abs() < 0.05, "tone from the preview matches the whole image");
        assert!(
            (m.get(Dim::Noise) - d.get(Dim::Noise)).abs() < 0.25 * d.get(Dim::Noise).max(0.1),
            "texture from the crop matches: {} vs {}",
            m.get(Dim::Noise),
            d.get(Dim::Noise)
        );
    }
}
