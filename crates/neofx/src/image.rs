//! Images and the render context.

use std::sync::Arc;

use neodag::hash::Fnv;

use crate::matte::Matte;

/// An RGBA image: straight (not premultiplied) alpha, non-linear sRGB-encoded samples in
/// `0..=1` (high-dynamic-range values above 1 pass through untouched), row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 4]>,
    /// Identity of the content, for caches: set from the pixels of a source image, and derived
    /// from the input's id and the settings for every rendered result.
    pub fp: u64,
    /// The picture's subject, once someone has found it. It stays with the picture through every
    /// step of a look. Without one, the whole picture counts as the subject.
    pub subject: Option<Arc<Matte>>,
}

impl Image {
    /// A solid image.
    pub fn filled(width: usize, height: usize, px: [f32; 4]) -> Self {
        let mut img = Self { width, height, data: vec![px; width * height], fp: 0, subject: None };
        img.fp = img.content_hash();
        img
    }

    /// Wraps pixels (`data.len()` must be `width × height`; a short buffer is padded with
    /// transparent black, a long one cut).
    pub fn from_pixels(width: usize, height: usize, mut data: Vec<[f32; 4]>) -> Self {
        data.resize(width * height, [0.0; 4]);
        let mut img = Self { width, height, data, fp: 0, subject: None };
        img.fp = img.content_hash();
        img
    }

    /// Wraps pixels whose identity the caller already knows (`fp`), without hashing them: for
    /// one-off renders such as a plug-in band, where hashing would cost more than it saves.
    pub fn with_identity(width: usize, height: usize, mut data: Vec<[f32; 4]>, fp: u64) -> Self {
        data.resize(width * height, [0.0; 4]);
        Self { width, height, data, fp, subject: None }
    }

    /// From interleaved 8-bit RGBA.
    pub fn from_rgba8(width: usize, height: usize, bytes: &[u8]) -> Self {
        let data = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0])
            .collect();
        Self::from_pixels(width, height, data)
    }

    /// To interleaved 8-bit RGBA (rounded, clamped).
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.data.len() * 4);
        for p in &self.data {
            for c in p {
                out.push((c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        }
        out
    }

    /// A hash of every sample (used once per source image).
    pub fn content_hash(&self) -> u64 {
        let mut h = Fnv::new();
        h.write_u64(self.width as u64);
        h.write_u64(self.height as u64);
        // Sampling a strided subset keeps this fast on large images while any real edit still
        // changes it; exact identity is not required for a preview cache key.
        let step = (self.data.len() / 65_536).max(1);
        for p in self.data.iter().step_by(step) {
            for c in p {
                h.write(&c.to_bits().to_le_bytes());
            }
        }
        h.finish()
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// The pixel at `(x, y)`, with coordinates clamped to the edge.
    #[inline]
    pub fn at(&self, x: isize, y: isize) -> [f32; 4] {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        self.data[y * self.width + x]
    }

    /// Bilinear sample at continuous coordinates (pixel centres at `i + 0.5`), edges clamped.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let fx = x - 0.5;
        let fy = y - 0.5;
        let x0 = fx.floor();
        let y0 = fy.floor();
        let tx = fx - x0;
        let ty = fy - y0;
        let (x0, y0) = (x0 as isize, y0 as isize);
        let a = self.at(x0, y0);
        let b = self.at(x0 + 1, y0);
        let c = self.at(x0, y0 + 1);
        let d = self.at(x0 + 1, y0 + 1);
        let mut out = [0.0; 4];
        for i in 0..4 {
            let top = a[i] + (b[i] - a[i]) * tx;
            let bot = c[i] + (d[i] - c[i]) * tx;
            out[i] = top + (bot - top) * ty;
        }
        out
    }

    /// A box-filtered copy at most `max_side` pixels on its long side (or a clone when smaller).
    pub fn downscale(&self, max_side: usize) -> Image {
        let long = self.width.max(self.height);
        if long <= max_side || long == 0 {
            return self.clone();
        }
        let s = max_side as f64 / long as f64;
        let w = ((self.width as f64 * s).round() as usize).max(1);
        let h = ((self.height as f64 * s).round() as usize).max(1);
        let mut data = vec![[0.0f32; 4]; w * h];
        let fx = self.width as f64 / w as f64;
        let fy = self.height as f64 / h as f64;
        for (y, row) in data.chunks_mut(w).enumerate() {
            let y0 = (y as f64 * fy) as usize;
            let y1 = (((y + 1) as f64 * fy) as usize).clamp(y0 + 1, self.height);
            for (x, px) in row.iter_mut().enumerate() {
                let x0 = (x as f64 * fx) as usize;
                let x1 = (((x + 1) as f64 * fx) as usize).clamp(x0 + 1, self.width);
                let mut acc = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let p = self.data[sy * self.width + sx];
                        // Weight colour by alpha so transparent pixels do not darken edges.
                        let a = p[3];
                        acc[0] += p[0] * a;
                        acc[1] += p[1] * a;
                        acc[2] += p[2] * a;
                        acc[3] += a;
                        wsum += 1.0;
                    }
                }
                let a = acc[3];
                *px = if a > 1e-6 { [acc[0] / a, acc[1] / a, acc[2] / a, a / wsum.max(1.0)] } else { [0.0, 0.0, 0.0, 0.0] };
            }
        }
        let small = Image::from_pixels(w, h, data);
        match &self.subject {
            Some(m) => small.with_subject(Some(m.clone())),
            None => small,
        }
    }

    /// This picture with its subject known (or forgotten). The matte is brought to the picture's
    /// size.
    #[must_use]
    pub fn with_subject(mut self, subject: Option<Arc<Matte>>) -> Image {
        let subject = subject
            .map(|m| if (m.width, m.height) == (self.width, self.height) { m } else { Arc::new(m.resized(self.width, self.height)) });
        // Same pixels, another subject: another input as far as caches are concerned.
        self.fp = self.pixels() ^ subject.as_deref().map_or(0, spread);
        self.subject = subject;
        self
    }

    /// The identity of the picture whatever its subject: `fp` as it is without one.
    pub fn pixels(&self) -> u64 {
        self.fp ^ self.subject.as_deref().map_or(0, spread)
    }

    /// A same-size image with new pixels (and a derived fingerprint).
    pub fn with_data(&self, data: Vec<[f32; 4]>) -> Image {
        Image { width: self.width, height: self.height, data, fp: self.fp, subject: self.subject.clone() }
    }
}

/// What a subject adds to the identity of its picture.
fn spread(m: &Matte) -> u64 {
    let mut h = Fnv::new();
    h.write_u64(m.fp);
    h.finish()
}

/// The picture size that lengths in settings are measured on: a look's lengths are thousandths of
/// the picture's shorter side, so a look keeps its proportions on a thumbnail, a screen-sized
/// preview and a 50-megapixel original alike. See [`Ctx::look`].
pub const LOOK_SIDE: f64 = 1000.0;

/// Buffer pixels per length unit for a whole picture of `width × height` buffer pixels, when
/// lengths follow the picture's size.
pub fn look_scale(width: usize, height: usize) -> f32 {
    (width.min(height).max(1) as f64 / LOOK_SIDE) as f32
}

/// Where a buffer sits and how big its world is, so every kernel can be run on a whole image, a
/// reduced preview, or one band of a larger image, with seamless and matching results.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// Buffer pixels per length unit: lengths in settings (`px`) are multiplied by it. It is 1 when
    /// settings are in the buffer's own pixels ([`Ctx::full`]) and follows the picture's size in a
    /// look ([`Ctx::look`]).
    pub scale: f32,
    /// Absolute position (in buffer pixels) of the buffer's top-left pixel.
    pub origin: [i64; 2],
    /// Size of the whole canvas in buffer pixels (for centre-relative effects).
    pub canvas: [f64; 2],
    /// Mixed into every seeded pattern.
    pub seed: u64,
}

impl Ctx {
    /// The context of a whole image at its own size.
    pub fn full(img: &Image) -> Self {
        Self { scale: 1.0, origin: [0, 0], canvas: [img.width as f64, img.height as f64], seed: 0 }
    }

    /// The context of a whole picture whose lengths follow its size (see [`LOOK_SIDE`]): what the
    /// studio and the command line render with.
    pub fn look(img: &Image) -> Self {
        Self { scale: look_scale(img.width, img.height), ..Self::full(img) }
    }

    /// The context of a whole image shown at `scale` buffer pixels per length unit.
    pub fn preview(img: &Image, scale: f32) -> Self {
        Self { scale: scale.max(1e-4), ..Self::full(img) }
    }

    /// A length setting in buffer pixels.
    #[inline]
    pub fn px(&self, v: f64) -> f32 {
        (v as f32) * self.scale
    }

    /// Absolute x of buffer column `i`.
    #[inline]
    pub fn ax(&self, i: usize) -> i64 {
        self.origin[0] + i as i64
    }

    /// Absolute y of buffer row `j`.
    #[inline]
    pub fn ay(&self, j: usize) -> i64 {
        self.origin[1] + j as i64
    }

    /// Normalised canvas position (0..1) of the centre of buffer pixel `(i, j)`.
    #[inline]
    pub fn uv(&self, i: usize, j: usize) -> (f64, f64) {
        ((self.ax(i) as f64 + 0.5) / self.canvas[0].max(1.0), (self.ay(j) as f64 + 0.5) / self.canvas[1].max(1.0))
    }
}
