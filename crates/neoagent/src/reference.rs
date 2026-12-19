//! Matching a reference image.
//!
//! The reference and the working image are both placed in Look Space. Tone and colour are then
//! *fitted* with genesis operations, each setting found by measuring real renders (levels from the
//! luminance percentiles, then saturation, white balance and split toning), and texture is matched
//! where the reference clearly has more of it (grain, vignette, fringing, scanlines, compression
//! blocks, pixels, posterisation, softness). Only dimensions that describe a *look* are matched:
//! which hues an image contains, how much detail and which way its edges run belong to its subject.
//!
//! Alongside the fit, the reference is *classified*: which vocabulary concepts explain the
//! difference (matching pursuit in Look Space), and which library looks come closest to it.

use std::collections::BTreeMap;

use neodag::{Graph, NodeId};
use neofx::color::{hue_color, rgb_to_oklab};
use neofx::{Image, RenderError, Renderer};

use crate::descriptor::{Descriptor, Dim, TEXTURE_CROP, center_crop};
use crate::lexicon::{Concept, LEXICON};
use crate::library::Library;
use crate::probe::{Probe, Step};

/// The dimensions a reference match tries to reproduce.
pub const MATCH_DIMS: [Dim; 21] = [
    Dim::Brightness,
    Dim::Contrast,
    Dim::Black,
    Dim::White,
    Dim::Midtone,
    Dim::Saturation,
    Dim::Warmth,
    Dim::Tint,
    Dim::ShadowWarmth,
    Dim::ShadowTint,
    Dim::HighWarmth,
    Dim::HighTint,
    Dim::Mono,
    Dim::Noise,
    Dim::Vignette,
    Dim::Fringe,
    Dim::Scanlines,
    Dim::Blocky,
    Dim::Posterized,
    Dim::Pixelated,
    Dim::Sharpness,
];

/// A fitted match: tone-and-colour steps and texture steps.
#[derive(Clone, Debug, Default)]
pub struct Fit {
    pub tone: Vec<Step>,
    pub texture: Vec<Step>,
    pub notes: Vec<String>,
}

struct Fitter<'a> {
    probe: &'a Probe,
    r: &'a mut Renderer,
    g: &'a Graph,
    hashes: BTreeMap<String, u64>,
    prefix: Vec<Step>,
}

impl Fitter<'_> {
    fn chain(&self, a: &[Step], b: &[Step], extra: Option<&Step>) -> Vec<Step> {
        self.prefix.iter().chain(a).chain(b).chain(extra).cloned().collect()
    }

    fn tone(&mut self, steps: &[Step]) -> Result<Descriptor, RenderError> {
        self.probe.measure_tone(self.r, self.g, &self.hashes, steps)
    }

    fn full(&mut self, steps: &[Step]) -> Result<Descriptor, RenderError> {
        self.probe.measure(self.r, self.g, &self.hashes, steps)
    }
}

/// Finds `x` in `[lo, hi]` where a monotonic measurement reaches `target` (regula falsi, Illinois
/// variant), returning the closest end when the target is out of reach.
fn solve(lo: f64, hi: f64, target: f32, mut f: impl FnMut(f64) -> Result<f32, RenderError>) -> Result<f64, RenderError> {
    let (mut a, mut b) = (lo, hi);
    let (mut fa, mut fb) = (f(a)? - target, f(b)? - target);
    if fa.signum() == fb.signum() {
        return Ok(if fa.abs() <= fb.abs() { a } else { b });
    }
    let mut side = 0;
    let mut best = if fa.abs() < fb.abs() { (a, fa) } else { (b, fb) };
    for _ in 0..7 {
        let x = (a * f64::from(fb) - b * f64::from(fa)) / f64::from(fb - fa);
        let fx = f(x)? - target;
        if fx.abs() < best.1.abs() {
            best = (x, fx);
        }
        if fx.abs() < 0.004 {
            break;
        }
        if fx.signum() == fb.signum() {
            b = x;
            fb = fx;
            if side == -1 {
                fa *= 0.5;
            }
            side = -1;
        } else {
            a = x;
            fa = fx;
            if side == 1 {
                fb *= 0.5;
            }
            side = 1;
        }
    }
    Ok(best.0)
}

/// Golden-section minimisation of `f` on `[lo, hi]`.
fn minimize(lo: f64, hi: f64, mut f: impl FnMut(f64) -> Result<f32, RenderError>) -> Result<f64, RenderError> {
    let k = (5f64.sqrt() - 1.0) / 2.0;
    let (mut a, mut b) = (lo, hi);
    let mut c = b - k * (b - a);
    let mut d = a + k * (b - a);
    let (mut fc, mut fd) = (f(c)?, f(d)?);
    for _ in 0..8 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - k * (b - a);
            fc = f(c)?;
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + k * (b - a);
            fd = f(d)?;
        }
    }
    Ok((a + b) / 2.0)
}

/// The hue (on the HSL wheel the colour settings use) whose OKLab direction is closest to `(a, b)`.
fn hue_for(a: f32, b: f32) -> f64 {
    let want = b.atan2(a);
    (0..180)
        .map(|i| i as f32 * 2.0)
        .min_by(|x, y| {
            let ang = |h: f32| {
                let c = hue_color(h);
                let lab = rgb_to_oklab([c[0], c[1], c[2], 1.0]);
                let d = lab[2].atan2(lab[1]) - want;
                d.sin().atan2(d.cos()).abs()
            };
            ang(*x).total_cmp(&ang(*y))
        })
        .map_or(0.0, f64::from)
}

/// The typical side of enlarged pixels in an image (median length of short flat runs).
fn pixel_cell(img: &Image) -> Option<f64> {
    let same = |a: [f32; 4], b: [f32; 4]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4);
    let mut runs = Vec::new();
    for y in 0..img.height {
        let row = &img.data[y * img.width..(y + 1) * img.width];
        let mut s = 0;
        while s < row.len() {
            let mut e = s + 1;
            while e < row.len() && same(row[e], row[s]) {
                e += 1;
            }
            if s > 0 && e < row.len() && e - s >= 2 {
                runs.push(e - s);
            }
            s = e;
        }
    }
    if runs.len() < 16 {
        return None;
    }
    runs.sort_unstable();
    Some(runs[runs.len() / 2] as f64)
}

/// How many distinct levels the red channel uses, if few (posterisation).
fn levels_used(img: &Image) -> Option<i64> {
    let mut seen = [false; 256];
    for p in &img.data {
        seen[(p[0].clamp(0.0, 1.0) * 255.0).round() as usize] = true;
    }
    let n = seen.iter().filter(|s| **s).count() as i64;
    (2..=24).contains(&n).then_some(n)
}

/// Fits tone, colour and texture so that `prefix` followed by the fit takes the probe to `goal`.
pub fn fit(probe: &Probe, r: &mut Renderer, g: &Graph, prefix: &[Step], goal: &Descriptor, reference: &Image) -> Result<Fit, RenderError> {
    let mut f = Fitter { probe, r, g, hashes: neofx::render::structure_hashes(g), prefix: prefix.to_vec() };
    let mut tone: Vec<Step> = Vec::new();
    let mut notes = Vec::new();
    let mut cur = f.tone(&f.chain(&[], &[], None))?;

    // Monochrome, possibly toned.
    let mono = goal.get(Dim::Mono) > 0.75 && cur.get(Dim::Mono) < 0.5;
    if mono {
        tone.push(Step::genesis("monochrome", &[("red", 0.3), ("green", 0.59), ("blue", 0.11)]));
        if goal.get(Dim::Saturation) > 0.03 {
            let hue = hue_for(goal.get(Dim::Tint), goal.get(Dim::Warmth));
            let base = Step::genesis("colorize", &[("hue", hue), ("saturation", 0.2)]);
            let s = solve(0.0, 1.0, goal.get(Dim::Saturation), |x| {
                Ok(f.tone(&f.chain(&tone, &[base.clone().with("saturation", x)], None))?.get(Dim::Saturation))
            })?;
            tone.push(base.with("saturation", s));
        }
        cur = f.tone(&f.chain(&tone, &[], None))?;
    }

    // Levels: black point, white point and midtones from the luminance percentiles.
    let (p2, p50, p98) = (cur.get(Dim::Black) / 2.0, cur.get(Dim::Midtone), cur.get(Dim::White));
    let (g2, g50, g98) = (goal.get(Dim::Black) / 2.0, goal.get(Dim::Midtone), goal.get(Dim::White));
    if (p2 - g2).abs() > 0.015 || (p50 - g50).abs() > 0.02 || (p98 - g98).abs() > 0.02 {
        let ib = f64::from((p2 * 0.9).clamp(0.0, 0.5));
        let iw = f64::from((p98 + 0.01).clamp(0.5, 1.0));
        let t = ((f64::from(p50) - ib) / (iw - ib)).clamp(0.02, 0.98);
        let t2 = ((f64::from(g50) - f64::from(g2)) / f64::from((g98 - g2).max(0.05))).clamp(0.02, 0.98);
        let gamma = (t.ln() / t2.ln()).clamp(0.25, 4.0);
        let mut lv = Step::genesis(
            "levels",
            &[("in_black", ib), ("in_white", iw), ("gamma", gamma), ("out_black", f64::from(g2)), ("out_white", f64::from(g98))],
        );
        let x = solve(0.0, 0.45, goal.get(Dim::Black), |x| {
            Ok(f.tone(&f.chain(&tone, &[lv.clone().with("out_black", x)], None))?.get(Dim::Black))
        })?;
        lv = lv.with("out_black", x);
        let x = solve(0.55, 1.0, goal.get(Dim::White), |x| {
            Ok(f.tone(&f.chain(&tone, &[lv.clone().with("out_white", x)], None))?.get(Dim::White))
        })?;
        lv = lv.with("out_white", x);
        let x = solve(0.25, 4.0, goal.get(Dim::Midtone), |x| {
            Ok(f.tone(&f.chain(&tone, &[lv.clone().with("gamma", x)], None))?.get(Dim::Midtone))
        })?;
        lv = lv.with("gamma", x);
        tone.push(lv);
        cur = f.tone(&f.chain(&tone, &[], None))?;
    }

    if !mono {
        // Colourfulness.
        if (goal.get(Dim::Saturation) - cur.get(Dim::Saturation)).abs() > 0.03 {
            let base = Step::genesis("saturation", &[]);
            let x = solve(-1.0, 1.0, goal.get(Dim::Saturation), |x| {
                Ok(f.tone(&f.chain(&tone, &[base.clone().with("amount", x)], None))?.get(Dim::Saturation))
            })?;
            tone.push(base.with("amount", x));
            cur = f.tone(&f.chain(&tone, &[], None))?;
        }
        // White balance: temperature for blue–amber, tint for green–magenta.
        if (goal.get(Dim::Warmth) - cur.get(Dim::Warmth)).abs() > 0.03 || (goal.get(Dim::Tint) - cur.get(Dim::Tint)).abs() > 0.03 {
            let mut wb = Step::genesis("white_balance", &[("temperature", 0.0), ("tint", 0.0)]);
            for _ in 0..2 {
                let x = solve(-1.0, 1.0, goal.get(Dim::Warmth), |x| {
                    Ok(f.tone(&f.chain(&tone, &[wb.clone().with("temperature", x)], None))?.get(Dim::Warmth))
                })?;
                wb = wb.with("temperature", x);
                let x = solve(-1.0, 1.0, goal.get(Dim::Tint), |x| {
                    Ok(f.tone(&f.chain(&tone, &[wb.clone().with("tint", x)], None))?.get(Dim::Tint))
                })?;
                wb = wb.with("tint", x);
            }
            tone.push(wb);
            cur = f.tone(&f.chain(&tone, &[], None))?;
        }
        // Split toning: what casts remain in the shadows and highlights.
        let ds = (goal.get(Dim::ShadowTint) - cur.get(Dim::ShadowTint), goal.get(Dim::ShadowWarmth) - cur.get(Dim::ShadowWarmth));
        let dh = (goal.get(Dim::HighTint) - cur.get(Dim::HighTint), goal.get(Dim::HighWarmth) - cur.get(Dim::HighWarmth));
        let big = |d: (f32, f32)| (d.0 * d.0 + d.1 * d.1).sqrt() > 0.08;
        if big(ds) || big(dh) {
            let mut st = Step::genesis("split_tone", &[("shadow_amount", 0.0), ("highlight_amount", 0.0), ("balance", 0.0)]);
            let zone = |d: &Descriptor, shadows: bool| {
                if shadows {
                    (goal.get(Dim::ShadowTint) - d.get(Dim::ShadowTint)).powi(2)
                        + (goal.get(Dim::ShadowWarmth) - d.get(Dim::ShadowWarmth)).powi(2)
                } else {
                    (goal.get(Dim::HighTint) - d.get(Dim::HighTint)).powi(2) + (goal.get(Dim::HighWarmth) - d.get(Dim::HighWarmth)).powi(2)
                }
            };
            for (shadows, d) in [(true, ds), (false, dh)] {
                if !big(d) {
                    continue;
                }
                let (hk, ak) = if shadows { ("shadow_hue", "shadow_amount") } else { ("highlight_hue", "highlight_amount") };
                st = st.with(hk, hue_for(d.0, d.1));
                let x = minimize(0.0, 0.7, |x| Ok(zone(&f.tone(&f.chain(&tone, &[st.clone().with(ak, x)], None))?, shadows)))?;
                st = st.with(ak, x);
            }
            if st.values.num("shadow_amount") > 0.03 || st.values.num("highlight_amount") > 0.03 {
                tone.push(st);
            }
        }
    }

    // Texture, measured at full resolution.
    let mut texture: Vec<Step> = Vec::new();
    let refc = center_crop(reference, TEXTURE_CROP);
    let mut cur = f.full(&f.chain(&tone, &[], None))?;
    let mut add = |f: &mut Fitter, texture: &mut Vec<Step>, cur: &mut Descriptor, step: Step, note: String| -> Result<(), RenderError> {
        texture.push(step);
        notes.push(note);
        *cur = f.full(&f.chain(&tone, texture, None))?;
        Ok(())
    };
    if goal.get(Dim::Pixelated) > 0.25 && cur.get(Dim::Pixelated) < 0.1 {
        let cell = pixel_cell(&refc).unwrap_or(8.0).clamp(2.0, 64.0);
        add(&mut f, &mut texture, &mut cur, Step::genesis("pixelate", &[("cell", cell)]), format!("pixels of {cell:.0} px"))?;
    }
    if goal.get(Dim::Posterized) - cur.get(Dim::Posterized) > 0.25 {
        let n = levels_used(&refc).unwrap_or(6);
        add(&mut f, &mut texture, &mut cur, Step::genesis("posterize", &[("levels", n as f64)]), format!("posterised to {n} levels"))?;
    }
    if goal.get(Dim::Blocky) - cur.get(Dim::Blocky) > 0.06 {
        let x = solve(2.0, 60.0, goal.get(Dim::Blocky), |x| {
            Ok(f.full(&f.chain(&tone, &texture, Some(&Step::genesis("jpeg_rot", &[("quality", x)]))))?.get(Dim::Blocky))
        })?;
        add(&mut f, &mut texture, &mut cur, Step::genesis("jpeg_rot", &[("quality", x)]), format!("compression at quality {x:.0}"))?;
    }
    if goal.get(Dim::Sharpness) < 0.55 * cur.get(Dim::Sharpness) {
        let x = solve(0.0, 6.0, goal.get(Dim::Sharpness), |x| {
            Ok(f.full(&f.chain(&tone, &texture, Some(&Step::genesis("blur", &[("radius", x)]))))?.get(Dim::Sharpness))
        })?;
        if x > 0.3 {
            add(&mut f, &mut texture, &mut cur, Step::genesis("blur", &[("radius", x)]), format!("softened by {x:.1} px"))?;
        }
    }
    if goal.get(Dim::Scanlines) - cur.get(Dim::Scanlines) > 0.08 {
        let x = solve(0.0, 1.0, goal.get(Dim::Scanlines), |x| {
            Ok(f.full(&f.chain(&tone, &texture, Some(&Step::genesis("scanlines", &[("intensity", x)]))))?.get(Dim::Scanlines))
        })?;
        add(&mut f, &mut texture, &mut cur, Step::genesis("scanlines", &[("intensity", x)]), format!("scanlines at {:.0}%", x * 100.0))?;
    }
    if goal.get(Dim::Fringe) - cur.get(Dim::Fringe) > 0.04 {
        let x = solve(0.0, 16.0, goal.get(Dim::Fringe), |x| {
            Ok(f.full(&f.chain(&tone, &texture, Some(&Step::genesis("chromatic_aberration", &[("amount", x)]))))?.get(Dim::Fringe))
        })?;
        add(
            &mut f,
            &mut texture,
            &mut cur,
            Step::genesis("chromatic_aberration", &[("amount", x)]),
            format!("colour fringing of {x:.1} px"),
        )?;
    }
    if (goal.get(Dim::Vignette) - cur.get(Dim::Vignette)).abs() > 0.05 {
        let x = solve(1.0, -1.0, goal.get(Dim::Vignette), |x| {
            Ok(f.full(&f.chain(&tone, &texture, Some(&Step::genesis("vignette", &[("amount", x)]))))?.get(Dim::Vignette))
        })?;
        add(&mut f, &mut texture, &mut cur, Step::genesis("vignette", &[("amount", x)]), format!("vignette {:+.0}%", x * 100.0))?;
    }
    if goal.get(Dim::Noise) - cur.get(Dim::Noise) > 0.06 {
        let x = solve(0.0, 1.0, goal.get(Dim::Noise), |x| {
            Ok(f.full(&f.chain(&tone, &texture, Some(&Step::genesis("grain", &[("amount", x)]))))?.get(Dim::Noise))
        })?;
        add(&mut f, &mut texture, &mut cur, Step::genesis("grain", &[("amount", x)]), format!("grain at {:.0}%", x * 100.0))?;
    }
    let _ = cur;

    // Texture steps (a vignette, grain) move the tonal statistics too: settle the main tone and
    // colour settings once more with the whole chain in place.
    let polish: [(&str, &str, Dim, f64, f64); 7] = [
        ("g.levels", "out_black", Dim::Black, 0.0, 0.45),
        ("g.levels", "out_white", Dim::White, 0.55, 1.0),
        ("g.levels", "gamma", Dim::Midtone, 0.25, 4.0),
        ("g.saturation", "amount", Dim::Saturation, -1.0, 1.0),
        ("g.colorize", "saturation", Dim::Saturation, 0.0, 1.0),
        ("g.white_balance", "temperature", Dim::Warmth, -1.0, 1.0),
        ("g.white_balance", "tint", Dim::Tint, -1.0, 1.0),
    ];
    for (node, key, dim, lo, hi) in polish {
        let Some(i) = tone.iter().position(|s| s.node == node) else { continue };
        let x = solve(lo, hi, goal.get(dim), |x| {
            let mut t = tone.clone();
            t[i] = t[i].clone().with(key, x);
            Ok(f.tone(&f.chain(&t, &texture, None))?.get(dim))
        })?;
        tone[i] = tone[i].clone().with(key, x);
    }
    let mut said: Vec<String> = tone.iter().map(describe_step).collect();
    said.extend(notes);
    Ok(Fit { tone, texture, notes: said })
}

/// A fitted tone step in words.
fn describe_step(s: &Step) -> String {
    let v = |k: &str| s.values.num(k);
    match s.node.trim_start_matches("g.") {
        "monochrome" => "black and white".to_owned(),
        "colorize" => format!("toned at hue {:.0}°", v("hue")),
        "levels" => format!("levels: blacks to {:.2}, whites to {:.2}, midtone gamma {:.2}", v("out_black"), v("out_white"), v("gamma")),
        "saturation" => format!("saturation {:+.0}%", v("amount") * 100.0),
        "white_balance" => format!("white balance: temperature {:+.2}, tint {:+.2}", v("temperature"), v("tint")),
        "split_tone" => format!(
            "split tone: shadows {:.0}° at {:.0}%, highlights {:.0}° at {:.0}%",
            v("shadow_hue"),
            v("shadow_amount") * 100.0,
            v("highlight_hue"),
            v("highlight_amount") * 100.0
        ),
        other => other.replace('_', " "),
    }
}

/// Weighted distance over the match dimensions, in typical units.
pub fn distance(lib: &Library, a: &Descriptor, b: &Descriptor) -> f32 {
    let n = lib.normalized(&a.minus(b));
    MATCH_DIMS.iter().map(|d| d.weight() * n[d.index()].powi(2)).sum::<f32>().sqrt()
}

/// Which concepts explain the change from `from` to `goal` (matching pursuit), with the share of
/// the change each explains.
pub fn concepts(lib: &Library, from: &Descriptor, goal: &Descriptor) -> Vec<(&'static Concept, f32)> {
    let n = lib.normalized(&goal.minus(from));
    // Sharpness rises with grain and falls with blur in ways concepts do not separate; leave it out.
    let dims: Vec<Dim> = MATCH_DIMS.iter().copied().filter(|d| *d != Dim::Sharpness).collect();
    let mut r: Vec<f32> = dims.iter().map(|d| n[d.index()]).collect();
    let w: Vec<f32> = dims.iter().map(|d| d.weight()).collect();
    let total: f32 = r.iter().zip(&w).map(|(x, w)| w * x * x).sum::<f32>().max(1e-6);
    let vectors: Vec<(&'static Concept, Vec<f32>)> = LEXICON
        .iter()
        .map(|c| (c, dims.iter().map(|d| c.look.iter().find(|(x, _)| x == d).map_or(0.0, |(_, v)| *v)).collect::<Vec<f32>>()))
        .filter(|(_, v)| v.iter().filter(|x| x.abs() > 0.0).count() >= 1)
        .collect();
    let mut out: Vec<(&'static Concept, f32)> = Vec::new();
    for _ in 0..4 {
        let mut best: Option<(f32, f32, usize)> = None;
        for (i, (c, v)) in vectors.iter().enumerate() {
            if out.iter().any(|(o, _)| o.key == c.key) {
                continue;
            }
            let num: f32 = v.iter().zip(&r).zip(&w).map(|((a, b), w)| w * a * b).sum();
            let den: f32 = v.iter().zip(&w).map(|(a, w)| w * a * a).sum::<f32>().max(1e-6);
            let k = (num / den).clamp(0.0, 2.0);
            let gain: f32 = v.iter().zip(&r).zip(&w).map(|((a, b), w)| w * (b * b - (b - k * a).powi(2))).sum();
            if best.is_none_or(|(g, ..)| gain > g) {
                best = Some((gain, k, i));
            }
        }
        let Some((gain, k, i)) = best else { break };
        if gain / total < 0.08 || k < 0.3 {
            break;
        }
        for (x, a) in r.iter_mut().zip(&vectors[i].1) {
            *x -= k * a;
        }
        out.push((vectors[i].0, gain / total));
    }
    out
}

/// The library looks (level 2 and up) that come closest to `goal` from `from`, with the share of
/// the distance each closes.
pub fn similar(lib: &Library, from: &Descriptor, goal: &Descriptor, n: usize) -> Vec<(NodeId, f32)> {
    let d0 = distance(lib, from, goal).max(1e-6);
    let mut v: Vec<(NodeId, f32)> = lib
        .profiles
        .values()
        .filter(|p| p.level >= 2)
        .map(|p| {
            let mut pred = from.clone();
            for d in Dim::ALL {
                pred.set(d, from.get(d) + p.delta.get(d));
            }
            (p.node.clone(), 1.0 - distance(lib, &pred, goal) / d0)
        })
        .filter(|(_, c)| *c > 0.0)
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(n);
    v
}
