//! Looking at pictures: what a look did to a photo, measured on small renders.

use neofx::Image;
use neofx::color::{luma, oklab_to_rgb, rgb_to_oklab};

/// The colours a look gives to each tone, from the darkest to the lightest: what a colour ramp
/// needs to paint any other picture in them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub stops: [[f32; 3]; 5],
    /// How much of the picture's colour follows from its tones alone, `0..=1`. Near 1 for a
    /// duotone or a sepia print; near 0 when the photo's own colours show through.
    pub fit: f32,
}

const TONES: usize = 64;
/// Colour differences below this (in Oklab) are not seen as colour: a grey picture is all palette.
const GREY: f32 = 0.012;

/// Reads the palette of a picture.
pub fn palette(img: &Image) -> Palette {
    let mut sum = [[0.0f64; 3]; TONES];
    let mut count = [0.0f64; TONES];
    let tone = |p: [f32; 4]| luma(p).clamp(0.0, 1.0) * (TONES - 1) as f32;
    let labs: Vec<([f32; 3], f32)> = img.data.iter().map(|p| (rgb_to_oklab(*p), tone(*p))).collect();
    let mut mean = [0.0f64; 3];
    for (lab, t) in &labs {
        let i = (t.round() as usize).min(TONES - 1);
        for c in 0..3 {
            sum[i][c] += f64::from(lab[c]);
            mean[c] += f64::from(lab[c]);
        }
        count[i] += 1.0;
    }
    let n = labs.len().max(1) as f64;
    let mean = mean.map(|x| x / n);
    // A stop is the average colour of the tones around it; far tones count a little, so a stop no
    // pixel is near takes the colour of the nearest ones.
    let stop = |at: f64| -> [f32; 3] {
        let (mut c, mut w) = ([0.0f64; 3], 0.0f64);
        for i in 0..TONES {
            let d = (i as f64 / (TONES - 1) as f64 - at).abs();
            let k = (-(d / 0.09).powi(2)).exp() + 1e-5 * (-d * 12.0).exp();
            for (acc, s) in c.iter_mut().zip(sum[i]) {
                *acc += s * k;
            }
            w += count[i] * k;
        }
        c.map(|x| (x / w.max(1e-12)) as f32)
    };
    let stops: [[f32; 3]; 5] = std::array::from_fn(|i| stop(i as f64 / 4.0));
    let (mut left, mut all) = (0.0f64, 0.0f64);
    for (lab, t) in &labs {
        let x = t / (TONES - 1) as f32 * 4.0;
        let i = (x as usize).min(3);
        let f = x - i as f32;
        for c in 1..3 {
            let m = stops[i][c] + (stops[i + 1][c] - stops[i][c]) * f;
            left += f64::from(lab[c] - m).powi(2);
            all += (f64::from(lab[c]) - mean[c]).powi(2);
        }
    }
    let grey = f64::from(GREY * GREY) * n;
    let fit = (1.0 - left / (all + grey)).clamp(0.0, 1.0) as f32;
    let stops = stops.map(|s| {
        let c = oklab_to_rgb(s, 1.0);
        [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]
    });
    Palette { stops, fit }
}

/// Side of the grid shapes are compared on.
const SHAPES: usize = 48;

/// Lights and darks on a small grid, whatever the picture's size.
fn shapes(img: &Image) -> (Vec<f32>, usize, usize) {
    let s = img.downscale(SHAPES);
    (s.data.iter().map(|p| luma(*p)).collect(), s.width, s.height)
}

/// Where the outlines are: the steepness of the lights and darks, on a small grid.
fn outlines(img: &Image) -> Vec<f32> {
    let (l, w, h) = shapes(img);
    let at = |x: usize, y: usize| l[y.min(h - 1) * w + x.min(w - 1)];
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let dx = at(x + 1, y) - at(x.saturating_sub(1), y);
            let dy = at(x, y + 1) - at(x, y.saturating_sub(1));
            dx.hypot(dy).sqrt()
        })
        .collect()
}

fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len()).max(1) as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut ab, mut aa, mut bb) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    if aa * bb > 1e-12 { ab / (aa * bb).sqrt() } else { 0.0 }
}

/// How well the photo can still be recognised in a picture made of it: whether its outlines are
/// where they were, `0..=1`. Turning colours around or drawing in lines keeps it high; blur, heavy
/// mosaics and noise lower it. (A picture bent out of shape scores low too, and may mean to.)
pub fn likeness(photo: &Image, picture: &Image) -> f32 {
    correlation(&outlines(photo), &outlines(picture)).max(0.0)
}

/// What a picture looks like, in a few numbers: its tones, its colours, its texture and where
/// things are. Two pictures that look alike are close; see [`Sight::distance`].
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    /// Share of the picture darker than each of eight levels.
    tones: [f32; 8],
    /// Average colour (Oklab a, b) of the darks, the middle and the lights, and how colourful.
    colours: [f32; 7],
    /// Strength of detail at four sizes, finest first.
    texture: [f32; 4],
    /// Lab of a 5 × 5 grid.
    layout: Vec<f32>,
    /// How much the picture has to show: 0 for a blank or drowned one, 1 for a clear one.
    pub presence: f32,
}

const GRID: usize = 5;

impl Sight {
    pub fn of(img: &Image) -> Self {
        let n = img.data.len().max(1) as f32;
        let mut tones = [0.0f32; 8];
        let mut zone = [[0.0f32; 3]; 3];
        let (mut chroma, mut drowned, mut mean, mut square) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut cells = vec![[0.0f32; 4]; GRID * GRID];
        for (i, p) in img.data.iter().enumerate() {
            let lab = rgb_to_oklab(*p);
            let l = lab[0].clamp(0.0, 1.0);
            for (k, t) in tones.iter_mut().enumerate() {
                if l < (k as f32 + 1.0) / 9.0 {
                    *t += 1.0 / n;
                }
            }
            let z = &mut zone[((l * 3.0) as usize).min(2)];
            *z = [z[0] + lab[1], z[1] + lab[2], z[2] + 1.0];
            chroma += lab[1].hypot(lab[2]) / n;
            mean += l / n;
            square += l * l / n;
            if !(0.12..=0.985).contains(&l) {
                drowned += 1.0 / n;
            }
            let (x, y) = (i % img.width, i / img.width);
            let c = &mut cells[(y * GRID / img.height) * GRID + x * GRID / img.width];
            *c = [c[0] + lab[0], c[1] + lab[1], c[2] + lab[2], c[3] + 1.0];
        }
        let mut colours = [0.0f32; 7];
        for (k, z) in zone.iter().enumerate() {
            // A zone with few pixels says little about the picture's colour.
            let w = (z[2] / n * 6.0).min(1.0) / z[2].max(1.0);
            colours[k * 2] = z[0] * w;
            colours[k * 2 + 1] = z[1] * w;
        }
        colours[6] = chroma;
        let mut texture = [0.0f32; 4];
        let (mut l, mut w, mut h): (Vec<f32>, usize, usize) = (img.data.iter().map(|p| luma(*p)).collect(), img.width, img.height);
        for t in &mut texture {
            if w < 4 || h < 4 {
                break;
            }
            let (hw, hh) = (w / 2, h / 2);
            let mut half = vec![0.0f32; hw * hh];
            let mut detail = 0.0f32;
            for y in 0..hh {
                for x in 0..hw {
                    let q = [l[2 * y * w + 2 * x], l[2 * y * w + 2 * x + 1], l[(2 * y + 1) * w + 2 * x], l[(2 * y + 1) * w + 2 * x + 1]];
                    let m = q.iter().sum::<f32>() / 4.0;
                    detail += q.iter().map(|v| (v - m).abs()).sum::<f32>() / 4.0;
                    half[y * hw + x] = m;
                }
            }
            // Eyes tell a little texture from none better than a lot from more.
            *t = (detail / (hw * hh) as f32).sqrt();
            (l, w, h) = (half, hw, hh);
        }
        let layout = cells.iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| v / c[3].max(1.0))).collect();
        let contrast = (square - mean * mean).max(0.0).sqrt();
        let step = neofx::color::smoothstep;
        let presence = step(0.03, 0.11, contrast) * (1.0 - step(0.55, 0.95, drowned));
        Self { tones, colours, texture, layout, presence }
    }

    /// How different two pictures look: about 1 for two unrelated looks of the same photo.
    pub fn distance(&self, other: &Sight) -> f32 {
        fn gap(a: &[f32], b: &[f32]) -> f32 {
            (a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / a.len().max(1) as f32).sqrt()
        }
        let parts = [
            gap(&self.tones, &other.tones) / TYPICAL[0],
            gap(&self.colours, &other.colours) / TYPICAL[1],
            gap(&self.texture, &other.texture) / TYPICAL[2],
            gap(&self.layout, &other.layout) / TYPICAL[3],
        ];
        (parts.iter().map(|p| p * p).sum::<f32>() / 4.0).sqrt()
    }

    #[doc(hidden)]
    pub fn parts(&self, other: &Sight) -> [f32; 4] {
        fn gap(a: &[f32], b: &[f32]) -> f32 {
            (a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / a.len().max(1) as f32).sqrt()
        }
        [
            gap(&self.tones, &other.tones),
            gap(&self.colours, &other.colours),
            gap(&self.texture, &other.texture),
            gap(&self.layout, &other.layout),
        ]
    }
}

/// The usual difference between two looks of the library in tones, colours, texture and layout.
const TYPICAL: [f32; 4] = [0.2, 0.05, 0.05, 0.12];
