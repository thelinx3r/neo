//! What a picture looks like, in numbers: enough for the model to notice that a draft went too
//! dark, lost its colours or no longer shows what it was a photo of, and to put it right before
//! the person sees it.

use std::fmt::Write as _;

use neofx::Image;
use neofx::color::rgb_to_oklab;

/// Longest side measured.
const SIDE: usize = 192;

/// The readings of one picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Readings {
    /// Mean lightness, 0 to 1.
    pub light: f32,
    /// Spread of lightness, 0 to about 0.5.
    pub contrast: f32,
    /// Shares of the picture without detail in the blacks and in the whites.
    pub crushed: f32,
    pub blown: f32,
    /// Mean strength of colour, 0 to about 0.3.
    pub colour: f32,
    /// Cool (below 0) to warm (above).
    pub warmth: f32,
    /// The colours that fill the picture, with their shares, largest first.
    pub palette: Vec<([u8; 3], f32)>,
    /// How far the picture is from the photo it was made from, 0 to 1.
    pub change: f32,
    /// How much of the photo's drawing (its edges and shapes) is still there, 0 to 1.
    pub kept: f32,
}

struct Labs {
    width: usize,
    height: usize,
    data: Vec<[f32; 3]>,
}

fn labs(img: &Image) -> Labs {
    let small = img.downscale(SIDE);
    Labs { width: small.width, height: small.height, data: small.data.iter().map(|p| rgb_to_oklab(*p)).collect() }
}

/// Measures `img`, made from `photo` (the photo itself for its own readings).
pub fn read(img: &Image, photo: &Image) -> Readings {
    let a = labs(img);
    let n = a.data.len().max(1) as f32;
    let light = a.data.iter().map(|c| c[0]).sum::<f32>() / n;
    let contrast = (a.data.iter().map(|c| (c[0] - light).powi(2)).sum::<f32>() / n).sqrt();
    let share = |f: &dyn Fn(&[f32; 3]) -> bool| a.data.iter().filter(|c| f(c)).count() as f32 / n;
    let mut out = Readings {
        light,
        contrast,
        crushed: share(&|c| c[0] < 0.12),
        blown: share(&|c| c[0] > 0.985),
        colour: a.data.iter().map(|c| c[1].hypot(c[2])).sum::<f32>() / n,
        warmth: a.data.iter().map(|c| c[2] + 0.5 * c[1]).sum::<f32>() / n,
        palette: palette(&a),
        change: 0.0,
        kept: 1.0,
    };
    let b = labs(photo);
    if (a.width, a.height) == (b.width, b.height) {
        out.change = distance(&a, &b);
        out.kept = alike(&drawing(&a), &drawing(&b));
    }
    out
}

/// How different two pictures of one size look, 0 to 1.
pub fn apart(a: &Image, b: &Image) -> f32 {
    let (a, b) = (labs(a), labs(b));
    if (a.width, a.height) != (b.width, b.height) {
        return 1.0;
    }
    distance(&a, &b)
}

/// How far apart two colors look; a hundredth or two can just be told.
fn far(x: &[f32; 3], y: &[f32; 3]) -> f32 {
    ((x[0] - y[0]).powi(2) + 4.0 * ((x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2))).sqrt()
}

/// Pixels picked from all over a picture. They are picked, not averaged, so grain and fine lines
/// count for what they are.
#[derive(Clone, Debug)]
pub struct Sample {
    size: (usize, usize),
    data: Vec<[f32; 3]>,
}

pub fn sample(img: &Image) -> Sample {
    let step = (img.width.max(img.height) / 320).max(1);
    let mut data = Vec::new();
    for y in (0..img.height).step_by(step) {
        data.extend((0..img.width).step_by(step).map(|x| rgb_to_oklab(img.data[y * img.width + x])));
    }
    Sample { size: (img.width, img.height), data }
}

/// What a step does to a picture: how much, where, and which way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    /// How different the picture looks, 0 to 1, measured as [`Readings::change`] is.
    pub change: f32,
    /// The share of the picture that looks different at all.
    pub share: f32,
    /// The share that looks plainly different, such as where a glint or a speck of dust sits.
    pub plain: f32,
    /// How much lighter, warmer and more colorful it is.
    pub light: f32,
    pub warmth: f32,
    pub colour: f32,
}

/// Compares a picture before and after a step; `None` when they are not of one size.
pub fn touch(before: &Sample, after: &Sample) -> Option<Touch> {
    if before.size != after.size || before.data.is_empty() {
        return None;
    }
    let n = before.data.len() as f32;
    let mut t = Touch::default();
    for (a, b) in before.data.iter().zip(&after.data) {
        let d = far(a, b);
        t.change += d * 2.0;
        t.share += f32::from(d > 0.015);
        t.plain += f32::from(d > 0.1);
        t.light += b[0] - a[0];
        t.warmth += b[2] - a[2] + 0.5 * (b[1] - a[1]);
        t.colour += b[1].hypot(b[2]) - a[1].hypot(a[2]);
    }
    let change = (t.change / n).min(1.0);
    Some(Touch { change, share: t.share / n, plain: t.plain / n, light: t.light / n, warmth: t.warmth / n, colour: t.colour / n })
}

impl Touch {
    /// Whether nobody could see it.
    pub fn is_nothing(&self) -> bool {
        self.share < 0.0005
    }

    /// Whether it is too little for a dial of its own: faint all over, and plain nowhere.
    pub fn is_weak(&self) -> bool {
        self.change < 0.012 && self.plain < 0.002
    }

    /// What it does in a few words, such as "changes 12%, darker, warmer".
    pub fn line(&self) -> String {
        if self.is_nothing() {
            return "changes NOTHING anyone can see".into();
        }
        let few = |x: f32| if x < 0.01 { "under 1%".to_owned() } else { percent(x) };
        let mut out = format!("changes {}", few(self.change));
        if self.share < 0.5 {
            let _ = write!(out, " in {} of the picture", few(self.share));
        }
        for (x, least, up, down) in [
            (self.light, 0.015, "lighter", "darker"),
            (self.warmth, 0.008, "warmer", "cooler"),
            (self.colour, 0.008, "more color", "less color"),
        ] {
            if x.abs() > least {
                let _ = write!(out, ", {}", if x > 0.0 { up } else { down });
            }
        }
        out
    }
}

fn distance(a: &Labs, b: &Labs) -> f32 {
    (a.data.iter().zip(&b.data).map(|(x, y)| far(x, y)).sum::<f32>() / a.data.len().max(1) as f32 * 2.0).min(1.0)
}

/// The strength of the edges around each spot, softened, so shapes count and texture does not.
fn drawing(p: &Labs) -> Vec<f32> {
    let (w, h) = (p.width, p.height);
    let cell = 6;
    let (cw, ch) = (w.div_ceil(cell), h.div_ceil(cell));
    // Lightness and colour of coarse cells.
    let mut cells = vec![([0.0f32; 3], 0.0f32); cw * ch];
    for (i, c) in p.data.iter().enumerate() {
        let slot = &mut cells[(i / w) / cell * cw + (i % w) / cell];
        for k in 0..3 {
            slot.0[k] += c[k];
        }
        slot.1 += 1.0;
    }
    let mean: Vec<[f32; 3]> = cells.iter().map(|(s, n)| s.map(|x| x / n.max(1.0))).collect();
    let mut out = Vec::with_capacity(cw * ch);
    for y in 0..ch {
        for x in 0..cw {
            let here = mean[y * cw + x];
            let step = |x2: usize, y2: usize| {
                let there = mean[y2.min(ch - 1) * cw + x2.min(cw - 1)];
                (0..3).map(|k| (here[k] - there[k]).powi(2)).sum::<f32>().sqrt()
            };
            out.push(step(x + 1, y) + step(x, y + 1));
        }
    }
    out
}

/// The correlation of two maps, 0 (nothing in common) to 1.
fn alike(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().max(1) as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma).powi(2);
        bb += (y - mb).powi(2);
    }
    if aa < 1e-9 || bb < 1e-9 { 0.0 } else { (ab / (aa * bb).sqrt()).clamp(0.0, 1.0) }
}

fn palette(p: &Labs) -> Vec<([u8; 3], f32)> {
    // Coarse bins of colour, then the largest that are not near-copies of each other.
    let mut bins: std::collections::BTreeMap<(i32, i32, i32), ([f32; 3], f32)> = std::collections::BTreeMap::new();
    for c in &p.data {
        let key = ((c[0] * 6.0) as i32, (c[1] * 16.0).round() as i32, (c[2] * 16.0).round() as i32);
        let b = bins.entry(key).or_default();
        for k in 0..3 {
            b.0[k] += c[k];
        }
        b.1 += 1.0;
    }
    let mut all: Vec<([f32; 3], f32)> = bins.into_values().map(|(s, n)| (s.map(|x| x / n), n)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out: Vec<([f32; 3], f32)> = Vec::new();
    for (c, n) in all {
        let near = |o: &[f32; 3]| ((o[0] - c[0]).powi(2) + 3.0 * ((o[1] - c[1]).powi(2) + (o[2] - c[2]).powi(2))).sqrt() < 0.16;
        match out.iter().position(|(o, _)| near(o)) {
            Some(i) => out[i].1 += n,
            None if out.len() < 5 => out.push((c, n)),
            None => {}
        }
    }
    let total = p.data.len().max(1) as f32;
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.into_iter()
        .map(|(c, n)| {
            let rgb = neofx::color::oklab_to_rgb(c, 1.0);
            ([0, 1, 2].map(|i| (rgb[i].clamp(0.0, 1.0) * 255.0).round() as u8), n / total)
        })
        .collect()
}

fn percent(x: f32) -> String {
    format!("{:.0}%", x * 100.0)
}

impl Readings {
    /// The readings as one line.
    pub fn line(&self) -> String {
        let mut out = format!(
            "light {}, contrast {}, color {}, {}, crushed blacks {}, blown whites {}, palette",
            percent(self.light),
            percent((self.contrast * 3.3).min(1.0)),
            percent((self.colour * 5.0).min(1.0)),
            match self.warmth {
                w if w > 0.05 => "very warm",
                w if w > 0.015 => "warm",
                w if w < -0.05 => "very cool",
                w if w < -0.015 => "cool",
                _ => "neutral",
            },
            percent(self.crushed),
            percent(self.blown),
        );
        for ([r, g, b], share) in self.palette.iter().filter(|(_, s)| *s >= 0.03) {
            let _ = write!(out, " #{r:02x}{g:02x}{b:02x} {}", percent(*share));
        }
        out
    }

    /// The readings of a draft, against those of the photo it was made from.
    pub fn against(&self, photo: &Self) -> String {
        let mut out = format!("{}. Change from the photo {}, drawing kept {}.", self.line(), percent(self.change), percent(self.kept));
        for w in self.warnings(photo) {
            let _ = write!(out, " Careful: {w}.");
        }
        out
    }

    /// What probably went wrong.
    pub fn warnings(&self, photo: &Self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.crushed > 0.35 && self.crushed > photo.crushed + 0.2 {
            out.push("much of the picture is solid black");
        }
        if self.blown > 0.3 && self.blown > photo.blown + 0.2 {
            out.push("much of the picture is solid white");
        }
        if self.contrast < 0.05 {
            out.push("it is almost one flat tone");
        }
        if self.kept < 0.25 {
            out.push("the subject may no longer be readable");
        }
        if self.change < 0.03 {
            out.push("it hardly differs from the photo");
        }
        out
    }

    /// Whether the picture came out as next to nothing: one flat tone, or solid black or white.
    pub fn is_broken(&self) -> bool {
        self.contrast < 0.012 || self.crushed > 0.97 || self.blown > 0.97
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_tell_a_photo_from_its_ruins() {
        let photo = neofx::sample::scene(320, 200);
        let own = read(&photo, &photo);
        assert!(own.change < 1e-6 && own.kept > 0.999, "{own:?}");
        assert!(!own.is_broken());
        let black = Image::filled(320, 200, [0.0, 0.0, 0.0, 1.0]);
        let r = read(&black, &photo);
        assert!(r.is_broken() && r.change > own.change);
        assert!(r.warnings(&own).len() >= 2, "{:?}", r.warnings(&own));
        let warm = photo.with_data(photo.data.iter().map(|p| [(p[0] * 1.2).min(1.0), p[1], p[2] * 0.7, p[3]]).collect());
        let r = read(&warm, &photo);
        assert!(r.warmth > own.warmth && r.kept > 0.7, "{r:?}");
        assert!(r.warnings(&own).is_empty(), "{:?}", r.warnings(&own));
    }

    #[test]
    fn a_touch_says_how_much_where_and_which_way() {
        let photo = neofx::sample::scene(320, 200);
        let was = sample(&photo);
        let own = touch(&was, &was).expect("one size");
        assert!(own.is_nothing() && own.line().contains("NOTHING"), "{own:?}");
        let mut dark = photo.clone();
        for p in dark.data.iter_mut().take(320 * 20) {
            *p = [p[0] * 0.3, p[1] * 0.3, p[2] * 0.3, p[3]];
        }
        let t = touch(&was, &sample(&dark)).expect("one size");
        assert!(t.share > 0.05 && t.share < 0.12 && t.light < 0.0, "{t:?}");
        assert!(t.line().contains("of the picture"), "{}", t.line());
        assert!(touch(&was, &sample(&neofx::sample::scene(100, 100))).is_none());
        // A few bright glints are worth a dial; a veil that can hardly be told is not.
        let with = |f: &dyn Fn(usize, f32) -> f32| {
            let mut img = photo.clone();
            for (i, p) in img.data.iter_mut().enumerate() {
                *p = [f(i, p[0]), f(i, p[1]), f(i, p[2]), p[3]];
            }
            touch(&was, &sample(&img)).expect("one size")
        };
        let glints = with(&|i, v| if i % 200 == 0 { 1.0 - v.round() } else { v });
        let veil = with(&|_, v| v * 1.004);
        assert!(glints.change < 0.012 && !glints.is_weak(), "{glints:?}");
        assert!(veil.is_weak(), "{veil:?}");
    }
}
