//! Look Space: a small, interpretable description of how an image *looks*.
//!
//! Each dimension is something a retoucher would name: how bright, how contrasty, how warm, where
//! the black point sits, how much grain, whether there are scanlines or compression blocks. Tone and
//! colour come from a reduced copy of the whole image; texture comes from a full-resolution crop of
//! its centre (reducing an image erases grain, blocks and scanlines).
//!
//! Every node of the NeoDAG can be *measured* in Look Space by rendering it and comparing, and every
//! prompt and reference image can be *placed* in it; the agent composes stacks there.

use neofx::Image;
use neofx::color::{luma, oklab_to_lch, rgb_to_oklab};

/// The dimensions of Look Space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dim {
    Brightness,
    Contrast,
    Black,
    White,
    Midtone,
    Saturation,
    SatSpread,
    Warmth,
    Tint,
    ShadowWarmth,
    ShadowTint,
    HighWarmth,
    HighTint,
    Mono,
    HueRed,
    HueOrange,
    HueYellow,
    HueGreen,
    HueCyan,
    HueBlue,
    HuePurple,
    HueMagenta,
    Detail,
    Noise,
    Sharpness,
    Vignette,
    Fringe,
    Scanlines,
    Blocky,
    Posterized,
    Pixelated,
    Streaks,
}

impl Dim {
    pub const ALL: [Dim; 32] = [
        Dim::Brightness,
        Dim::Contrast,
        Dim::Black,
        Dim::White,
        Dim::Midtone,
        Dim::Saturation,
        Dim::SatSpread,
        Dim::Warmth,
        Dim::Tint,
        Dim::ShadowWarmth,
        Dim::ShadowTint,
        Dim::HighWarmth,
        Dim::HighTint,
        Dim::Mono,
        Dim::HueRed,
        Dim::HueOrange,
        Dim::HueYellow,
        Dim::HueGreen,
        Dim::HueCyan,
        Dim::HueBlue,
        Dim::HuePurple,
        Dim::HueMagenta,
        Dim::Detail,
        Dim::Noise,
        Dim::Sharpness,
        Dim::Vignette,
        Dim::Fringe,
        Dim::Scanlines,
        Dim::Blocky,
        Dim::Posterized,
        Dim::Pixelated,
        Dim::Streaks,
    ];

    pub const COUNT: usize = 32;

    pub fn index(self) -> usize {
        self as usize
    }

    /// A short label for explanations.
    pub fn label(self) -> &'static str {
        match self {
            Dim::Brightness => "brightness",
            Dim::Contrast => "contrast",
            Dim::Black => "black point",
            Dim::White => "white point",
            Dim::Midtone => "midtones",
            Dim::Saturation => "saturation",
            Dim::SatSpread => "colour range",
            Dim::Warmth => "warmth",
            Dim::Tint => "magenta tint",
            Dim::ShadowWarmth => "warm shadows",
            Dim::ShadowTint => "magenta shadows",
            Dim::HighWarmth => "warm highlights",
            Dim::HighTint => "magenta highlights",
            Dim::Mono => "monochrome",
            Dim::HueRed => "reds",
            Dim::HueOrange => "oranges",
            Dim::HueYellow => "yellows",
            Dim::HueGreen => "greens",
            Dim::HueCyan => "cyans",
            Dim::HueBlue => "blues",
            Dim::HuePurple => "purples",
            Dim::HueMagenta => "magentas",
            Dim::Detail => "fine detail",
            Dim::Noise => "grain / noise",
            Dim::Sharpness => "sharpness",
            Dim::Vignette => "vignette",
            Dim::Fringe => "colour fringing",
            Dim::Scanlines => "scanlines",
            Dim::Blocky => "compression blocks",
            Dim::Posterized => "posterisation",
            Dim::Pixelated => "pixelation",
            Dim::Streaks => "streaks",
        }
    }

    /// How much a unit of difference on this dimension matters when comparing looks.
    pub fn weight(self) -> f32 {
        match self {
            Dim::Brightness | Dim::Contrast | Dim::Saturation | Dim::Warmth => 1.6,
            Dim::Black | Dim::White | Dim::Midtone | Dim::Tint | Dim::Mono => 1.2,
            Dim::ShadowWarmth | Dim::ShadowTint | Dim::HighWarmth | Dim::HighTint => 1.0,
            Dim::HueRed
            | Dim::HueOrange
            | Dim::HueYellow
            | Dim::HueGreen
            | Dim::HueCyan
            | Dim::HueBlue
            | Dim::HuePurple
            | Dim::HueMagenta => 0.7,
            Dim::SatSpread | Dim::Detail | Dim::Sharpness => 0.6,
            Dim::Streaks | Dim::Fringe => 0.5,
            _ => 0.9,
        }
    }

    /// Whether the dimension describes tone or colour (measured on the reduced copy) rather than
    /// texture (measured at full resolution).
    pub fn is_tonal(self) -> bool {
        self.index() < Dim::Detail.index()
    }
}

/// A point in Look Space.
#[derive(Clone, Debug, PartialEq)]
pub struct Descriptor(pub [f32; Dim::COUNT]);

impl Default for Descriptor {
    fn default() -> Self {
        Self([0.0; Dim::COUNT])
    }
}

impl Descriptor {
    pub fn get(&self, d: Dim) -> f32 {
        self.0[d.index()]
    }

    pub fn set(&mut self, d: Dim, v: f32) {
        self.0[d.index()] = v;
    }

    /// `self − other`.
    pub fn minus(&self, other: &Descriptor) -> Descriptor {
        let mut o = Descriptor::default();
        for i in 0..Dim::COUNT {
            o.0[i] = self.0[i] - other.0[i];
        }
        o
    }

    /// Weighted distance, over `dims` (or all).
    pub fn distance(&self, other: &Descriptor, dims: Option<&[Dim]>) -> f32 {
        let all = Dim::ALL;
        let dims = dims.unwrap_or(&all);
        dims.iter().map(|d| d.weight() * (self.get(*d) - other.get(*d)).powi(2)).sum::<f32>().sqrt()
    }
}

/// Longest side of the reduced copy used for tone and colour.
pub const TONAL_SIDE: usize = 160;
/// Side of the full-resolution centre crop used for texture.
pub const TEXTURE_CROP: usize = 256;

/// Measures an image.
pub fn describe(img: &Image) -> Descriptor {
    describe_parts(&img.downscale(TONAL_SIDE), &center_crop(img, TEXTURE_CROP))
}

/// Measures an image from its reduced copy (tone, colour, vignette) and a full-resolution crop
/// (texture).
pub fn describe_parts(small: &Image, crop: &Image) -> Descriptor {
    let mut d = Descriptor::default();
    tonal(small, &mut d);
    texture(crop, &mut d);
    d.set(Dim::Vignette, vignette(small));
    d
}

/// The centred `side`×`side` crop of an image (or all of it, if smaller).
pub fn center_crop(img: &Image, side: usize) -> Image {
    let w = img.width.min(side);
    let h = img.height.min(side);
    let x0 = (img.width - w) / 2;
    let y0 = (img.height - h) / 2;
    let mut data = Vec::with_capacity(w * h);
    for y in y0..y0 + h {
        data.extend_from_slice(&img.data[y * img.width + x0..y * img.width + x0 + w]);
    }
    Image::from_pixels(w, h, data)
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = ((sorted.len() - 1) as f32 * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

fn tonal(img: &Image, d: &mut Descriptor) {
    let n = img.len().max(1) as f32;
    let mut l: Vec<f32> = img.data.iter().map(|p| luma(*p).clamp(0.0, 1.0)).collect();
    let mean = l.iter().sum::<f32>() / n;
    let var = l.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n;
    l.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    d.set(Dim::Brightness, mean);
    d.set(Dim::Contrast, var.sqrt() * 2.5);
    d.set(Dim::Black, percentile(&l, 0.02) * 2.0);
    d.set(Dim::White, percentile(&l, 0.98));
    d.set(Dim::Midtone, percentile(&l, 0.5));

    let mut chroma_sum = 0.0;
    let mut chroma_sq = 0.0;
    let (mut a_sum, mut b_sum) = (0.0f32, 0.0f32);
    let (mut sa, mut sb, mut sn) = (0.0f32, 0.0f32, 0.0f32);
    let (mut ha, mut hb, mut hn) = (0.0f32, 0.0f32, 0.0f32);
    let mut grey = 0.0f32;
    let mut hues = [0.0f32; 8];
    for p in &img.data {
        let lab = rgb_to_oklab(*p);
        let lch = oklab_to_lch(lab);
        let y = luma(*p);
        chroma_sum += lch[1];
        chroma_sq += lch[1] * lch[1];
        a_sum += lab[1];
        b_sum += lab[2];
        if lch[1] < 0.02 {
            grey += 1.0;
        }
        if y < 0.35 {
            sa += lab[1];
            sb += lab[2];
            sn += 1.0;
        } else if y > 0.65 {
            ha += lab[1];
            hb += lab[2];
            hn += 1.0;
        }
        // Eight hue families in OKLCh (red at ~25°, orange ~60°, yellow ~100°, green ~140°,
        // cyan ~195°, blue ~255°, purple ~300°, magenta ~340°).
        if lch[1] > 0.03 {
            let centres = [25.0f32, 60.0, 100.0, 140.0, 195.0, 255.0, 300.0, 340.0];
            let mut best = 0;
            let mut bd = f32::MAX;
            for (i, c) in centres.iter().enumerate() {
                let dd = ((lch[2] - c + 540.0).rem_euclid(360.0) - 180.0).abs();
                if dd < bd {
                    bd = dd;
                    best = i;
                }
            }
            hues[best] += lch[1];
        }
    }
    let cm = chroma_sum / n;
    d.set(Dim::Saturation, cm * 6.0);
    d.set(Dim::SatSpread, ((chroma_sq / n - cm * cm).max(0.0)).sqrt() * 6.0);
    // OKLab b is blue (−) to yellow (+): warmth. a is green (−) to magenta/red (+): tint.
    d.set(Dim::Warmth, b_sum / n * 8.0);
    d.set(Dim::Tint, a_sum / n * 8.0);
    if sn > 0.0 {
        d.set(Dim::ShadowWarmth, sb / sn * 8.0);
        d.set(Dim::ShadowTint, sa / sn * 8.0);
    }
    if hn > 0.0 {
        d.set(Dim::HighWarmth, hb / hn * 8.0);
        d.set(Dim::HighTint, ha / hn * 8.0);
    }
    d.set(Dim::Mono, grey / n);
    let total: f32 = hues.iter().sum::<f32>().max(1e-6);
    let dims = [Dim::HueRed, Dim::HueOrange, Dim::HueYellow, Dim::HueGreen, Dim::HueCyan, Dim::HueBlue, Dim::HuePurple, Dim::HueMagenta];
    for (dim, h) in dims.iter().zip(hues) {
        // Share of the colour, scaled by how colourful the image is.
        d.set(*dim, h / total * (cm * 6.0).min(1.0));
    }
    // Posterisation: occupied luma levels with empty neighbours (banding), at 128 levels.
    let mut hist = [0u32; 128];
    for v in &l {
        hist[((v * 127.0).round() as usize).min(127)] += 1;
    }
    let lo = hist.iter().position(|c| *c > 0).unwrap_or(0);
    let hi = hist.iter().rposition(|c| *c > 0).unwrap_or(127);
    let span = (hi - lo + 1).max(1);
    let empty = hist[lo..=hi].iter().filter(|c| **c == 0).count();
    d.set(Dim::Posterized, if span > 8 { empty as f32 / span as f32 } else { 1.0 });
}

fn texture(img: &Image, d: &mut Descriptor) {
    let (w, h) = (img.width, img.height);
    if w < 16 || h < 16 {
        return;
    }
    let l: Vec<f32> = img.data.iter().map(|p| luma(*p)).collect();
    let at = |x: usize, y: usize| l[y * w + x];
    let mut lap = 0.0f32;
    let mut grad = 0.0f32;
    let (mut gx_sum, mut gy_sum) = (0.0f32, 0.0f32);
    let mut flat_resid = Vec::new();
    let mut fringe = 0.0f32;
    let mut edge_n = 0.0f32;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let c = at(x, y);
            let nb = (at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1)) * 0.25;
            let r = (c - nb).abs();
            lap += r;
            let gx = (at(x + 1, y) - at(x - 1, y)) * 0.5;
            let gy = (at(x, y + 1) - at(x, y - 1)) * 0.5;
            gx_sum += gx.abs();
            gy_sum += gy.abs();
            let g = (gx * gx + gy * gy).sqrt();
            grad += g;
            if g < 0.02 {
                flat_resid.push(r);
            }
            if g > 0.08 {
                // Edge: compare where red and blue edges sit relative to green.
                let p = |xx: usize, yy: usize| img.data[yy * w + xx];
                let gr = (p(x + 1, y)[0] - p(x - 1, y)[0]).abs() + (p(x, y + 1)[0] - p(x, y - 1)[0]).abs();
                let gb = (p(x + 1, y)[2] - p(x - 1, y)[2]).abs() + (p(x, y + 1)[2] - p(x, y - 1)[2]).abs();
                let gg = (p(x + 1, y)[1] - p(x - 1, y)[1]).abs() + (p(x, y + 1)[1] - p(x, y - 1)[1]).abs();
                fringe += ((gr - gg).abs() + (gb - gg).abs()) / (gr + gg + gb + 1e-3);
                edge_n += 1.0;
            }
        }
    }
    let n = ((w - 2) * (h - 2)) as f32;
    // Texture measures are compressed into 0..1 so that "a lot" and "a huge amount" stay comparable.
    let soft = |x: f32| 1.0 - (-x).exp();
    d.set(Dim::Detail, soft(lap / n * 12.0));
    d.set(Dim::Sharpness, soft(grad / n * 8.0));
    flat_resid.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    d.set(Dim::Noise, soft(if flat_resid.len() > 64 { percentile(&flat_resid, 0.5) * 40.0 } else { lap / n * 14.0 }));
    d.set(Dim::Fringe, if edge_n > 16.0 { fringe / edge_n } else { 0.0 });
    d.set(Dim::Pixelated, pixelation(img));
    d.set(Dim::Streaks, ((gy_sum - gx_sum) / (gx_sum + gy_sum + 1e-3)).clamp(-1.0, 1.0));

    // Scanlines: energy of alternating row means versus alternating column means.
    let rows: Vec<f32> = (0..h).map(|y| l[y * w..(y + 1) * w].iter().sum::<f32>() / w as f32).collect();
    let cols: Vec<f32> = (0..w).map(|x| (0..h).map(|y| at(x, y)).sum::<f32>() / h as f32).collect();
    let hf = |v: &[f32]| v.windows(3).map(|t| (t[1] - (t[0] + t[2]) * 0.5).abs()).sum::<f32>() / v.len().max(1) as f32;
    let (hr, hc) = (hf(&rows), hf(&cols));
    d.set(Dim::Scanlines, ((hr - hc) / (hr + hc + 1e-3)).max(0.0) * (hr * 40.0).min(1.0));

    // Compression blocks: steps across 8-pixel boundaries versus steps elsewhere.
    let (mut on, mut off, mut non, mut noff) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for y in 0..h {
        for x in 1..w {
            let s = (at(x, y) - at(x - 1, y)).abs();
            if x % 8 == 0 {
                on += s;
                non += 1.0;
            } else {
                off += s;
                noff += 1.0;
            }
        }
    }
    let (on, off) = (on / non.max(1.0), off / noff.max(1.0));
    d.set(Dim::Blocky, ((on - off) / (on + off + 1e-3)).max(0.0));
}

/// Share of pixels that sit in short runs of identical colour bounded by steps on both sides: the
/// signature of enlarged pixels (a flat fill is one long unbounded run and does not count).
fn pixelation(img: &Image) -> f32 {
    let (w, h) = (img.width, img.height);
    let diff = |a: [f32; 4], b: [f32; 4]| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0f32, f32::max);
    let mut inside = 0usize;
    for y in 0..h {
        let row = &img.data[y * w..(y + 1) * w];
        let mut start = 0;
        while start < w {
            let mut end = start + 1;
            while end < w && diff(row[end], row[start]) < 1e-4 {
                end += 1;
            }
            let len = end - start;
            // Bounded by visible steps on both sides, so smooth gradients and flat fills do not count.
            if start > 0
                && end < w
                && len >= 2
                && len <= w / 4
                && diff(row[start - 1], row[start]) > 0.004
                && diff(row[end], row[end - 1]) > 0.004
            {
                inside += len;
            }
            start = end;
        }
    }
    inside as f32 / (w * h).max(1) as f32
}

fn vignette(img: &Image) -> f32 {
    let (w, h) = (img.width as f32, img.height as f32);
    let (mut c, mut cn, mut e, mut en) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (i, p) in img.data.iter().enumerate() {
        let x = (i % img.width) as f32 / w - 0.5;
        let y = (i / img.width) as f32 / h - 0.5;
        let r = (x * x + y * y).sqrt() / std::f32::consts::FRAC_1_SQRT_2;
        if r < 0.35 {
            c += luma(*p);
            cn += 1.0;
        } else if r > 0.85 {
            e += luma(*p);
            en += 1.0;
        }
    }
    if cn == 0.0 || en == 0.0 {
        return 0.0;
    }
    ((c / cn - e / en) * 2.0).clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::{Params, catalog};
    use neofx::{Ctx, ops::kernel, sample};

    fn apply(op: &str, set: &[(&str, f64)]) -> (Descriptor, Descriptor) {
        let img = sample::scene(320, 200);
        let spec = catalog().get(op).expect("op");
        let mut p = Params::defaults(&spec.params);
        for (k, v) in set {
            p.set(k, neodag::Value::Num(*v));
        }
        let out = kernel(op).expect("kernel")(&img, &p, &Ctx::full(&img));
        (describe(&img), describe(&out))
    }

    #[test]
    fn dimensions_move_the_way_their_names_say() {
        let (a, b) = apply("white_balance", &[("temperature", 0.8)]);
        assert!(b.get(Dim::Warmth) > a.get(Dim::Warmth) + 0.05, "warming raises warmth");
        let (a, b) = apply("exposure", &[("ev", 1.0)]);
        assert!(b.get(Dim::Brightness) > a.get(Dim::Brightness) + 0.05);
        let (a, b) = apply("saturation", &[("amount", -1.0)]);
        assert!(b.get(Dim::Saturation) < a.get(Dim::Saturation) * 0.2 && b.get(Dim::Mono) > 0.9);
        let (a, b) = apply("grain", &[("amount", 0.8)]);
        assert!(b.get(Dim::Noise) > a.get(Dim::Noise) + 0.1, "grain raises noise: {} -> {}", a.get(Dim::Noise), b.get(Dim::Noise));
        let (a, b) = apply("scanlines", &[("intensity", 0.6), ("spacing", 3.0)]);
        assert!(b.get(Dim::Scanlines) > a.get(Dim::Scanlines) + 0.1);
        let (a, b) = apply("jpeg_rot", &[("quality", 4.0)]);
        assert!(b.get(Dim::Blocky) > a.get(Dim::Blocky) + 0.05);
        let (a, b) = apply("fade", &[("lift", 0.25)]);
        assert!(b.get(Dim::Black) > a.get(Dim::Black) + 0.2);
        let (a, b) = apply("vignette", &[("amount", -0.9)]);
        assert!(b.get(Dim::Vignette) > a.get(Dim::Vignette) + 0.05);
        let (a, b) = apply("pixelate", &[("cell", 12.0)]);
        assert!(b.get(Dim::Pixelated) > a.get(Dim::Pixelated) + 0.3);
    }
}
