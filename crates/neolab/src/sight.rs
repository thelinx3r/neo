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
