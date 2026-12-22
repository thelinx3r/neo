//! The signs themselves, all of them our own drawings. Basic tools go by the name of their
//! operation (`exposure`), effects that look different from their tool by their id
//! (`m.darken`), kinds and genres by a word of their own (`kind.light`, `genre.film`).

use super::pen::Tone::{Back, Faint, Ink, Rgb, Soft, Tint};
use super::pen::{B, N, P, Pen, Tone, W};

const RED: Tone = Rgb(255, 96, 96);
const GREEN: Tone = Rgb(96, 226, 130);
const BLUE: Tone = Rgb(92, 160, 255);
const CYAN: Tone = Rgb(84, 226, 255);
const YELLOW: Tone = Rgb(255, 222, 92);
const PINK: Tone = Rgb(255, 120, 200);
const VIOLET: Tone = Rgb(172, 128, 255);

/// Small squares or dots at places that look thrown but never move.
fn specks(n: usize, seed: u32) -> impl Iterator<Item = (P, f32)> {
    let mut s = seed.wrapping_mul(2_654_435_761) | 1;
    let mut next = move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s >> 8) as f32 / 16_777_216.0
    };
    (0..n).map(move |_| ((next(), next()), next()))
}

/// A box drawn as if seen through waves.
fn wobbly([x0, y0, x1, y1]: [f32; 4], k: f32, turns: f32) -> Vec<P> {
    let side = |a: P, b: P, i: usize| {
        let t = i as f32 / 12.0;
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy);
        // The corners stay where they are.
        let o = 1.5 * k * (t * turns * std::f32::consts::TAU).sin() * (t * std::f32::consts::PI).sin();
        (a.0 + dx * t - dy / l * o, a.1 + dy * t + dx / l * o)
    };
    let c = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    (0..4).flat_map(|s| (0..12).map(move |i| side(c[s], c[(s + 1) % 4], i))).collect()
}

/// A line of teeth from `a` to `b` along `y`.
fn teeth((a, b): P, y: f32, high: f32, n: usize) -> Vec<P> {
    (0..=2 * n).map(|i| (a + (b - a) * i as f32 / (2 * n) as f32, if i % 2 == 0 { y } else { y + high })).collect()
}

fn hexagon((x, y): P, r: f32, turn: f32) -> Vec<P> {
    (0..6).map(|i| (turn + i as f32 * 60.0f32).to_radians()).map(|a| (x + r * a.cos(), y + r * a.sin())).collect()
}

fn snow(p: &mut Pen<'_>, c: P, r: f32) {
    p.rays(Ink, W, c, 0.0, r, 6, 30.0);
    for i in 0..6 {
        let a = (30.0 + 60.0 * i as f32).to_radians();
        let at = |k: f32, turn: f32| (c.0 + k * (a + turn).cos(), c.1 + k * (a + turn).sin());
        p.line(Ink, N, &[at(r * 0.9, 0.34), at(r * 0.56, 0.0), at(r * 0.9, -0.34)]);
    }
}

fn flame(p: &mut Pen<'_>, t: Tone, (x, y): P, s: f32) {
    let pts = [
        (0.3, -9.0),
        (2.6, -6.0),
        (5.4, -2.4),
        (6.2, 1.6),
        (4.8, 5.6),
        (0.0, 7.6),
        (-4.8, 5.6),
        (-6.2, 1.8),
        (-5.0, -1.8),
        (-3.2, -3.8),
        (-2.2, -1.6),
        (-1.0, -3.6),
        (-0.2, -6.0),
    ];
    let pts: Vec<P> = pts.iter().map(|q| (x + q.0 * s, y + q.1 * s)).collect();
    p.fan(t, (x, y + 1.6 * s), &pts);
}

fn film(p: &mut Pen<'_>, [x0, y0, x1, y1]: [f32; 4]) {
    p.frame(Ink, W, [x0, y0, x1, y1], 1.6);
    let n = 5;
    for i in 0..n {
        let x = x0 + (x1 - x0) * (i as f32 + 0.5) / n as f32;
        for y in [y0 + 1.9, y1 - 1.9] {
            p.slab(Ink, [x - 0.8, y - 0.65, x + 0.8, y + 0.65], 0.3);
        }
    }
}

fn picture(p: &mut Pen<'_>, r: [f32; 4]) {
    p.frame(Ink, W, r, 1.6);
}

/// A landscape in a frame.
fn hills(p: &mut Pen<'_>, [x0, y0, x1, y1]: [f32; 4]) {
    let (w, h) = (x1 - x0, y1 - y0);
    let at = |x: f32, y: f32| (x0 + w * x, y0 + h * y);
    p.fill(Soft, &[at(0.0, 1.0), at(0.34, 0.38), at(0.68, 1.0)]);
    p.fill(Ink, &[at(0.4, 1.0), at(0.7, 0.56), at(1.0, 1.0)]);
}

fn sheet(p: &mut Pen<'_>) {
    p.fill(Ink, &[(5.5, 3.0), (14.5, 3.0), (18.5, 7.0), (18.5, 21.0), (5.5, 21.0)]);
    p.fill(Soft, &[(14.5, 3.0), (18.5, 7.0), (14.5, 7.0)]);
}

fn screen(p: &mut Pen<'_>) {
    p.frame(Ink, W, [3.0, 4.6, 21.0, 18.0], 2.4);
    p.line(Ink, W, &[(8.5, 20.6), (15.5, 20.6)]);
}

fn brush(p: &mut Pen<'_>) {
    p.fill(Ink, &[(19.4, 2.8), (21.2, 4.6), (13.4, 13.6), (10.4, 10.6)]);
    p.fill(Soft, &[(10.0, 11.0), (13.0, 14.0), (11.6, 15.8), (8.2, 12.4)]);
    p.fan(Ink, (7.6, 16.2), &[(7.8, 12.9), (11.1, 16.2), (10.2, 19.0), (7.0, 20.6), (2.8, 20.8), (4.6, 18.8), (4.8, 15.4)]);
}

/// Scissors, open upwards.
fn scissors(p: &mut Pen<'_>) {
    p.line(Ink, B, &[(6.2, 3.2), (14.6, 15.4)]);
    p.line(Ink, B, &[(17.8, 3.2), (9.4, 15.4)]);
    p.ring(Ink, W, (7.4, 18.0), 2.9);
    p.ring(Ink, W, (16.6, 18.0), 2.9);
    p.disc(Back, (12.0, 11.6), 0.9);
}

fn camera(p: &mut Pen<'_>) {
    p.slab(Ink, [8.0, 4.4, 16.0, 8.0], 1.4);
    p.slab(Ink, [2.6, 6.8, 21.4, 19.6], 2.4);
    p.disc(Back, (12.0, 13.2), 4.6);
    p.disc(Ink, (12.0, 13.2), 3.0);
    p.disc(Back, (13.0, 12.2), 1.0);
    p.disc(Back, (18.4, 9.6), 0.9);
}

/// Draws the sign called `name`; says whether there is one.
#[allow(clippy::too_many_lines, reason = "one drawing after another, by name")]
pub fn draw(p: &mut Pen<'_>, name: &str) -> bool {
    match name {
        // ---------------------------------------------------------------------------- Light
        "exposure" => {
            p.fill(Ink, &[(3.4, 20.6), (20.6, 3.4), (20.6, 20.6)]);
            p.frame(Ink, W, [3.4, 3.4, 20.6, 20.6], 0.6);
            p.line(Ink, W, &[(5.8, 8.4), (11.0, 8.4)]);
            p.line(Ink, W, &[(8.4, 5.8), (8.4, 11.0)]);
            p.line(Back, W, &[(13.2, 16.2), (18.2, 16.2)]);
        }
        "m.brighten" | "kind.light" => {
            p.disc(Ink, (12.0, 12.0), 4.4);
            p.rays(Ink, B, (12.0, 12.0), 7.2, 9.6, 8, 0.0);
        }
        "m.darken" => {
            p.ring(Ink, W, (12.0, 12.0), 4.2);
            p.slice(Ink, (12.0, 12.0), 4.4, 20.0, 200.0);
            p.rays(Soft, W, (12.0, 12.0), 7.0, 8.4, 8, 0.0);
        }
        "contrast" => {
            p.ring(Ink, W, (12.0, 12.0), 8.4);
            p.slice(Ink, (12.0, 12.0), 8.4, -90.0, 90.0);
        }
        "m.punch" => {
            p.star(Ink, (12.0, 12.0), 5.6, 9.8, 9);
            p.slice(Back, (12.0, 12.0), 3.9, 90.0, 270.0);
            p.ring(Back, N, (12.0, 12.0), 3.6);
        }
        "m.flatten" => {
            p.arc(Soft, W, (12.0, 19.0), (8.0, 14.0), 180.0, 360.0);
            p.arc(Ink, B, (12.0, 19.0), (8.0, 5.0), 180.0, 360.0);
            p.arrow(Ink, W, (12.0, 3.0), (12.0, 10.6));
        }
        "levels" => {
            for (i, h) in [3.0, 6.0, 9.5, 12.0, 8.5, 10.5, 6.5, 3.5].into_iter().enumerate() {
                let x = 3.6 + 2.15 * i as f32;
                p.slab(if i % 2 == 0 { Ink } else { Soft }, [x, 16.0 - h, x + 1.8, 16.0], 0.3);
            }
            for x in [4.6, 12.0, 19.4] {
                p.fill(Ink, &[(x, 17.4), (x + 2.0, 21.0), (x - 2.0, 21.0)]);
            }
        }
        "m.crush" => {
            p.fill(Ink, &[(3.4, 11.0), (20.6, 17.0), (20.6, 20.6), (3.4, 20.6)]);
            p.arrow(Ink, W, (8.0, 3.2), (8.0, 9.4));
            p.arrow(Ink, W, (15.4, 3.2), (15.4, 11.8));
        }
        "m.stretch" => {
            p.slab(Soft, [8.6, 8.0, 15.4, 16.0], 0.6);
            p.arrow(Ink, W, (9.4, 12.0), (2.9, 12.0));
            p.arrow(Ink, W, (14.6, 12.0), (21.1, 12.0));
            p.line(Ink, W, &[(12.0, 5.0), (12.0, 19.0)]);
        }
        "m.lift_lights" => {
            p.fill(Soft, &[(3.4, 15.0), (20.6, 10.0), (20.6, 20.6), (3.4, 20.6)]);
            p.line(Ink, B, &[(3.8, 15.0), (20.2, 10.0)]);
            p.arrow(Ink, W, (16.6, 8.4), (16.6, 2.8));
            p.arrow(Ink, W, (9.0, 10.8), (9.0, 6.2));
        }
        "tone_curve" => {
            p.frame(Soft, N, [3.4, 3.4, 20.6, 20.6], 0.8);
            p.line(Faint, N, &[(12.0, 3.4), (12.0, 20.6)]);
            p.line(Faint, N, &[(3.4, 12.0), (20.6, 12.0)]);
            p.curve(Ink, B, [(4.0, 20.0), (13.0, 19.0), (11.0, 5.0), (20.0, 4.0)]);
            p.disc(Ink, (8.4, 17.6), 1.8);
            p.disc(Ink, (15.6, 6.4), 1.8);
        }
        "m.airy" => {
            p.wave(Ink, W, (3.0, 17.0), 8.0, 1.8, 1.0);
            p.wave(Ink, W, (6.0, 21.0), 12.6, 1.8, 1.0);
            p.wave(Soft, W, (3.0, 15.0), 17.2, 1.8, 1.0);
            p.disc(Ink, (19.6, 6.6), 1.5);
        }
        "m.s_curve" => {
            p.frame(Soft, N, [3.4, 3.4, 20.6, 20.6], 0.8);
            p.curve(Ink, B, [(4.0, 20.0), (17.0, 20.0), (7.0, 4.0), (20.0, 4.0)]);
        }
        "shadows_highlights" => {
            p.arc(Ink, W, (12.0, 10.6), (5.2, 5.2), 180.0, 360.0);
            p.rays(Ink, W, (12.0, 10.6), 7.4, 8.8, 5, 180.0);
            p.rays(Ink, W, (12.0, 10.6), 7.4, 8.8, 1, -45.0);
            p.line(Ink, W, &[(3.0, 12.2), (21.0, 12.2)]);
            p.slice(Soft, (12.0, 14.4), 6.0, 0.0, 180.0);
        }
        "m.recover" => {
            p.arc(Ink, W, (12.0, 9.8), (7.0, 6.0), 180.0, 360.0);
            p.slice(Soft, (12.0, 14.2), 6.6, 0.0, 180.0);
            p.arrow(Ink, W, (12.0, 20.0), (12.0, 13.6));
            p.arrow(Ink, W, (12.0, 4.6), (12.0, 10.4));
        }
        "fade" => {
            p.line(Ink, W, &[(3.4, 3.8), (20.6, 3.8)]);
            p.line(Ink, W, &[(3.4, 20.2), (20.6, 20.2)]);
            p.slab(Soft, [5.4, 9.6, 18.6, 14.4], 0.8);
            for x in [8.4, 15.6] {
                p.arrow(Ink, N, (x, 4.6), (x, 8.4));
                p.arrow(Ink, N, (x, 19.4), (x, 15.6));
            }
        }
        "clarity" => {
            p.ring(Ink, W, (12.0, 12.0), 8.6);
            for i in 0..4 {
                let x = 13.4 + 1.9 * i as f32;
                let h = (8.0f32 * 8.0 - (x - 12.0) * (x - 12.0)).max(0.0).sqrt();
                p.line(Ink, N, &[(x, 12.0 - h), (x, 12.0 + h)]);
            }
            p.slice(Faint, (12.0, 12.0), 7.6, 90.0, 270.0);
        }
        "m.texture" => {
            for (i, h) in [3.6, 6.4, 2.6, 5.4, 8.0, 3.4, 6.0].into_iter().enumerate() {
                let x = 3.8 + 2.7 * i as f32;
                p.line(Ink, W, &[(x, 12.0 - h), (x, 12.0 + h)]);
            }
        }
        "m.smooth" => {
            p.wave(Soft, W, (3.0, 21.0), 6.4, 1.5, 4.0);
            p.wave(Ink, W, (3.0, 21.0), 12.2, 1.4, 2.0);
            p.line(Ink, B, &[(3.4, 18.0), (20.6, 18.0)]);
        }
        "middle_tone" => {
            for (i, t) in [Back, Faint, Soft, Soft, Ink].into_iter().enumerate() {
                let x = 3.0 + 3.6 * i as f32;
                p.slab(t, [x, 5.0, x + 3.6, 12.0], 0.0);
            }
            p.frame(Ink, W, [3.0, 5.0, 21.0, 12.0], 0.8);
            p.fill(Ink, &[(12.0, 13.8), (15.4, 19.6), (8.6, 19.6)]);
        }
        "auto_tone" => {
            p.line(Ink, W, &[(12.0, 3.4), (12.0, 20.0)]);
            p.line(Ink, W, &[(8.0, 20.4), (16.0, 20.4)]);
            p.line(Ink, W, &[(4.6, 6.4), (19.4, 6.4)]);
            for (x, t) in [(5.4, Soft), (18.6, Ink)] {
                p.line(Ink, N, &[(x - 2.9, 13.0), (x, 6.6), (x + 2.9, 13.0)]);
                p.slice(t, (x, 13.0), 3.3, 0.0, 180.0);
            }
        }
        "m.even_light" => {
            p.disc(Ink, (12.0, 8.0), 3.0);
            p.rays(Ink, W, (12.0, 8.0), 4.8, 6.4, 8, 0.0);
            p.slab(Soft, [3.0, 16.2, 21.0, 18.0], 0.8);
            p.slab(Ink, [3.0, 19.2, 21.0, 21.0], 0.8);
        }

        // ---------------------------------------------------------------------------- Color
        "white_balance" => {
            p.frame(Ink, W, [9.4, 2.8, 14.6, 16.0], 2.6);
            p.disc(Ink, (12.0, 17.4), 4.0);
            p.slab(Ink, [11.0, 7.6, 13.0, 16.0], 0.8);
            for y in [5.4, 8.6, 11.8] {
                p.line(Ink, N, &[(17.0, y), (19.4, y)]);
            }
            p.line(Soft, N, &[(4.6, 5.4), (7.0, 5.4)]);
            p.line(Soft, N, &[(4.6, 11.8), (7.0, 11.8)]);
        }
        "m.warm" => {
            flame(p, Ink, (12.0, 12.8), 1.12);
            flame(p, Rgb(255, 170, 60), (12.0, 16.0), 0.56);
        }
        "m.cool" => snow(p, (12.0, 12.0), 9.2),
        "m.magenta_tint" => {
            let d = p.drop((12.0, 14.0), 6.0);
            p.fan(Ink, (12.0, 13.0), &d);
            let d = p.drop((12.0, 14.6), 4.0);
            p.fan(Rgb(232, 40, 190), (12.0, 14.0), &d);
        }
        "m.green_tint" => {
            let d = p.drop((12.0, 14.0), 6.0);
            p.fan(Ink, (12.0, 13.0), &d);
            let d = p.drop((12.0, 14.6), 4.0);
            p.fan(Rgb(52, 178, 88), (12.0, 14.0), &d);
        }
        "saturation" => {
            let d = p.drop((12.0, 13.8), 6.8);
            p.shut(Ink, W, &d);
            p.slice(Ink, (12.0, 13.8), 5.6, 0.0, 180.0);
        }
        "m.muted" => {
            let d = p.drop((12.0, 13.8), 6.8);
            p.fan(Soft, (12.0, 13.0), &d);
            p.line(Ink, B, &[(4.0, 20.0), (20.0, 4.0)]);
        }
        "vibrance" => {
            let d = p.drop((10.4, 15.0), 5.6);
            p.fan(Ink, (10.4, 14.0), &d);
            p.star(Ink, (18.4, 6.6), 1.0, 3.8, 4);
            p.star(Soft, (19.0, 15.6), 0.7, 2.4, 4);
        }
        "hue_shift" => {
            let hues = [RED, YELLOW, GREEN, CYAN, BLUE, PINK];
            for (i, t) in hues.into_iter().enumerate() {
                let a = -90.0 + 60.0 * i as f32;
                p.arc(t, 3.6, (12.0, 12.0), (7.0, 7.0), a + 3.0, a + 57.0);
            }
            p.ring(Ink, N, (12.0, 12.0), 9.6);
            p.arrow(Ink, W, (9.6, 13.0), (14.6, 11.0));
        }
        "hue_band" => {
            p.ring(Soft, B, (12.0, 12.0), 7.4);
            p.arc(Ink, 4.8, (12.0, 12.0), (7.4, 7.4), -120.0, -60.0);
            p.disc(Ink, (12.0, 12.0), 1.6);
            p.line(Ink, N, &[(12.0, 12.0), (12.0, 7.4)]);
        }
        "m.deep_sky" => {
            cloud(p, Ink, (13.0, 15.4), 0.78);
            p.arc(Soft, W, (12.0, 13.0), (9.0, 9.0), 190.0, 350.0);
            p.arc(Soft, N, (12.0, 13.0), (6.4, 6.4), 200.0, 340.0);
        }
        "m.autumn_foliage" | "m.lush_foliage" => {
            let tone = if name == "m.autumn_foliage" { Rgb(255, 168, 62) } else { Rgb(120, 214, 96) };
            let leaf: Vec<P> =
                [(19.6, 3.6), (20.4, 9.0), (18.6, 14.4), (14.0, 17.8), (8.6, 17.6), (6.4, 15.4), (6.2, 10.6), (9.4, 6.4), (14.2, 4.2)]
                    .to_vec();
            p.fan(tone, (13.0, 11.0), &leaf);
            p.shut(Ink, W, &leaf);
            p.line(Ink, W, &[(3.8, 20.4), (16.0, 7.6)]);
            p.line(Ink, N, &[(10.6, 13.4), (10.8, 9.4)]);
            p.line(Ink, N, &[(12.8, 11.0), (16.6, 11.6)]);
        }
        "m.skin_glow" => {
            p.disc(Ink, (12.0, 12.0), 6.4);
            p.disc(Back, (9.7, 11.2), 0.95);
            p.disc(Back, (14.3, 11.2), 0.95);
            p.arc(Back, N, (12.0, 13.0), (2.6, 2.2), 25.0, 155.0);
            p.rays(Soft, W, (12.0, 12.0), 8.4, 10.0, 12, 0.0);
        }
        "split_tone" => {
            p.slice(Tint(0), (12.0, 12.0), 8.6, 45.0, 225.0);
            p.slice(Tint(1), (12.0, 12.0), 8.6, 225.0, 405.0);
            p.ring(Ink, W, (12.0, 12.0), 8.6);
            p.line(Ink, W, &[(5.9, 5.9), (18.1, 18.1)]);
        }
        "lift_gamma_gain" => {
            for (c, d) in [((7.2, 8.0), (-1.4, 0.8)), ((16.8, 8.0), (1.0, 1.4)), ((12.0, 16.6), (0.4, -1.6))] {
                p.ring(Ink, W, c, 4.1);
                p.disc(Ink, (c.0 + d.0, c.1 + d.1), 1.4);
            }
        }
        "channel_mixer" => {
            for (x, y, t) in [(6.0, 14.6, RED), (12.0, 8.0, GREEN), (18.0, 12.0, BLUE)] {
                p.line(Soft, W, &[(x, 3.8), (x, 20.2)]);
                p.disc(Ink, (x, y), 3.1);
                p.disc(t, (x, y), 1.9);
            }
        }
        "m.infrared_mix" => {
            p.slab(Ink, [11.1, 12.0, 12.9, 21.0], 0.4);
            p.disc(Ink, (12.0, 8.6), 5.4);
            p.disc(Ink, (7.4, 11.4), 3.6);
            p.disc(Ink, (16.6, 11.4), 3.6);
            p.disc(RED, (10.4, 8.4), 1.5);
            p.disc(RED, (14.6, 10.6), 1.2);
            p.disc(RED, (8.0, 12.0), 1.0);
        }
        "channel_curves" => {
            p.frame(Ink, W, [3.4, 3.4, 20.6, 20.6], 1.0);
            p.curve(RED, W, [(4.6, 19.4), (6.0, 8.0), (13.0, 6.0), (19.4, 4.8)]);
            p.curve(Ink, W, [(4.6, 19.4), (9.0, 14.0), (15.0, 10.0), (19.4, 4.8)]);
            p.curve(CYAN, W, [(4.6, 19.4), (12.0, 19.0), (17.6, 15.0), (19.4, 4.8)]);
        }
        "gradient_map" => {
            let n = p.tints.len().max(3);
            let w = 18.0 / n as f32;
            for i in 0..n {
                p.slab(Tint(i), [3.0 + w * i as f32, 5.4, 3.0 + w * (i + 1) as f32 + 0.1, 13.4], 0.0);
            }
            p.frame(Ink, W, [3.0, 5.4, 21.0, 13.4], 1.2);
            for x in [4.6, 12.0, 19.4] {
                p.fill(Ink, &[(x, 14.8), (x + 2.0, 18.6), (x - 2.0, 18.6)]);
            }
        }
        "duotone" => {
            p.disc(Tint(1), (15.0, 12.0), 6.4);
            p.ring(Ink, W, (15.0, 12.0), 6.4);
            p.disc(Tint(0), (9.0, 12.0), 6.4);
            p.ring(Ink, W, (9.0, 12.0), 6.4);
        }
        "monochrome" => {
            picture(p, [3.0, 4.4, 21.0, 19.6]);
            p.slab(Ink, [3.0, 4.4, 9.0, 19.6], 1.0);
            p.slab(Soft, [9.0, 4.4, 15.0, 19.6], 0.0);
        }
        "m.bw_red" => {
            p.ring(Ink, W, (12.0, 12.0), 8.6);
            p.slice(Ink, (12.0, 12.0), 8.6, 90.0, 270.0);
            p.disc(RED, (15.8, 15.4), 4.0);
            p.ring(Ink, W, (15.8, 15.4), 4.0);
        }
        "colorize" => {
            p.slab(Ink, [4.0, 3.6, 18.0, 9.2], 1.2);
            p.line(Ink, W, &[(18.0, 6.4), (20.6, 6.4), (20.6, 12.0), (12.0, 12.0), (12.0, 14.6)]);
            p.slab(Ink, [10.4, 14.4, 13.6, 21.2], 1.0);
            p.slab(Tint(0), [5.6, 5.0, 16.4, 7.8], 0.6);
        }
        "m.sepia" => {
            p.slab(Ink, [5.0, 3.0, 19.0, 21.0], 0.8);
            p.slab(Rgb(168, 116, 66), [6.8, 4.8, 17.2, 19.2], 0.4);
            p.person(Rgb(250, 228, 190), (12.0, 7.4), 1.0);
            p.slab(Ink, [5.0, 17.9, 19.0, 21.0], 0.8);
        }
        "m.cyanotype" => {
            p.slab(Ink, [4.0, 3.0, 20.0, 21.0], 0.8);
            p.slab(Rgb(24, 82, 150), [5.6, 4.6, 18.4, 19.4], 0.4);
            p.line(Rgb(226, 240, 255), W, &[(12.0, 18.0), (12.0, 6.6)]);
            for y in [8.6, 11.6, 14.6] {
                p.line(Rgb(226, 240, 255), N, &[(8.2, y - 1.8), (12.0, y + 1.0), (15.8, y - 1.8)]);
            }
        }
        "channel_swap" => {
            p.disc(Ink, (6.6, 12.0), 3.8);
            p.ring(Ink, W, (17.4, 12.0), 3.5);
            p.arc(Ink, W, (12.0, 9.6), (5.6, 5.6), 200.0, 325.0);
            p.arrow(Ink, W, (16.0, 5.6), (17.2, 7.4));
            p.arc(Soft, W, (12.0, 14.4), (5.6, 5.6), 20.0, 145.0);
            p.arrow(Soft, W, (8.0, 18.4), (6.8, 16.6));
        }
        "color_splash" => {
            p.star(Ink, (12.0, 12.4), 5.4, 8.8, 7);
            p.disc(Ink, (12.0, 12.4), 6.2);
            p.disc(if p.tints.is_empty() { RED } else { Tint(0) }, (12.0, 12.4), 4.4);
            p.disc(Ink, (20.0, 5.2), 1.5);
            p.disc(Ink, (4.0, 5.4), 1.1);
            p.disc(Ink, (4.6, 20.0), 1.3);
        }
        "ramp" => {
            for (i, h) in [4.4, 7.6, 10.8, 14.0, 17.2].into_iter().enumerate() {
                let x = 2.9 + 3.7 * i as f32;
                p.slab(Tint(i), [x, 20.8 - h, x + 3.4, 20.8], 0.6);
                p.frame(Ink, 0.8, [x, 20.8 - h, x + 3.4, 20.8], 0.6);
            }
        }
        "palette_map" => {
            let n = p.tints.len();
            let (cols, rows) = match n {
                0..=4 => (2, 2),
                5..=6 => (3, 2),
                7..=9 => (4, 2),
                _ => (4, 4),
            };
            let (w, h) = (18.0 / cols as f32, 18.0 / rows as f32);
            for i in 0..cols * rows {
                let (x, y) = (3.0 + w * (i % cols) as f32, 3.0 + h * (i / cols) as f32);
                p.slab(if n == 0 { Tint(i) } else { Tint(i % n) }, [x, y, x + w, y + h], 0.0);
            }
            p.frame(Ink, W, [3.0, 3.0, 21.0, 21.0], 1.0);
        }
        "film_response" => {
            film(p, [2.8, 4.0, 21.2, 20.0]);
            p.curve(Ink, W, [(5.0, 16.0), (12.0, 16.0), (10.0, 8.4), (19.0, 8.0)]);
        }
        "kind.color" => {
            p.disc(RED, (12.0, 8.6), 5.2);
            p.disc(GREEN, (8.2, 15.0), 5.2);
            p.disc(BLUE, (15.8, 15.0), 5.2);
            for c in [(12.0, 8.6), (8.2, 15.0), (15.8, 15.0)] {
                p.ring(Ink, W, c, 5.2);
            }
        }

        // -------------------------------------------------------------------------- Stylize
        "invert" => {
            p.slab(Ink, [3.2, 3.2, 12.0, 20.8], 0.8);
            p.frame(Ink, W, [3.2, 3.2, 20.8, 20.8], 0.8);
            p.slice(Back, (12.0, 12.0), 4.8, 90.0, 270.0);
            p.slice(Ink, (12.0, 12.0), 4.8, -90.0, 90.0);
        }
        "solarize" => {
            p.disc(Ink, (12.0, 12.0), 6.2);
            p.disc(Back, (12.0, 12.0), 4.0);
            p.disc(Soft, (12.0, 12.0), 2.2);
            p.rays(Ink, W, (12.0, 12.0), 8.0, 10.0, 12, 0.0);
        }
        "threshold" => {
            p.slab(Soft, [12.0, 5.0, 21.0, 19.4], 0.4);
            p.line(Ink, B, &[(3.4, 19.0), (12.0, 19.0), (12.0, 5.2), (20.6, 5.2)]);
        }
        "m.stencil" => {
            p.slab(Ink, [3.4, 3.4, 20.6, 20.6], 1.0);
            p.disc(Back, (12.0, 9.0), 3.0);
            p.slice(Back, (12.0, 18.6), 5.2, 180.0, 360.0);
            p.line(Ink, N, &[(12.0, 5.0), (12.0, 19.0)]);
        }
        "posterize" => {
            for (i, t) in [Ink, Soft, Faint].into_iter().enumerate() {
                let y = 3.6 + 5.7 * i as f32;
                p.slab(t, [3.0 + 3.0 * (2 - i) as f32, y, 21.0, y + 5.4], 0.5);
            }
        }
        "m.poster_luma" => {
            p.disc(Faint, (12.0, 12.0), 9.4);
            p.disc(Soft, (12.0, 12.0), 6.6);
            p.disc(Ink, (12.0, 12.0), 3.6);
        }
        "dither" => {
            for r in 0..7usize {
                for c in 0..7usize {
                    let on = match c {
                        0 | 1 => true,
                        2 | 3 => (r + c) % 2 == 0,
                        4 | 5 => r % 2 == 0 && c % 2 == (r / 2) % 2,
                        _ => r % 4 == 1,
                    };
                    if on {
                        let (x, y) = (3.0 + 2.6 * c as f32, 3.0 + 2.6 * r as f32);
                        p.slab(Ink, [x, y, x + 2.5, y + 2.5], 0.0);
                    }
                }
            }
        }
        "halftone" => {
            for r in 0..5usize {
                for c in 0..5usize {
                    let k = (r + c) as f32 / 8.0;
                    p.disc(Ink, (4.0 + 4.0 * c as f32, 4.0 + 4.0 * r as f32), 0.55 + 1.6 * k);
                }
            }
        }
        "m.process_print" => {
            for (i, (t, o)) in [(CYAN, (0.0, 0.0)), (PINK, (1.4, 1.0)), (YELLOW, (0.2, 1.9))].into_iter().enumerate() {
                for r in 0..3 {
                    for c in 0..3 {
                        p.disc(t, (4.6 + 6.4 * c as f32 + o.0, 4.4 + 6.4 * r as f32 + o.1), 2.0 - 0.2 * i as f32);
                    }
                }
            }
        }
        "m.line_screen" => {
            for i in 0..5 {
                let y = 4.0 + 4.0 * i as f32;
                p.fan(Ink, (12.0, y), &[(3.0, y), (12.0, y - 1.7 + 0.25 * i as f32), (21.0, y), (12.0, y + 1.7 - 0.25 * i as f32)]);
            }
        }
        "m.cross_screen" => {
            for i in 0..4 {
                let k = 5.0 + 4.7 * i as f32;
                p.line(Ink, 1.0 + 0.4 * i as f32, &[(3.2, k), (20.8, k)]);
                p.line(Ink, 1.0 + 0.4 * i as f32, &[(k, 3.2), (k, 20.8)]);
            }
        }
        "pixelate" => {
            let tones = [Ink, Soft, Ink, Faint, Ink, Soft, Soft, Faint, Faint, Soft, Ink, Ink, Soft, Ink, Faint, Soft];
            for (i, t) in tones.into_iter().enumerate() {
                let (x, y) = (3.0 + 4.6 * (i % 4) as f32, 3.0 + 4.6 * (i / 4) as f32);
                p.slab(t, [x, y, x + 4.2, y + 4.2], 0.3);
            }
        }
        "m.led_wall" | "m.led_lamps" => {
            let wall = name == "m.led_wall";
            if wall {
                p.frame(Ink, W, [2.8, 2.8, 21.2, 21.2], 1.4);
            }
            let (n, a, d, r) = if wall { (4, 5.7, 4.2, 1.35) } else { (3, 5.4, 6.6, 2.5) };
            for y in 0..n {
                for x in 0..n {
                    let t = if (x * 2 + y * 3) % 4 == 0 { Soft } else { Ink };
                    p.disc(t, (a + d * x as f32, a + d * y as f32), r);
                }
            }
        }
        "m.lcd_grid" => {
            for r in 0..2 {
                for c in 0..2 {
                    let (x, y) = (3.2 + 9.2 * c as f32, 3.2 + 9.2 * r as f32);
                    for (i, t) in [RED, GREEN, BLUE].into_iter().enumerate() {
                        let a = x + 2.8 * i as f32;
                        p.slab(t, [a, y, a + 2.3, y + 8.4], 0.8);
                    }
                }
            }
        }
        "edge_detect" => {
            p.ring(Ink, W, (9.4, 9.6), 6.0);
            p.shut(Ink, W, &[(14.0, 8.4), (21.0, 20.4), (7.0, 20.4)]);
        }
        "m.neon_edges" => {
            p.ring(Faint, 5.0, (12.0, 12.0), 7.0);
            p.ring(PINK, B, (12.0, 12.0), 7.0);
            p.ring(Ink, N, (12.0, 12.0), 7.0);
            p.rays(CYAN, W, (12.0, 12.0), 9.8, 10.8, 8, 22.5);
        }
        "m.bold_outline" => {
            p.disc(Ink, (12.0, 12.0), 9.4);
            p.disc(Back, (12.0, 12.0), 5.6);
        }
        "emboss" => {
            p.slab(Soft, [5.0, 5.0, 19.0, 19.0], 0.6);
            p.line(Ink, B, &[(4.4, 19.6), (4.4, 4.4), (19.6, 4.4)]);
            p.line(Faint, B, &[(19.6, 6.0), (19.6, 19.6), (6.0, 19.6)]);
            p.line(Ink, W, &[(9.0, 15.0), (9.0, 9.0), (15.0, 9.0)]);
        }
        "surface_blur" => {
            p.fill(Soft, &[(3.0, 20.0), (9.4, 6.4), (15.6, 20.0)]);
            p.fill(Ink, &[(9.6, 20.0), (15.4, 11.0), (21.0, 20.0)]);
            p.disc(Ink, (17.4, 6.4), 2.5);
        }
        "contours" => {
            for (i, s) in [1.0, 0.68, 0.36].into_iter().enumerate() {
                let c = (12.0 + 0.9 * i as f32, 12.0 - 0.6 * i as f32);
                let blob: Vec<P> = (0..40)
                    .map(|k| k as f32 * std::f32::consts::TAU / 40.0)
                    .map(|a| {
                        let r = 9.0 * s * (1.0 + 0.13 * (2.0 * a + 0.6).sin() + 0.08 * (3.0 * a).cos());
                        (c.0 + r * a.cos(), c.1 + r * 0.92 * a.sin())
                    })
                    .collect();
                p.shut(if i == 1 { Soft } else { Ink }, W, &blob);
            }
        }
        "cells" => {
            p.frame(Ink, W, [3.2, 3.2, 20.8, 20.8], 1.0);
            p.fill(Soft, &[(9.6, 9.0), (15.4, 8.2), (17.0, 13.8), (12.0, 16.4), (8.0, 13.6)]);
            for l in [
                [(3.4, 10.4), (9.6, 9.0)],
                [(9.6, 9.0), (10.4, 3.4)],
                [(9.6, 9.0), (8.0, 13.6)],
                [(8.0, 13.6), (3.4, 16.0)],
                [(9.6, 9.0), (15.4, 8.2)],
                [(15.4, 8.2), (17.6, 3.4)],
                [(15.4, 8.2), (17.0, 13.8)],
                [(17.0, 13.8), (20.6, 14.6)],
                [(17.0, 13.8), (12.0, 16.4)],
                [(12.0, 16.4), (8.0, 13.6)],
                [(12.0, 16.4), (12.4, 20.6)],
            ] {
                p.line(Ink, W, &l);
            }
        }
        "m.crystal_cells" => {
            for (i, a) in (0..6).map(|i| (i, 60.0 * i as f32)) {
                let q = |a: f32| (12.0 + 9.4 * a.to_radians().cos(), 12.0 + 9.4 * a.to_radians().sin());
                p.fill([Ink, Soft, Faint][i % 3], &[(12.0, 12.0), q(a + 2.0), q(a + 58.0)]);
            }
        }
        "m.glass_cells" => {
            p.fill(YELLOW, &[(4.0, 4.0), (11.6, 4.0), (9.6, 11.0), (4.0, 12.6)]);
            p.fill(CYAN, &[(12.4, 4.0), (20.0, 4.0), (20.0, 10.4), (10.6, 11.0)]);
            p.fill(PINK, &[(4.0, 13.6), (9.6, 12.0), (12.6, 20.0), (4.0, 20.0)]);
            p.fill(GREEN, &[(10.6, 12.0), (20.0, 11.4), (20.0, 20.0), (13.6, 20.0)]);
            p.frame(Ink, B, [3.4, 3.4, 20.6, 20.6], 1.0);
            p.line(Ink, W, &[(12.0, 3.6), (10.0, 11.6), (13.2, 20.4)]);
            p.line(Ink, W, &[(3.6, 13.2), (10.0, 11.6), (20.4, 10.8)]);
        }
        "kuwahara" => {
            p.curve(Ink, 4.6, [(5.0, 8.4), (9.0, 3.4), (15.0, 5.0), (19.0, 7.0)]);
            p.curve(Soft, 4.6, [(5.0, 13.8), (10.0, 10.2), (14.0, 13.6), (19.0, 11.8)]);
            p.curve(Ink, 4.6, [(5.0, 18.8), (9.0, 16.4), (13.0, 20.4), (17.6, 17.4)]);
        }
        "crt_mask" => {
            screen(p);
            for i in 0..5 {
                let x = 5.6 + 2.9 * i as f32;
                p.slab([RED, GREEN, BLUE][i % 3], [x, 7.0, x + 1.7, 15.6], 0.7);
            }
        }
        "m.arcade_mask" => {
            p.slab(Ink, [5.0, 14.6, 19.0, 21.0], 1.6);
            p.line(Ink, B, &[(12.0, 14.0), (12.0, 8.0)]);
            p.disc(Ink, (12.0, 6.2), 3.4);
            p.disc(Back, (16.0, 17.8), 1.2);
        }
        "hatching" => {
            for i in 0..5 {
                let o = -7.6 + 3.8 * i as f32;
                let h = (9.0f32 * 9.0 - o * o).max(0.0).sqrt() * 0.707;
                let m = (12.0 + o * 0.707, 12.0 + o * 0.707);
                p.line(Ink, W, &[(m.0 - h, m.1 + h), (m.0 + h, m.1 - h)]);
                if i >= 2 {
                    let m = (12.0 - (o - 1.0) * 0.707, 12.0 + (o - 1.0) * 0.707);
                    p.line(Ink, N, &[(m.0 - h, m.1 - h), (m.0 + h, m.1 + h)]);
                }
            }
        }
        "m.etched_lines" => {
            for i in 0..6 {
                let y = 4.0 + 3.2 * i as f32;
                p.wave(Ink, 0.8 + 0.28 * i as f32, (3.0, 21.0), y, 1.0, 1.0);
            }
        }
        "stipple" => {
            for r in 0..6 {
                for c in 0..6 {
                    let k = c as f32 / 5.0;
                    let ((dx, dy), z) = specks(36, 7).nth(r * 6 + c).unwrap_or(((0.5, 0.5), 0.5));
                    if z > k * 0.9 - 0.12 {
                        p.disc(Ink, (3.6 + 3.3 * c as f32 + 1.6 * (dx - 0.4), 3.6 + 3.3 * r as f32 + 1.6 * (dy - 0.4)), 1.25 - 0.65 * k);
                    }
                }
            }
        }
        "m.color_dots" => {
            let c = [RED, YELLOW, CYAN, PINK, GREEN, Ink, BLUE, YELLOW, RED, CYAN, Ink, PINK];
            for (i, t) in c.into_iter().enumerate() {
                let (x, y) = ((i % 4) as f32, (i / 4) as f32);
                p.disc(t, (4.6 + 4.9 * x, 6.0 + 6.0 * y + if i % 2 == 0 { -0.9 } else { 0.9 }), 1.9);
            }
        }
        "ascii" => {
            p.line(Ink, W, &[(3.0, 17.6), (7.4, 5.8), (11.8, 17.6)]);
            p.line(Ink, W, &[(4.7, 13.6), (10.1, 13.6)]);
            for d in [0.0, 3.0] {
                p.line(Ink, W, &[(16.0 + d, 6.0), (14.8 + d, 17.4)]);
            }
            p.line(Ink, W, &[(13.6, 9.6), (20.8, 9.6)]);
            p.line(Ink, W, &[(13.0, 13.8), (20.2, 13.8)]);
        }
        "m.green_terminal" => {
            p.frame(Ink, W, [2.8, 4.2, 21.2, 19.8], 1.8);
            p.line(GREEN, B, &[(6.4, 8.8), (10.0, 12.0), (6.4, 15.2)]);
            p.line(GREEN, B, &[(12.4, 15.4), (17.0, 15.4)]);
        }
        "m.shade_blocks" => {
            p.slab(Ink, [3.0, 4.0, 8.6, 20.0], 0.0);
            for r in 0..6 {
                for c in 0..2 {
                    let y = 4.0 + 2.7 * r as f32;
                    let x = 9.4 + 2.8 * c as f32;
                    p.slab(if (r + c) % 2 == 0 { Ink } else { Soft }, [x, y, x + 2.6, y + 2.5], 0.0);
                    if (r + c) % 2 == 0 {
                        p.slab(Ink, [x + 6.4, y + 0.6, x + 7.7, y + 1.9], 0.0);
                    }
                }
            }
        }
        "m.binary_code" => {
            for (i, y) in [7.2, 16.8].into_iter().enumerate() {
                let zero = if i == 0 { 8.0 } else { 16.0 };
                let one = 24.0 - zero;
                p.arc(Ink, W, (zero, y), (2.5, 3.7), 0.0, 360.0);
                p.line(Ink, W, &[(one - 1.8, y - 2.0), (one, y - 3.6), (one, y + 3.7)]);
            }
        }
        "sketch" => {
            p.fill(Ink, &[(17.0, 3.0), (21.0, 7.0), (9.6, 18.4), (5.6, 14.4)]);
            p.fill(Soft, &[(5.0, 15.2), (8.8, 19.0), (3.2, 20.8)]);
            p.line(Back, N, &[(14.4, 5.6), (18.4, 9.6)]);
            p.line(Ink, W, &[(12.0, 21.0), (20.6, 21.0)]);
        }
        "m.charcoal" => {
            p.fill(Ink, &[(15.4, 3.4), (20.6, 8.6), (13.0, 15.0), (9.0, 11.0)]);
            p.curve(Soft, 4.4, [(4.4, 13.6), (12.0, 15.0), (6.0, 19.6), (19.6, 18.8)]);
            p.curve(Ink, N, [(4.0, 16.6), (12.0, 17.0), (7.0, 21.0), (19.0, 20.8)]);
        }
        "m.drafting_lines" => {
            p.shut(Ink, W, &[(4.0, 3.6), (4.0, 20.4), (20.8, 20.4)]);
            p.shut(Ink, N, &[(7.6, 12.6), (7.6, 16.8), (11.8, 16.8)]);
            for i in 0..4 {
                let x = 7.6 + 3.2 * i as f32;
                p.line(Ink, N, &[(x, 20.4), (x, 18.8)]);
            }
            p.line(Soft, W, &[(9.6, 3.6), (20.6, 14.6)]);
        }
        "chrome" => {
            p.disc(Ink, (12.0, 12.0), 9.2);
            p.fan(
                Back,
                (12.0, 13.4),
                &[(3.6, 12.6), (8.0, 11.2), (12.0, 12.8), (16.0, 11.0), (20.4, 12.4), (17.0, 14.4), (12.0, 14.0), (7.0, 15.0)],
            );
            p.arc(Soft, W, (12.0, 12.0), (6.4, 6.2), 30.0, 130.0);
            p.arc(Back, W, (12.0, 12.0), (6.4, 6.4), 205.0, 250.0);
        }
        "m.gold_leaf" => {
            p.fan(
                Rgb(255, 206, 88),
                (12.0, 12.0),
                &[(4.0, 5.2), (11.0, 3.4), (19.6, 4.6), (20.6, 12.0), (18.6, 19.8), (11.6, 20.8), (4.6, 19.0), (3.4, 12.0)],
            );
            p.line(Ink, W, &[(4.0, 9.0), (10.0, 11.6), (14.0, 7.4), (20.0, 9.4)]);
            p.line(Ink, N, &[(10.0, 11.6), (8.6, 20.0)]);
            p.line(Ink, N, &[(10.0, 11.6), (17.4, 14.4)]);
        }
        "holo_foil" => {
            let c = [PINK, YELLOW, GREEN, CYAN, VIOLET];
            for (i, t) in c.into_iter().enumerate() {
                let x = 3.4 + 3.44 * i as f32;
                p.slab(t, [x, 4.0, x + 3.5, 20.0], 0.0);
            }
            p.frame(Ink, W, [3.4, 4.0, 20.6, 20.0], 1.2);
            p.star(Ink, (12.0, 12.0), 1.7, 6.8, 4);
        }
        "m.oil_slick" => {
            for (r, t) in [(9.4, VIOLET), (7.4, CYAN), (5.4, GREEN), (3.4, YELLOW), (1.6, PINK)] {
                p.disc(t, (12.0 + 0.12 * r, 12.0), r);
            }
            p.ring(Ink, W, (13.1, 12.0), 9.4);
        }
        "line_field" => {
            for i in 0..5 {
                let y = 6.4 + 3.4 * i as f32;
                let h = [1.4, 3.0, 4.2, 3.0, 1.4][i];
                p.curve(Ink, W, [(3.0, y), (10.6, y), (10.4, y - h), (12.0, y - h)]);
                p.curve(Ink, W, [(12.0, y - h), (13.6, y - h), (13.4, y), (21.0, y)]);
            }
        }
        "m.relief_lines" => {
            for i in 0..5 {
                let o = 4.4 * (i as f32 - 2.0);
                p.curve(Ink, W, [(4.0 + o * 0.3, 18.6 + o * 0.5), (11.0, 16.0 + o), (12.0, 6.0 + o), (20.0 + o * 0.3, 5.4 + o * 0.5)]);
            }
        }
        "m.wave_lines" => {
            for i in 0..5 {
                p.wave(Ink, W, (3.0, 21.0), 4.8 + 3.6 * i as f32, 1.7, 2.0);
            }
        }
        "m.hypno_rings" => {
            for r in [2.2, 5.6, 9.0] {
                p.ring(Ink, B, (12.0, 12.0), r);
            }
        }
        "m.spiral_lines" => {
            p.spiral(Ink, B, (12.0, 12.0), 9.4, 3.0, 0.0);
        }
        "flow" => {
            for (y, k) in [(5.0, 1.0), (9.0, 1.6), (13.4, 1.6), (18.0, 1.0)] {
                p.curve(Ink, W, [(3.0, y + 1.6 * k), (8.4, y - 4.4 * k), (13.6, y + 5.4 * k), (21.0, y - 1.4 * k)]);
            }
        }
        "m.woodcut" => {
            for (i, (x0, x1)) in [(4.0, 17.0), (6.4, 21.0), (3.0, 15.0), (7.0, 20.0), (4.4, 18.0)].into_iter().enumerate() {
                let y = 4.4 + 3.8 * i as f32;
                let m = (x0 + x1) / 2.0;
                p.fan(Ink, (m, y), &[(x0, y + 0.7), (m - 2.0, y - 1.3), (x1, y - 0.5), (m + 2.0, y + 1.2)]);
            }
        }
        "m.swirl_paint" => {
            p.spiral(Soft, 4.2, (12.0, 12.0), 8.0, 1.6, 0.0);
            p.spiral(Ink, W, (12.0, 12.0), 9.4, 1.9, 20.0);
        }
        "textile" => {
            for i in 0..3 {
                let k = 4.0 + 6.0 * i as f32;
                p.slab(Soft, [3.0, k, 21.0, k + 4.0], 0.6);
            }
            for i in 0..3 {
                let x = 4.0 + 6.0 * i as f32;
                for j in 0..3 {
                    let y = 4.0 + 6.0 * j as f32;
                    if (i + j) % 2 == 0 {
                        p.slab(Ink, [x, y - 1.2, x + 4.0, y + 5.2], 0.6);
                    }
                }
            }
        }
        "m.cross_stitch" => {
            for (x, y) in [(3.6, 3.6), (9.6, 3.6), (15.6, 3.6), (3.6, 9.6), (15.6, 9.6), (3.6, 15.6), (9.6, 15.6), (15.6, 15.6), (9.6, 9.6)]
            {
                let t = if (x, y) == (9.6, 9.6) { Soft } else { Ink };
                p.line(t, W, &[(x + 0.4, y + 0.4), (x + 4.4, y + 4.4)]);
                p.line(t, W, &[(x + 4.4, y + 0.4), (x + 0.4, y + 4.4)]);
            }
        }
        "m.knit" => {
            for c in 0..3 {
                for r in 0..4 {
                    let (x, y) = (6.0 + 6.0 * c as f32, 4.0 + 4.4 * r as f32);
                    p.line(if (c + r) % 2 == 0 { Ink } else { Soft }, 2.2, &[(x - 2.0, y), (x, y + 3.0), (x + 2.0, y)]);
                }
            }
        }
        "m.linen" => {
            for i in 0..7 {
                let k = 3.6 + 2.8 * i as f32;
                p.line(if i % 2 == 0 { Ink } else { Soft }, N, &[(3.2, k), (20.8, k)]);
                p.line(if i % 2 == 0 { Soft } else { Ink }, N, &[(k, 3.2), (k, 20.8)]);
            }
        }
        "bleed" => {
            p.disc(Ink, (12.0, 12.0), 4.8);
            for (i, l) in [9.6, 7.4, 9.0, 8.0, 9.8, 7.0, 9.2, 8.2, 9.4, 7.6].into_iter().enumerate() {
                let a = (36.0 * i as f32 + 8.0).to_radians();
                let at = |r: f32, o: f32| (12.0 + r * (a + o).cos(), 12.0 + r * (a + o).sin());
                p.curve(Ink, N, [at(4.0, 0.0), at(6.0, 0.22), at(7.0, -0.2), at(l, 0.1)]);
            }
        }
        "smooth_paint" => {
            p.fan(Ink, (9.0, 13.0), &[(3.4, 17.6), (5.4, 10.4), (14.6, 3.8), (17.4, 6.6), (13.4, 15.6), (6.2, 20.4)]);
            p.line(Ink, B, &[(16.0, 5.2), (20.8, 2.8)]);
            p.curve(Soft, B, [(10.0, 20.6), (14.0, 18.0), (17.0, 21.4), (21.0, 18.6)]);
        }
        "line_art" => {
            p.fan(Ink, (12.0, 10.0), &[(12.0, 20.8), (6.8, 11.4), (8.8, 3.4), (15.2, 3.4), (17.2, 11.4)]);
            p.disc(Back, (12.0, 10.4), 1.6);
            p.line(Back, N, &[(12.0, 11.0), (12.0, 18.6)]);
        }
        "brushwork" | "kind.stylize" => brush(p),
        "watercolour" => {
            p.disc(Faint, (9.4, 14.0), 6.6);
            p.disc(Soft, (14.6, 15.4), 5.4);
            let d = p.drop((14.0, 8.4), 3.4);
            p.fan(Ink, (14.0, 7.8), &d);
        }

        // ---------------------------------------------------------------------------- Print
        "paper_cut" => {
            for (i, t) in [Faint, Soft, Ink].into_iter().enumerate() {
                let y = 9.0 + 4.0 * i as f32;
                let mut pts: Vec<P> =
                    (0..=20).map(|k| k as f32 / 20.0).map(|k| (3.0 + 18.0 * k, y - 2.4 * (k * 6.3 + 2.1 * i as f32).sin())).collect();
                pts.extend([(21.0, 21.0), (3.0, 21.0)]);
                p.fan(t, (12.0, 19.6), &pts);
            }
            p.disc(Ink, (16.6, 5.0), 2.2);
        }
        "spot_inks" | "kind.print" => {
            p.slab(Tint(0), [3.4, 3.4, 14.4, 14.4], 1.0);
            p.slab(Tint(1), [9.6, 9.6, 20.6, 20.6], 1.0);
            p.ring(Ink, W, (12.0, 12.0), 4.6);
            p.line(Ink, N, &[(12.0, 4.4), (12.0, 19.6)]);
            p.line(Ink, N, &[(4.4, 12.0), (19.6, 12.0)]);
        }
        "ink_spread" => {
            p.disc(Ink, (11.4, 11.6), 5.6);
            for (c, r) in [((17.0, 9.4), 2.6), ((15.8, 16.0), 2.8), ((7.0, 16.6), 2.4), ((6.4, 7.6), 2.4), ((13.0, 5.4), 2.0)] {
                p.disc(Ink, c, r);
            }
            p.disc(Soft, (20.2, 18.8), 1.5);
            p.disc(Soft, (3.8, 12.0), 1.0);
            p.disc(Back, (10.2, 10.6), 2.0);
        }
        "m.wet_bleed" => {
            p.disc(Faint, (12.0, 13.0), 8.6);
            p.disc(Soft, (12.0, 13.0), 6.0);
            let d = p.drop((12.0, 13.0), 3.4);
            p.fan(Ink, (12.0, 12.4), &d);
        }
        "paper" => {
            sheet(p);
            for ((x, y), _) in specks(12, 23) {
                p.disc(Soft, (7.2 + 9.4 * x, 9.0 + 10.0 * y), 0.6);
            }
        }
        "m.cold_press" => {
            sheet(p);
            for r in 0..4 {
                for c in 0..3 {
                    p.arc(Soft, N, (8.6 + 3.4 * c as f32, 11.0 + 2.8 * r as f32), (1.1, 0.8), 180.0, 360.0);
                }
            }
        }
        "m.rough_paper" => {
            let mut pts: Vec<P> = teeth((4.6, 19.4), 3.4, 1.2, 5);
            pts.extend(teeth((19.4, 4.6), 20.6, -1.2, 5));
            p.fan(Ink, (12.0, 12.0), &pts);
            for ((x, y), z) in specks(14, 91) {
                p.line(Soft, N, &[(6.4 + 9.6 * x, 7.0 + 10.0 * y), (7.4 + 9.6 * x + z, 7.6 + 10.0 * y)]);
            }
        }
        "m.newsprint_paper" => {
            p.slab(Ink, [4.0, 3.4, 20.0, 20.6], 0.8);
            p.slab(Back, [6.0, 5.6, 18.0, 8.4], 0.3);
            p.slab(Soft, [6.0, 10.4, 11.4, 15.4], 0.3);
            for y in [11.0, 13.0, 15.0] {
                p.line(Back, N, &[(13.0, y), (17.6, y)]);
            }
            p.line(Back, N, &[(6.4, 17.8), (17.6, 17.8)]);
        }
        "m.kraft_paper" => {
            p.slab(Rgb(198, 150, 98), [4.0, 5.6, 20.0, 20.4], 0.8);
            p.frame(Ink, W, [4.0, 5.6, 20.0, 20.4], 0.8);
            p.line(Ink, W, &[(12.0, 5.8), (12.0, 20.2)]);
            p.line(Ink, W, &[(4.2, 12.6), (19.8, 12.6)]);
            p.arc(Ink, W, (9.6, 4.6), (2.2, 1.7), 0.0, 360.0);
            p.arc(Ink, W, (14.4, 4.6), (2.2, 1.7), 0.0, 360.0);
        }
        "m.crumpled" => {
            p.fan(
                Ink,
                (12.0, 12.0),
                &[(5.0, 5.6), (11.0, 3.0), (18.4, 4.8), (21.0, 11.4), (18.6, 18.6), (11.8, 21.0), (5.2, 18.4), (3.0, 12.0)],
            );
            p.fill(Soft, &[(5.0, 5.6), (11.0, 3.0), (12.6, 10.0)]);
            p.fill(Soft, &[(21.0, 11.4), (18.6, 18.6), (12.6, 10.0)]);
            p.fill(Faint, &[(5.2, 18.4), (11.8, 21.0), (9.6, 13.6)]);
            p.line(Back, N, &[(3.6, 12.0), (9.6, 13.6), (12.6, 10.0), (18.0, 5.4)]);
        }
        "m.thermal_paper" => {
            let mut pts = vec![(6.0, 3.0), (18.0, 3.0)];
            pts.extend(teeth((18.0, 6.0), 19.6, 1.6, 4));
            p.fan(Ink, (12.0, 11.0), &pts);
            for (y, x) in [(6.6, 15.6), (9.4, 13.6), (12.2, 15.6), (15.0, 12.6)] {
                p.line(Back, N, &[(8.4, y), (x, y)]);
            }
        }
        "border" => {
            p.frame(Ink, B, [3.6, 3.6, 20.4, 20.4], 1.0);
            p.frame(Soft, N, [6.8, 6.8, 17.2, 17.2], 0.4);
            hills(p, [7.4, 8.6, 16.6, 16.8]);
        }
        "m.instant_mount" => {
            p.slab(Ink, [4.4, 3.0, 19.6, 21.0], 0.8);
            p.slab(Back, [6.4, 5.0, 17.6, 16.2], 0.3);
            p.disc(Ink, (14.4, 8.4), 1.5);
            p.fill(Soft, &[(6.4, 16.2), (10.8, 9.6), (15.2, 16.2)]);
        }
        "m.white_margin" => {
            p.slab(Ink, [2.8, 4.0, 21.2, 20.0], 0.6);
            p.slab(Back, [6.4, 7.6, 17.6, 16.4], 0.2);
        }
        "m.rounded_corners" => {
            p.slab(Soft, [5.2, 5.2, 18.8, 18.8], 4.6);
            p.frame(Ink, B, [4.0, 4.0, 20.0, 20.0], 6.0);
        }
        "m.film_strip" => {
            film(p, [2.6, 4.4, 21.4, 19.6]);
            hills(p, [5.6, 8.8, 18.4, 15.4]);
        }
        "m.torn_edge" => {
            let mut pts = vec![(3.8, 3.6), (20.2, 3.6)];
            pts.extend([(20.2, 16.0), (17.4, 18.4), (15.0, 16.4), (12.2, 20.0), (9.8, 17.0), (7.0, 19.6), (3.8, 16.6)]);
            p.fan(Ink, (12.0, 9.6), &pts);
            p.slab(Back, [6.6, 6.4, 17.4, 13.6], 0.3);
        }
        "m.deckled" => {
            p.fan(Ink, (12.0, 12.0), &wobbly([4.4, 3.8, 19.6, 20.2], 0.9, 3.5));
            p.slab(Back, [7.4, 6.8, 16.6, 17.2], 0.3);
        }
        "cracks" => {
            p.line(Ink, B, &[(3.0, 8.0), (8.4, 9.6), (12.0, 13.0), (17.0, 12.2), (21.0, 15.4)]);
            p.line(Ink, W, &[(8.4, 9.6), (10.0, 3.2)]);
            p.line(Ink, W, &[(12.0, 13.0), (9.6, 17.4), (11.2, 21.0)]);
            p.line(Ink, N, &[(17.0, 12.2), (19.6, 6.4)]);
            p.line(Ink, N, &[(9.6, 17.4), (4.4, 18.6)]);
        }
        "m.peeling" => {
            p.slab(Soft, [3.4, 3.4, 20.6, 20.6], 0.8);
            p.fan(Back, (17.4, 17.4), &[(20.8, 8.6), (20.8, 20.8), (8.6, 20.8)]);
            p.fan(Ink, (13.6, 13.6), &[(20.6, 8.6), (8.6, 20.6), (11.0, 11.0)]);
        }
        "m.dry_earth" => {
            for h in [
                vec![(3.2, 3.2), (10.4, 3.2), (9.4, 9.4), (3.2, 10.4)],
                vec![(11.8, 3.2), (20.8, 3.2), (20.8, 8.0), (15.4, 11.0), (10.8, 9.2)],
                vec![(3.2, 12.0), (9.8, 10.8), (13.2, 13.2), (10.4, 20.8), (3.2, 20.8)],
                vec![(14.6, 12.6), (20.8, 9.4), (20.8, 20.8), (11.8, 20.8)],
            ] {
                p.fill(Ink, &h);
            }
        }
        "print_wall" => {
            for (i, (x, y)) in [(3.0, 3.2), (9.4, 4.2), (15.8, 3.0), (3.4, 12.8), (9.6, 13.4), (15.8, 12.4)].into_iter().enumerate() {
                p.slab(if i % 2 == 0 { Ink } else { Soft }, [x, y, x + 5.4, y + 7.8], 0.4);
            }
        }
        "torn_strips" => {
            for (i, (y, t)) in [(3.4, Ink), (5.6, Soft), (3.0, Ink)].into_iter().enumerate() {
                let x = 3.0 + 6.3 * i as f32;
                let mut pts = vec![(x, y), (x + 5.4, y)];
                pts.extend([(x + 5.4, y + 14.2), (x + 3.8, y + 15.6), (x + 2.6, y + 14.0), (x + 1.2, y + 16.0), (x, y + 14.4)]);
                p.fan(t, (x + 2.7, y + 7.0), &pts);
            }
        }

        // --------------------------------------------------------------------------- Optics
        "blur" => {
            p.disc(Faint, (12.0, 12.0), 9.4);
            p.disc(Soft, (12.0, 12.0), 6.4);
            p.disc(Ink, (12.0, 12.0), 3.0);
        }
        "m.soft_focus" => {
            p.ring(Ink, W, (12.0, 12.0), 9.0);
            p.disc(Faint, (12.0, 12.0), 6.2);
            p.disc(Soft, (12.0, 12.0), 3.6);
        }
        "sharpen" => {
            p.fill(Ink, &[(12.0, 3.0), (12.0, 20.4), (2.8, 20.4)]);
            p.shut(Ink, W, &[(12.0, 3.4), (21.0, 20.2), (3.0, 20.2)]);
        }
        "vignette" => {
            p.slab(Ink, [3.0, 4.4, 21.0, 19.6], 1.2);
            let pts: Vec<P> =
                (0..36).map(|i| (i as f32 * 10.0f32).to_radians()).map(|a| (12.0 + 7.8 * a.cos(), 12.0 + 6.2 * a.sin())).collect();
            p.fill(Back, &pts);
        }
        "m.white_vignette" => {
            for (r, t) in [((9.6, 8.0), Faint), ((7.6, 6.2), Soft), ((5.2, 4.2), Ink)] {
                let pts: Vec<P> =
                    (0..36).map(|i| (i as f32 * 10.0f32).to_radians()).map(|a| (12.0 + r.0 * a.cos(), 12.0 + r.1 * a.sin())).collect();
                p.fill(t, &pts);
            }
            p.frame(Ink, N, [2.2, 3.6, 21.8, 20.4], 1.0);
        }
        "m.scope_mask" => {
            p.ring(Ink, B, (12.0, 12.0), 8.6);
            for (a, b) in
                [((12.0, 3.0), (12.0, 9.2)), ((12.0, 14.8), (12.0, 21.0)), ((3.0, 12.0), (9.2, 12.0)), ((14.8, 12.0), (21.0, 12.0))]
            {
                p.line(Ink, N, &[a, b]);
            }
            p.disc(Ink, (12.0, 12.0), 0.9);
        }
        "m.dark_corners" => {
            p.frame(Soft, N, [3.2, 3.2, 20.8, 20.8], 0.4);
            for (x, y, dx, dy) in [(3.0, 3.0, 1.0, 1.0), (21.0, 3.0, -1.0, 1.0), (21.0, 21.0, -1.0, -1.0), (3.0, 21.0, 1.0, -1.0)] {
                let mut pts = vec![(x, y), (x + 7.6 * dx, y)];
                pts.extend((0..=8).map(|i| {
                    let a = (90.0 * i as f32 / 8.0f32).to_radians();
                    (x + 7.6 * dx - 7.6 * dx * a.sin(), y + 7.6 * dy - 7.6 * dy * a.cos())
                }));
                p.fan(Ink, (x + 0.6 * dx, y + 0.6 * dy), &pts);
            }
        }
        "chromatic_aberration" => {
            p.ring(RED, B, (9.6, 12.0), 6.6);
            p.ring(YELLOW, B, (14.4, 12.0), 6.6);
            p.ring(Ink, B, (12.0, 12.0), 6.6);
        }
        "lens_distortion" => {
            p.curve(Ink, W, [(4.6, 4.6), (9.0, 2.6), (15.0, 2.6), (19.4, 4.6)]);
            p.curve(Ink, W, [(4.6, 19.4), (9.0, 21.4), (15.0, 21.4), (19.4, 19.4)]);
            p.curve(Ink, W, [(4.6, 4.6), (2.6, 9.0), (2.6, 15.0), (4.6, 19.4)]);
            p.curve(Ink, W, [(19.4, 4.6), (21.4, 9.0), (21.4, 15.0), (19.4, 19.4)]);
            p.curve(Soft, N, [(9.4, 3.2), (8.0, 9.0), (8.0, 15.0), (9.4, 20.8)]);
            p.curve(Soft, N, [(14.6, 3.2), (16.0, 9.0), (16.0, 15.0), (14.6, 20.8)]);
            p.curve(Soft, N, [(3.2, 9.4), (9.0, 8.0), (15.0, 8.0), (20.8, 9.4)]);
            p.curve(Soft, N, [(3.2, 14.6), (9.0, 16.0), (15.0, 16.0), (20.8, 14.6)]);
        }
        "m.fisheye" => {
            p.fan(
                Ink,
                (12.0, 12.0),
                &[(2.8, 12.0), (6.6, 7.6), (12.0, 5.8), (17.4, 7.6), (21.2, 12.0), (17.4, 16.4), (12.0, 18.2), (6.6, 16.4)],
            );
            p.disc(Back, (12.0, 12.0), 4.4);
            p.disc(Ink, (12.0, 12.0), 2.5);
            p.disc(Back, (13.0, 11.0), 0.8);
        }
        "bloom" => {
            p.disc(Faint, (12.0, 12.0), 9.6);
            p.disc(Soft, (12.0, 12.0), 6.6);
            p.star(Ink, (12.0, 12.0), 2.6, 9.4, 4);
            p.disc(Ink, (12.0, 12.0), 3.4);
        }
        "m.tight_glow" => {
            p.disc(Faint, (12.0, 12.0), 6.8);
            p.disc(Ink, (12.0, 12.0), 3.8);
            p.rays(Ink, N, (12.0, 12.0), 8.2, 10.0, 12, 0.0);
        }
        "m.tube_bloom" => {
            p.line(Faint, 8.0, &[(7.0, 12.0), (17.0, 12.0)]);
            p.line(Soft, 5.2, &[(6.0, 12.0), (18.0, 12.0)]);
            p.line(Ink, B, &[(5.0, 12.0), (19.0, 12.0)]);
            p.line(Ink, W, &[(3.0, 9.6), (3.0, 14.4)]);
            p.line(Ink, W, &[(21.0, 9.6), (21.0, 14.4)]);
        }
        "m.lamp_glow" => {
            p.disc(Faint, (12.0, 10.0), 8.0);
            p.disc(Ink, (12.0, 9.6), 5.0);
            p.slab(Ink, [9.8, 13.4, 14.2, 16.0], 0.4);
            p.line(Ink, W, &[(9.8, 18.0), (14.2, 18.0)]);
            p.line(Ink, W, &[(10.8, 20.4), (13.2, 20.4)]);
        }
        "m.neon_glow" => {
            for (t, w) in [(Faint, 6.0), (PINK, 3.4), (Ink, 1.3)] {
                p.line(t, w, &[(7.0, 18.4), (7.0, 5.6), (17.0, 18.4), (17.0, 5.6)]);
            }
        }
        "m.neon_haze" => {
            p.wave(PINK, B, (3.6, 20.4), 7.0, 1.8, 1.5);
            p.wave(Ink, B, (3.6, 20.4), 12.4, 1.8, 1.5);
            p.wave(CYAN, B, (3.6, 20.4), 17.8, 1.8, 1.5);
        }
        "halation" => {
            p.disc(RED, (12.0, 12.0), 8.8);
            p.ring(Ink, N, (12.0, 12.0), 8.8);
            p.disc(Ink, (12.0, 12.0), 5.0);
        }
        "m.highlight_glow" => {
            p.disc(Soft, (12.0, 12.0), 8.0);
            p.star(Ink, (12.0, 12.0), 3.4, 9.6, 8);
        }
        "diffusion" => {
            p.arc(Ink, W, (12.0, 11.6), (5.4, 5.4), 180.0, 360.0);
            p.slice(Soft, (12.0, 11.6), 5.4, 180.0, 360.0);
            p.wave(Ink, W, (3.0, 21.0), 14.2, 0.9, 2.0);
            p.wave(Soft, W, (5.0, 19.0), 17.4, 0.9, 1.5);
            p.wave(Faint, W, (7.0, 17.0), 20.4, 0.9, 1.0);
        }
        "m.soft_lens" => {
            p.fan(
                Soft,
                (12.0, 12.0),
                &[(12.0, 2.8), (15.6, 6.6), (16.8, 12.0), (15.6, 17.4), (12.0, 21.2), (8.4, 17.4), (7.2, 12.0), (8.4, 6.6)],
            );
            p.shut(Ink, W, &[(12.0, 2.8), (15.6, 6.6), (16.8, 12.0), (15.6, 17.4), (12.0, 21.2), (8.4, 17.4), (7.2, 12.0), (8.4, 6.6)]);
            p.line(Ink, N, &[(2.8, 9.4), (7.0, 9.4)]);
            p.line(Ink, N, &[(2.8, 14.6), (7.0, 14.6)]);
            p.line(Ink, N, &[(17.0, 9.8), (21.0, 12.0), (17.0, 14.2)]);
        }
        "tilt_shift" => {
            p.slab(Faint, [3.0, 3.4, 21.0, 8.0], 0.8);
            p.slab(Faint, [3.0, 16.0, 21.0, 20.6], 0.8);
            p.fill(Ink, &[(4.6, 12.2), (8.2, 8.8), (11.8, 12.2)]);
            p.slab(Ink, [5.6, 12.0, 10.8, 15.4], 0.2);
            p.slab(Ink, [13.6, 9.4, 18.6, 15.4], 0.3);
            p.disc(Back, (16.1, 12.0), 0.9);
        }
        "motion_blur" => {
            p.disc(Ink, (15.8, 12.0), 5.2);
            for (y, x) in [(8.2, 4.8), (12.0, 2.8), (15.8, 6.0)] {
                p.line(Soft, W, &[(x, y), (9.4, y)]);
            }
        }
        "radial_blur" => {
            p.rays(Ink, W, (12.0, 12.0), 6.4, 9.8, 12, 0.0);
            p.rays(Soft, N, (12.0, 12.0), 3.2, 5.0, 12, 15.0);
            p.disc(Ink, (12.0, 12.0), 1.4);
        }
        "light_leak" => {
            let c = if p.tints.is_empty() { Rgb(255, 178, 70) } else { Tint(0) };
            p.fan(c, (6.0, 12.0), &[(3.4, 4.4), (9.0, 4.4), (13.8, 9.0), (10.6, 13.6), (12.6, 19.6), (3.4, 19.6)]);
            p.fan(Ink, (4.6, 12.0), &[(3.4, 6.6), (6.4, 9.0), (7.4, 12.6), (5.8, 17.6), (3.4, 18.4)]);
            picture(p, [3.0, 4.4, 21.0, 19.6]);
        }
        "star_glints" => {
            p.star(Ink, (10.4, 13.0), 1.6, 8.8, 4);
            p.star(Ink, (18.8, 5.4), 0.7, 3.6, 4);
        }
        "m.star_six" => {
            p.star(Ink, (12.0, 12.0), 1.9, 9.8, 6);
        }
        "m.lens_streak" => {
            p.fan(Ink, (12.0, 12.0), &[(2.0, 12.0), (12.0, 10.6), (22.0, 12.0), (12.0, 13.4)]);
            p.disc(Soft, (12.0, 12.0), 4.4);
            p.disc(Ink, (12.0, 12.0), 2.6);
            p.disc(Faint, (18.6, 17.0), 1.7);
            p.disc(Faint, (5.6, 7.2), 1.2);
        }
        "light_rays" => {
            p.slice(Ink, (3.6, 3.6), 5.0, 0.0, 90.0);
            for a in [8.0, 32.0, 56.0, 80.0] {
                let at = |r: f32, d: f32| {
                    let a = (a + d - 0.0f32).to_radians();
                    (3.6 + r * a.cos(), 3.6 + r * a.sin())
                };
                p.fill(Soft, &[at(7.0, -2.4), at(17.6, -5.0), at(17.6, 5.0), at(7.0, 2.4)]);
            }
        }
        "prism_light" => {
            for (i, t) in [RED, YELLOW, GREEN, VIOLET].into_iter().enumerate() {
                p.line(t, W, &[(14.4, 11.4 + 0.7 * i as f32), (21.4, 9.0 + 2.8 * i as f32)]);
            }
            p.line(Ink, W, &[(2.4, 15.4), (8.0, 12.6)]);
            p.shut(Ink, W, &[(11.4, 4.2), (18.4, 18.4), (4.4, 18.4)]);
        }
        "cast_light" => {
            for (x, y) in [(6.0, 3.6), (13.4, 5.6), (6.0, 12.0), (13.4, 14.0)] {
                p.fill(Ink, &[(x, y), (x + 6.2, y + 1.7), (x + 6.2, y + 8.2), (x, y + 6.5)]);
            }
        }
        "kind.optics" => {
            p.ring(Ink, W, (12.0, 12.0), 9.0);
            let h = hexagon((12.0, 12.0), 5.0, 0.0);
            let far: Vec<P> = hexagon((12.0, 12.0), 8.6, 46.0);
            for i in 0..6 {
                p.line(Ink, W, &[h[i], far[i]]);
            }
            p.shut(Ink, W, &h);
        }

        // -------------------------------------------------------------------------- Distort
        "wave_warp" => {
            for x in [5.0, 12.0, 19.0] {
                p.wave_down(Ink, W, (3.4, 20.6), x, 2.0, 1.0);
            }
            for y in [5.6, 12.0, 18.4] {
                p.wave(Soft, N, (3.4, 20.6), y, 1.2, 1.0);
            }
        }
        "noise_warp" => {
            p.fan(Soft, (12.0, 12.0), &wobbly([6.6, 6.6, 17.4, 17.4], 1.2, 1.5));
            p.shut(Ink, W, &wobbly([4.4, 4.4, 19.6, 19.6], 1.5, 1.5));
        }
        "m.melt" | "m.melt_down" => {
            p.slab(Ink, [3.2, 3.2, 20.8, 8.0], 1.0);
            let far = if name == "m.melt" { [14.0, 19.4, 11.6, 16.8] } else { [20.4, 13.6, 17.2, 11.6] };
            for (i, y) in far.into_iter().enumerate() {
                let x = 5.4 + 4.4 * i as f32;
                p.line(if name == "m.melt" || i % 2 == 0 { Ink } else { Soft }, 3.4, &[(x, 7.0), (x, y)]);
            }
        }
        "m.brush_wobble" => {
            p.wave(Ink, 3.6, (4.0, 20.0), 8.0, 2.2, 1.5);
            p.wave(Soft, 3.6, (4.0, 20.0), 16.0, 2.2, 1.5);
        }
        "m.wobble" => {
            for y in [6.0, 12.0, 18.0] {
                p.wave(Ink, B, (3.4, 20.6), y, 2.2, 1.0);
            }
        }
        "mirror" => {
            p.fill(Ink, &[(9.8, 5.0), (9.8, 19.0), (2.8, 19.0)]);
            p.shut(Ink, W, &[(14.4, 5.8), (14.4, 18.6), (20.8, 18.6)]);
            for y in [3.4, 8.0, 12.6, 17.2] {
                p.line(Soft, N, &[(12.1, y), (12.1, y + 2.8)]);
            }
        }
        "kaleidoscope" => {
            let q = |r: f32, a: f32| (12.0 + r * a.to_radians().cos(), 12.0 + r * a.to_radians().sin());
            for i in 0..6 {
                let a = 60.0 * i as f32 - 90.0;
                p.fill(Ink, &[(12.0, 12.0), q(5.4, a - 24.0), q(9.8, a), q(5.4, a + 24.0)]);
                p.disc(Soft, q(8.2, a + 30.0), 1.5);
            }
            p.disc(Back, (12.0, 12.0), 1.7);
        }
        "water_rings" => {
            for (r, t) in [(9.4, Soft), (6.0, Ink), (2.6, Ink)] {
                p.arc(t, W, (12.0, 16.0), (r, r * 0.46), 0.0, 360.0);
            }
            let d = p.drop((12.0, 7.4), 2.4);
            p.fan(Ink, (12.0, 7.0), &d);
        }
        "fluted_glass" => {
            for i in 0..5 {
                let x = 3.0 + 3.6 * i as f32;
                p.slab(if i % 2 == 0 { Faint } else { Back }, [x, 3.4, x + 3.6, 20.6], 0.0);
                // A disc, cut and moved in every rib.
                let up = if i % 2 == 0 { -1.4 } else { 1.4 };
                let h = [2.4, 5.0, 6.0, 5.0, 2.4][i];
                p.slab(Ink, [x, 12.0 - h + up, x + 3.6, 12.0 + h + up], 0.9);
            }
            p.frame(Ink, N, [3.0, 3.4, 21.0, 20.6], 0.8);
        }
        "m.frosted_ribs" => {
            for i in 0..5 {
                let x = 4.6 + 3.7 * i as f32;
                p.line(if i % 2 == 0 { Ink } else { Soft }, B, &[(x, 4.0), (x, 20.0)]);
            }
            for ((x, y), _) in specks(10, 57) {
                p.disc(Ink, (6.4 + 11.6 * x, 5.0 + 14.0 * y), 0.6);
            }
        }
        "prism" => {
            p.fill(Soft, &[(7.0, 4.4), (17.0, 4.4), (21.0, 10.0), (3.0, 10.0)]);
            p.shut(Ink, W, &[(7.0, 4.4), (17.0, 4.4), (21.0, 10.0), (12.0, 20.8), (3.0, 10.0)]);
            p.line(Ink, W, &[(3.0, 10.0), (21.0, 10.0)]);
            p.line(Ink, N, &[(7.0, 4.4), (8.6, 10.0), (12.0, 20.6), (15.4, 10.0), (17.0, 4.4)]);
        }
        "diffuse" => {
            p.slab(Ink, [8.0, 8.0, 16.0, 16.0], 0.6);
            for (x, y) in [(5.0, 6.0), (11.0, 4.0), (18.4, 5.4), (20.0, 11.6), (18.2, 18.4), (11.6, 20.0), (5.0, 18.0), (3.8, 12.0)] {
                p.slab(Soft, [x - 1.1, y - 1.1, x + 1.1, y + 1.1], 0.2);
            }
        }
        "m.sand_drift" => {
            for r in 0..5 {
                for c in 0..6 {
                    let k = c as f32 / 5.0;
                    let y = 5.0 + 3.6 * r as f32 - 2.6 * k * k;
                    p.disc(if c < 3 { Ink } else { Soft }, (3.6 + 3.3 * c as f32 + 0.8 * (r % 2) as f32, y), 1.4 - 0.8 * k);
                }
            }
        }
        "tiles" => {
            for (x, y) in [(3.2, 3.2), (12.6, 3.2), (3.2, 12.6), (12.6, 12.6)] {
                p.slab(Soft, [x, y, x + 8.2, y + 8.2], 1.8);
                p.line(Ink, W, &[(x + 1.6, y + 5.6), (x + 1.6, y + 1.6), (x + 5.6, y + 1.6)]);
            }
        }
        "m.mosaic_tiles" => {
            for r in 0..4 {
                for c in 0..4 {
                    let (x, y) = (3.0 + 4.7 * c as f32, 3.0 + 4.7 * r as f32);
                    let t = [Ink, Soft, Ink, Faint, Soft][(c * 2 + r * 3) % 5];
                    p.slab(t, [x, y, x + 3.9, y + 3.9], 0.9);
                }
            }
        }
        "m.diamond_panes" => {
            p.frame(Ink, W, [3.4, 3.4, 20.6, 20.6], 0.8);
            p.fill(Soft, &[(12.0, 6.8), (17.0, 12.0), (12.0, 17.2), (7.0, 12.0)]);
            p.line(Ink, W, &[(3.8, 8.6), (8.6, 3.6)]);
            p.line(Ink, W, &[(3.8, 15.4), (15.4, 3.6)]);
            p.line(Ink, W, &[(8.6, 20.4), (20.4, 8.6)]);
            p.line(Ink, W, &[(15.4, 20.4), (20.4, 15.4)]);
            p.line(Ink, W, &[(8.6, 3.6), (20.4, 15.4)]);
            p.line(Ink, W, &[(3.6, 8.6), (15.4, 20.4)]);
        }
        "vortex" => {
            for a in [0.0, 120.0, 240.0] {
                p.spiral(Ink, B, (12.0, 12.0), 9.6, 0.72, a);
            }
        }
        "pinch" => {
            for (a, b) in [((3.4, 3.4), (8.8, 8.8)), ((20.6, 3.4), (15.2, 8.8)), ((3.4, 20.6), (8.8, 15.2)), ((20.6, 20.6), (15.2, 15.2))] {
                p.arrow(Ink, W, a, b);
            }
            p.disc(Ink, (12.0, 12.0), 1.9);
        }
        "m.bulge" => {
            p.disc(Ink, (12.0, 12.0), 5.4);
            p.disc(Back, (13.6, 10.4), 1.3);
            for (a, b) in [((6.8, 6.8), (3.4, 3.4)), ((17.2, 6.8), (20.6, 3.4)), ((6.8, 17.2), (3.4, 20.6)), ((17.2, 17.2), (20.6, 20.6))] {
                p.arrow(Ink, W, a, b);
            }
        }
        "polar_wrap" => {
            p.arc(Ink, B, (12.0, 12.0), (8.6, 8.6), -60.0, 240.0);
            p.arrow(Ink, W, (8.6, 3.9), (10.4, 3.4));
            p.rays(Soft, N, (12.0, 12.0), 2.6, 6.2, 8, 0.0);
        }
        "m.little_planet" => {
            p.disc(Ink, (12.0, 13.2), 5.6);
            p.slab(Ink, [10.8, 3.4, 13.4, 8.4], 0.2);
            p.fill(Ink, &[(17.0, 7.6), (20.6, 6.2), (19.2, 9.8)]);
            p.fill(Ink, &[(4.2, 8.6), (6.6, 6.6), (8.0, 9.6)]);
            p.disc(Ink, (20.2, 15.4), 1.5);
            p.disc(Ink, (4.0, 16.0), 1.5);
            p.arc(Soft, W, (12.0, 13.2), (3.2, 3.2), 200.0, 300.0);
        }
        "m.tunnel" => {
            for (k, t) in [(9.2, Ink), (5.8, Soft), (2.8, Ink)] {
                p.frame(t, W, [12.0 - k, 12.0 - k, 12.0 + k, 12.0 + k], 0.6);
            }
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                p.line(Soft, N, &[(12.0 + 9.0 * x, 12.0 + 9.0 * y), (12.0 + 3.0 * x, 12.0 + 3.0 * y)]);
            }
        }
        "m.unwrap" => {
            p.arc(Ink, W, (7.0, 7.4), (3.8, 3.8), 90.0, 360.0);
            p.line(Ink, W, &[(7.0, 11.2), (17.0, 11.2)]);
            p.arrow(Ink, W, (8.0, 14.4), (12.0, 14.4));
            p.slab(Soft, [3.4, 17.4, 20.6, 20.6], 0.6);
        }
        "disperse" => {
            p.slice(Ink, (9.0, 12.0), 6.4, 70.0, 290.0);
            for (x, y, s) in [
                (12.6, 7.4, 1.5),
                (12.4, 11.0, 1.7),
                (12.8, 14.8, 1.5),
                (16.2, 5.6, 1.1),
                (16.0, 9.2, 1.3),
                (16.4, 13.0, 1.2),
                (15.6, 17.4, 1.1),
                (19.6, 7.6, 0.8),
                (20.0, 11.4, 0.9),
                (19.4, 15.6, 0.8),
            ] {
                p.slab(if x > 15.0 { Soft } else { Ink }, [x - s, y - s, x + s, y + s], 0.2);
            }
        }
        "wet_ground" => {
            p.fill(Ink, &[(12.0, 3.2), (18.4, 11.6), (5.6, 11.6)]);
            p.fill(Faint, &[(12.0, 21.0), (18.4, 13.4), (5.6, 13.4)]);
            p.wave(Ink, N, (3.0, 21.0), 12.5, 0.4, 3.0);
            p.wave(Ink, N, (6.0, 18.0), 16.2, 0.6, 2.0);
            p.wave(Ink, N, (8.6, 15.4), 19.2, 0.5, 1.0);
        }
        "kind.distort" => {
            for i in 0..4 {
                let k = 4.4 + 5.0 * i as f32;
                p.wave(Ink, W, (3.2, 20.8), k, 1.4, 1.0);
                p.wave_down(Ink, W, (3.2, 20.8), k, 1.4, 1.0);
            }
        }

        // -------------------------------------------------------------------------- Cut-out
        "place_subject" => {
            p.person(Ink, (12.0, 6.0), 1.15);
            for (x, y, dx, dy) in [(3.0, 3.0, 1.0, 1.0), (21.0, 3.0, -1.0, 1.0), (3.0, 21.0, 1.0, -1.0), (21.0, 21.0, -1.0, -1.0)] {
                p.line(Ink, W, &[(x + 4.0 * dx, y), (x, y), (x, y + 4.0 * dy)]);
            }
        }
        "backdrop" => {
            p.slab(Tint(0), [3.0, 3.4, 21.0, 20.6], 1.2);
            p.frame(Ink, N, [3.0, 3.4, 21.0, 20.6], 1.2);
            p.person(Ink, (12.0, 8.0), 1.2);
        }
        "shape_behind" => {
            p.disc(Tint(0), (12.0, 10.8), 8.0);
            p.ring(Ink, N, (12.0, 10.8), 8.0);
            p.person(Ink, (12.0, 7.6), 1.28);
        }
        "pop_out" => {
            p.frame(Soft, W, [4.0, 8.6, 20.0, 20.6], 0.8);
            p.person(Ink, (12.0, 2.8), 1.4);
            p.line(Ink, W, &[(4.0, 14.0), (4.0, 20.6), (20.0, 20.6), (20.0, 14.0)]);
        }
        "portrait_blur" => {
            for (c, r) in [((5.0, 6.4), 2.8), ((19.2, 7.6), 2.4), ((4.6, 15.0), 1.9), ((20.0, 15.4), 1.7), ((17.0, 3.8), 1.3)] {
                p.disc(Faint, c, r);
            }
            p.person(Ink, (12.0, 6.0), 1.42);
        }
        "sticker" => {
            p.within(Ink, (12.0, 5.8), 1.16, 2.6);
            p.person(Back, (12.0, 5.8), 1.16);
        }
        "torn_edge" => {
            p.fan(
                Ink,
                (12.0, 13.0),
                &[
                    (3.4, 20.8),
                    (4.6, 16.0),
                    (6.4, 14.2),
                    (6.0, 11.0),
                    (7.6, 9.0),
                    (7.0, 5.6),
                    (9.6, 4.6),
                    (11.6, 2.8),
                    (14.0, 4.4),
                    (16.6, 5.2),
                    (16.4, 8.6),
                    (18.0, 10.6),
                    (17.4, 13.6),
                    (19.6, 16.4),
                    (20.8, 20.8),
                ],
            );
            p.person(Back, (12.0, 6.4), 1.1);
        }
        "doodle" => {
            p.person(Ink, (12.0, 8.8), 1.12);
            p.line(YELLOW, W, &[(8.2, 7.2), (7.6, 2.8), (10.4, 5.0), (12.0, 2.2), (13.6, 5.0), (16.4, 2.8), (15.8, 7.2)]);
            p.star(Ink, (4.4, 12.0), 0.8, 2.2, 5);
            p.curve(Ink, N, [(18.8, 9.4), (21.4, 10.4), (18.4, 12.0), (21.0, 13.4)]);
        }
        "glow_behind" => {
            p.disc(Tint(0), (12.0, 11.4), 6.6);
            p.rays(Ink, W, (12.0, 11.4), 8.0, 10.0, 12, 15.0);
            p.person(Ink, (12.0, 7.8), 1.24);
        }
        "contour_rings" => {
            p.around(Soft, W, (12.0, 6.8), 0.92, 4.2);
            p.around(Ink, W, (12.0, 6.8), 0.92, 2.0);
            p.person(Ink, (12.0, 6.8), 0.92);
        }
        "repeats" => {
            p.person(Faint, (16.6, 5.0), 1.2);
            p.person(Soft, (12.4, 6.0), 1.2);
            p.person(Ink, (8.2, 7.0), 1.2);
        }
        "cast_shadow" => {
            p.fill(Faint, &[(8.6, 19.8), (17.0, 10.6), (21.4, 13.0), (15.0, 19.8)]);
            p.disc(Faint, (19.6, 9.4), 2.4);
            p.person(Ink, (9.6, 5.6), 1.36);
        }
        "rim_light" => {
            p.person(Soft, (11.6, 5.6), 1.4);
            p.arc(Ink, B, (11.6, 9.2), (3.8, 3.8), -80.0, 50.0);
            p.arc(Ink, B, (11.6, 20.2), (6.9, 6.3), -62.0, -4.0);
            p.rays(Ink, N, (19.8, 5.4), 0.0, 2.0, 6, 0.0);
        }
        "kind.cut-out" | "genre.cut-out" => scissors(p),

        // --------------------------------------------------------------------------- Glitch
        "rgb_shift" => {
            p.slab(CYAN, [3.0, 4.6, 14.6, 16.2], 1.0);
            p.slab(YELLOW, [9.4, 7.8, 21.0, 19.4], 1.0);
            p.slab(Ink, [6.2, 6.2, 17.8, 17.8], 1.0);
        }
        "m.rgb_drop" => {
            p.slab(CYAN, [4.6, 3.0, 19.4, 12.0], 1.0);
            p.slab(YELLOW, [4.6, 12.0, 19.4, 21.0], 1.0);
            p.slab(Ink, [4.6, 7.0, 19.4, 17.0], 1.0);
        }
        "pixel_sort" => {
            for (i, (a, b)) in [(4.0, 13.0), (7.0, 20.0), (3.6, 10.0), (9.0, 18.0), (5.0, 15.0), (8.0, 21.0)].into_iter().enumerate() {
                let x = 3.2 + 3.0 * i as f32;
                p.slab(Soft, [x, a, x + 2.5, b], 0.3);
                p.slab(Ink, [x, a, x + 2.5, a + 3.4], 0.3);
            }
        }
        "m.sort_bright" => {
            for (i, l) in [10.0, 15.0, 7.0, 18.0, 12.0].into_iter().enumerate() {
                let y = 3.6 + 3.6 * i as f32;
                p.slab(Soft, [3.0, y, 3.0 + l, y + 2.8], 0.3);
                p.slab(Ink, [3.0 + l * 0.55, y, 3.0 + l, y + 2.8], 0.3);
            }
        }
        "m.sort_hue" => {
            for (i, (t, h)) in [(YELLOW, 8.0), (GREEN, 14.0), (CYAN, 17.0), (VIOLET, 11.0), (PINK, 6.0)].into_iter().enumerate() {
                let x = 3.0 + 3.7 * i as f32;
                p.slab(t, [x, 3.4, x + 3.2, 3.4 + h], 0.5);
            }
        }
        "m.sort_fall" => {
            for (i, h) in [6.0, 12.0, 9.0, 15.0, 8.0].into_iter().enumerate() {
                let x = 3.0 + 3.7 * i as f32;
                p.slab(Ink, [x, 3.0, x + 3.0, 3.0 + h], 0.3);
                p.slab(Soft, [x, 4.2 + h, x + 3.0, 6.0 + h], 0.3);
            }
        }
        "scanlines" => {
            screen(p);
            for y in [7.6, 10.0, 12.4, 14.8] {
                p.line(Ink, N, &[(5.6, y), (18.4, y)]);
            }
        }
        "m.scan_heavy" => {
            for (i, t) in [Ink, Soft, Ink, Soft, Ink].into_iter().enumerate() {
                let y = 3.4 + 3.7 * i as f32;
                p.slab(t, [3.0, y, 21.0, y + 2.5], 0.3);
            }
        }
        "slice_shift" | "kind.glitch" => {
            for (y, d) in [(3.4, 0.0), (7.9, 3.0), (12.4, -2.0), (16.9, 1.2)] {
                p.slab(if d == 0.0 { Soft } else { Ink }, [5.2 + d, y, 17.8 + d, y + 3.7], 0.5);
            }
        }
        "block_glitch" => {
            p.frame(Soft, N, [3.4, 3.4, 20.6, 20.6], 0.6);
            for (r, t) in [
                ([2.4, 6.0, 9.4, 9.0], Ink),
                ([11.0, 4.6, 18.0, 7.0], Soft),
                ([13.0, 9.6, 21.8, 13.0], Ink),
                ([5.0, 11.6, 11.0, 14.2], Soft),
                ([3.0, 16.4, 13.4, 18.8], Ink),
                ([15.4, 15.6, 19.0, 18.0], Ink),
            ] {
                p.slab(t, r, 0.2);
            }
        }
        "m.block_channels" => {
            for (r, t) in [([3.0, 4.0, 13.0, 9.0], CYAN), ([9.0, 9.6, 21.0, 14.4], Ink), ([4.6, 15.0, 15.6, 20.0], YELLOW)] {
                p.slab(t, r, 0.4);
            }
        }
        "bit_crush" => {
            p.wave(Soft, N, (3.0, 21.0), 12.0, 7.0, 1.0);
            p.line(
                Ink,
                W,
                &[
                    (3.0, 12.0),
                    (4.6, 12.0),
                    (4.6, 7.0),
                    (6.4, 7.0),
                    (6.4, 4.6),
                    (9.0, 4.6),
                    (9.0, 7.0),
                    (11.0, 7.0),
                    (11.0, 12.0),
                    (13.0, 12.0),
                    (13.0, 17.0),
                    (15.0, 17.0),
                    (15.0, 19.4),
                    (17.6, 19.4),
                    (17.6, 17.0),
                    (19.4, 17.0),
                    (19.4, 12.0),
                    (21.0, 12.0),
                ],
            );
        }
        "data_bend" => {
            p.fill(Ink, &[(4.6, 2.8), (13.6, 2.8), (18.4, 7.6), (18.4, 21.2), (4.6, 21.2)]);
            p.fill(Soft, &[(13.6, 2.8), (18.4, 7.6), (13.6, 7.6)]);
            p.fan(Back, (11.4, 13.0), &[(13.4, 8.4), (8.2, 14.2), (11.0, 14.2), (9.6, 19.0), (15.0, 12.4), (12.0, 12.4)]);
        }
        "m.xor_bend" => {
            p.disc(Ink, (9.0, 12.0), 6.2);
            p.disc(Ink, (15.0, 12.0), 6.2);
            let lens: Vec<P> = (0..=16)
                .map(|i| (-61.0 + 122.0 * i as f32 / 16.0f32).to_radians())
                .map(|a| (9.0 + 6.2 * a.cos(), 12.0 + 6.2 * a.sin()))
                .chain(
                    (0..=16)
                        .map(|i| (119.0 + 122.0 * i as f32 / 16.0f32).to_radians())
                        .map(|a| (15.0 + 6.2 * a.cos(), 12.0 + 6.2 * a.sin())),
                )
                .collect();
            p.fill(Back, &lens);
        }
        "m.rotate_bend" => {
            for (i, t) in [Ink, Soft, Ink, Faint].into_iter().enumerate() {
                let x = 3.4 + 4.4 * i as f32;
                p.slab(t, [x, 12.6, x + 3.8, 16.4], 0.5);
            }
            p.arc(Ink, W, (12.0, 11.4), (7.4, 6.4), 195.0, 335.0);
            p.arrow(Ink, W, (18.0, 7.0), (19.0, 9.6));
        }
        "jpeg_rot" => {
            picture(p, [3.0, 4.0, 21.0, 20.0]);
            hills(p, [4.0, 6.0, 20.0, 19.4]);
            for (x, y, t) in [
                (12.6, 5.4, Ink),
                (15.8, 5.4, Soft),
                (15.8, 8.6, Ink),
                (12.6, 8.6, Faint),
                (18.0, 11.6, Back),
                (14.8, 14.6, Back),
                (18.0, 17.0, Soft),
            ] {
                p.slab(t, [x, y, x + 3.0, y + 3.0], 0.0);
            }
        }
        "interlace" => {
            for i in 0..7 {
                let y = 4.6 + 2.45 * i as f32;
                let h = (8.4f32 * 8.4 - (y - 12.0) * (y - 12.0)).max(0.0).sqrt();
                let d = if i % 2 == 0 { -1.8 } else { 1.8 };
                p.line(if i % 2 == 0 { Ink } else { Soft }, W, &[(12.0 - h + d, y), (12.0 + h + d, y)]);
            }
        }
        "chroma_bleed" => {
            p.fan(CYAN, (15.0, 9.6), &[(8.0, 5.0), (21.0, 7.6), (21.0, 11.0), (8.0, 13.0)]);
            p.fan(YELLOW, (15.0, 15.0), &[(8.0, 11.0), (21.0, 13.6), (21.0, 16.8), (8.0, 19.0)]);
            p.disc(Ink, (8.6, 12.0), 6.0);
        }
        "tracking_noise" => {
            p.slab(Ink, [2.6, 5.4, 21.4, 18.8], 1.4);
            p.slab(Back, [5.4, 8.0, 18.6, 14.2], 0.8);
            p.ring(Ink, W, (8.8, 11.1), 1.7);
            p.ring(Ink, W, (15.2, 11.1), 1.7);
            p.line(Back, N, &[(6.4, 16.6), (17.6, 16.6)]);
        }
        "tile_slip" => {
            for r in 0..3 {
                for c in 0..3 {
                    let d = [0.0, 2.2, -1.2][r];
                    let (x, y) = (3.6 + 5.6 * c as f32 + d, 3.6 + 5.8 * r as f32);
                    p.slab(if (r + c) % 2 == 0 { Ink } else { Soft }, [x, y, x + 5.0, y + 5.0], 0.4);
                }
            }
        }
        "m.split_tiles" => {
            for (r, t) in [
                ([3.0, 3.0, 10.6, 10.6], Ink),
                ([13.0, 4.4, 20.6, 12.0], Soft),
                ([4.4, 13.0, 12.0, 20.6], Soft),
                ([14.0, 14.0, 21.4, 21.4], Ink),
            ] {
                p.slab(t, r, 0.5);
            }
        }
        "echo" => {
            for (x, t) in [(17.0, Faint), (14.2, Soft)] {
                p.ring(t, W, (x, 12.0), 5.4);
            }
            p.disc(Ink, (8.6, 12.0), 5.8);
        }
        "m.rainbow_trails" => {
            for (x, t) in [(17.6, VIOLET), (15.4, CYAN), (13.2, GREEN), (11.0, YELLOW)] {
                p.disc(t, (x, 12.0), 4.8);
            }
            p.disc(Ink, (8.0, 12.0), 5.2);
        }
        "tone_displace" => {
            for i in 0..6 {
                let h = [3.0, 7.4, 11.4, 9.0, 5.4, 2.6][i];
                let x = 3.8 + 3.0 * i as f32;
                p.slab(Soft, [x, 20.6 - h, x + 2.4, 20.6], 0.3);
                p.slab(Ink, [x, 17.6 - h, x + 2.4, 20.0 - h], 0.3);
            }
        }
        "m.color_drag" => {
            for (i, (t, x)) in [(CYAN, 17.0), (Ink, 21.0), (YELLOW, 15.0)].into_iter().enumerate() {
                let y = 5.0 + 5.4 * i as f32;
                p.fan(t, (6.0, y + 1.8), &[(3.0, y), (9.0, y), (x, y + 1.8), (9.0, y + 3.6), (3.0, y + 3.6)]);
            }
        }
        "interference" => {
            for r in [2.4, 5.0, 7.6] {
                p.ring(Ink, N, (8.8, 12.0), r);
                p.ring(Ink, N, (15.2, 12.0), r);
            }
        }

        // ----------------------------------------------------------------------------- Film
        "grain" => {
            p.frame(Ink, W, [3.0, 4.4, 21.0, 19.6], 1.6);
            for ((x, y), z) in specks(30, 11) {
                p.disc(if z > 0.4 { Ink } else { Soft }, (5.4 + 13.2 * x, 6.8 + 10.4 * y), 0.4 + 0.5 * z);
            }
        }
        "m.grain_coarse" => {
            for ((x, y), z) in specks(17, 5) {
                p.disc(if z > 0.35 { Ink } else { Soft }, (4.4 + 15.2 * x, 4.4 + 15.2 * y), 0.8 + 1.1 * z);
            }
        }
        "m.soft_grain" => {
            p.disc(Faint, (12.0, 12.0), 9.4);
            for ((x, y), z) in specks(18, 77) {
                let (a, r) = (x * std::f32::consts::TAU, 8.0 * y.sqrt());
                p.disc(Ink, (12.0 + r * a.cos(), 12.0 + r * a.sin()), 0.5 + 0.4 * z);
            }
        }
        "noise" => {
            for r in 0..7 {
                for c in 0..7 {
                    let z = specks(49, 31).nth(r * 7 + c).map_or(0.0, |s| s.1);
                    let t = if z > 0.66 {
                        Ink
                    } else if z > 0.4 {
                        Soft
                    } else if z > 0.2 {
                        Faint
                    } else {
                        continue;
                    };
                    let (x, y) = (3.0 + 2.6 * c as f32, 3.0 + 2.6 * r as f32);
                    p.slab(t, [x, y, x + 2.5, y + 2.5], 0.0);
                }
            }
        }
        "dust" => {
            p.curve(Ink, W, [(4.6, 15.6), (6.0, 4.0), (14.4, 4.6), (13.0, 11.0)]);
            p.curve(Ink, N, [(13.0, 19.4), (15.0, 15.0), (18.6, 18.0), (20.0, 13.6)]);
            for (c, r) in [((17.6, 6.0), 1.2), ((19.8, 9.4), 0.7), ((8.6, 18.6), 1.1), ((5.0, 19.6), 0.7), ((10.4, 13.6), 0.8)] {
                p.disc(Ink, c, r);
            }
        }
        "m.scratches" => {
            film(p, [2.8, 3.6, 21.2, 20.4]);
            p.line(Ink, N, &[(8.2, 7.4), (8.6, 16.6)]);
            p.line(Ink, N, &[(11.8, 7.4), (11.4, 14.0)]);
            p.line(Ink, N, &[(15.6, 9.0), (15.9, 16.6)]);
        }
        "date_stamp" => {
            p.slab(Ink, [3.6, 5.0, 20.4, 20.6], 1.6);
            p.slab(Back, [5.4, 9.6, 18.6, 18.8], 0.6);
            p.line(Ink, B, &[(8.0, 3.2), (8.0, 6.6)]);
            p.line(Ink, B, &[(16.0, 3.2), (16.0, 6.6)]);
            p.line(Ink, W, &[(8.4, 11.6), (11.0, 11.6), (11.0, 14.2), (8.4, 14.2), (8.4, 16.8), (11.0, 16.8)]);
            p.line(Ink, W, &[(13.2, 11.6), (15.8, 11.6), (14.4, 16.8)]);
        }
        "kind.film" => {
            film(p, [2.6, 4.0, 21.4, 20.0]);
            p.fill(Ink, &[(9.8, 8.8), (15.4, 12.0), (9.8, 15.2)]);
        }

        // ------------------------------------------------------------------------- Generate
        "color_fill" => {
            p.fill(Ink, &[(10.4, 3.6), (18.6, 11.8), (11.0, 19.4), (2.8, 11.2)]);
            p.fill(Tint(0), &[(10.6, 11.6), (16.6, 11.8), (11.0, 17.2), (5.4, 11.6)]);
            p.curve(Ink, W, [(7.6, 8.4), (3.4, 2.4), (9.6, 0.8), (11.6, 5.4)]);
            let d = p.drop((19.6, 18.0), 1.9);
            p.fan(Tint(0), (19.6, 17.6), &d);
            p.shut(Ink, 0.8, &d);
        }
        "gradient_fill" => {
            let (a, b) = (p.color(Tint(0)), p.color(Tint(1)));
            for i in 0..9 {
                let c = crate::theme::mix(a, b, i as f32 / 8.0);
                let y = 3.4 + 1.9 * i as f32;
                p.slab(Rgb(c.r(), c.g(), c.b()), [3.4, y, 20.6, (y + 2.0).min(20.6)], 0.0);
            }
            p.frame(Ink, W, [3.4, 3.4, 20.6, 20.6], 1.2);
        }
        "clouds" => {
            cloud(p, Soft, (15.4, 8.6), 0.62);
            cloud(p, Ink, (11.0, 15.4), 0.98);
        }
        "m.pigment" => {
            for (c, r, t) in [((8.6, 9.4), 5.4, Soft), ((15.6, 8.2), 4.0, Faint), ((14.8, 15.6), 5.2, Ink), ((6.6, 17.6), 2.6, Ink)] {
                p.disc(t, c, r);
            }
        }
        "stripes" => {
            // Slanted bands, cut to the square.
            for (i, k) in [0.0, 9.0, 18.0, 27.0].into_iter().enumerate() {
                let (a, b) = (k, k + 4.6);
                let cut = |s: f32| if s <= 18.0 { [(3.0 + s, 3.0), (3.0, 3.0 + s)] } else { [(21.0, s - 15.0), (s - 15.0, 21.0)] };
                let (p0, p1) = (cut(a), cut(b));
                let mut pts = vec![p0[0], p1[0], p1[1], p0[1]];
                if a < 18.0 && b > 18.0 {
                    pts = vec![p0[0], (21.0, 3.0), p1[0], p1[1], (3.0, 21.0), p0[1]];
                }
                p.fill(if i % 2 == 0 { Ink } else { Soft }, &pts);
            }
        }
        "m.blinds" => {
            for i in 0..5 {
                let y = 3.8 + 3.5 * i as f32;
                p.fill(Ink, &[(4.6, y), (21.0, y), (19.4, y + 2.4), (3.0, y + 2.4)]);
            }
        }
        "tracker" => {
            for (x, y, dx, dy) in [(3.2, 5.0, 1.0, 1.0), (17.0, 5.0, -1.0, 1.0), (3.2, 18.8, 1.0, -1.0), (17.0, 18.8, -1.0, -1.0)] {
                p.line(Ink, W, &[(x + 3.6 * dx, y), (x, y), (x, y + 3.6 * dy)]);
            }
            p.line(Ink, N, &[(10.1, 9.0), (10.1, 14.8)]);
            p.line(Ink, N, &[(7.2, 11.9), (13.0, 11.9)]);
            p.slab(Ink, [18.6, 4.2, 21.6, 6.0], 0.3);
            p.slab(Soft, [18.6, 7.4, 21.0, 8.8], 0.3);
        }
        "m.survey_overlay" => {
            p.shut(Soft, N, &[(5.0, 17.0), (9.0, 6.6), (18.6, 9.4), (15.6, 18.6)]);
            for c in [(5.0, 17.0), (9.0, 6.6), (18.6, 9.4), (15.6, 18.6)] {
                p.ring(Ink, W, c, 1.9);
            }
            p.line(Ink, N, &[(12.0, 10.6), (12.0, 14.6)]);
            p.line(Ink, N, &[(10.0, 12.6), (14.0, 12.6)]);
        }
        "particles" => {
            for (c, r) in [
                ((6.0, 18.6), 1.7),
                ((11.6, 15.4), 1.3),
                ((17.6, 18.0), 1.6),
                ((8.0, 10.6), 1.1),
                ((15.6, 10.4), 1.2),
                ((11.4, 6.2), 0.9),
                ((18.8, 5.0), 0.8),
                ((5.0, 5.0), 0.7),
            ] {
                p.disc(Ink, c, r);
            }
            for (x, y) in [(6.0, 14.6), (17.6, 13.6), (11.6, 11.0)] {
                p.line(Soft, N, &[(x, y), (x, y - 1.8)]);
            }
        }
        "night_sky" => {
            p.disc(Ink, (10.6, 13.0), 7.4);
            p.disc(Back, (14.0, 10.4), 6.4);
            p.star(Ink, (18.2, 6.0), 0.9, 3.0, 4);
            p.star(Ink, (19.6, 14.6), 0.6, 1.9, 4);
        }
        "aura" => {
            let tint = |i: usize| if p.tints.is_empty() { [PINK, YELLOW, CYAN, VIOLET][i % 4] } else { Tint(i) };
            for (i, (c, r)) in [((9.0, 9.0), 5.8), ((15.4, 9.4), 5.4), ((9.4, 15.4), 5.4), ((15.4, 15.4), 4.8)].into_iter().enumerate() {
                p.disc(tint(i), c, r);
            }
            p.ring(Ink, W, (12.0, 12.0), 10.0);
        }
        "kind.generate" => {
            p.star(Ink, (10.0, 13.6), 2.4, 8.6, 4);
            p.star(Ink, (18.6, 5.6), 1.0, 3.8, 4);
            p.disc(Soft, (18.8, 18.6), 1.6);
        }

        // ------------------------------------------------------------------ Genres and kinds
        "genre.signature" => {
            p.fan(Ink, (12.0, 15.0), &[(3.4, 7.0), (8.0, 11.4), (12.0, 4.4), (16.0, 11.4), (20.6, 7.0), (18.8, 17.4), (5.2, 17.4)]);
            p.slab(Ink, [5.2, 18.4, 18.8, 20.6], 0.5);
            for c in [(3.4, 6.4), (12.0, 3.8), (20.6, 6.4)] {
                p.disc(Ink, c, 1.4);
            }
        }
        "genre.film" => camera(p),
        "genre.cinematic" => {
            p.slab(Ink, [3.0, 10.0, 21.0, 20.4], 1.0);
            p.fill(Ink, &[(2.8, 6.8), (19.8, 2.8), (20.8, 6.6), (3.8, 10.4)]);
            for i in 0..3 {
                let x = 5.4 + 5.2 * i as f32;
                let y = 6.2 - 1.2 * i as f32;
                p.fill(Back, &[(x, y), (x + 2.2, y - 0.52), (x + 4.0, y + 2.9), (x + 1.8, y + 3.4)]);
            }
            p.fill(Back, &[(10.0, 12.4), (15.4, 15.2), (10.0, 18.0)]);
        }
        "genre.dreamy" => {
            p.disc(Ink, (12.6, 10.2), 7.4);
            p.disc(Back, (16.0, 7.6), 6.4);
            cloud(p, Back, (13.6, 17.4), 0.96);
            cloud(p, Ink, (13.6, 17.4), 0.8);
            p.star(Ink, (17.8, 6.4), 0.8, 3.0, 4);
        }
        "genre.fine-art" => {
            let pts: Vec<P> = (0..40)
                .map(|i| i as f32 * 9.0)
                .map(|a| (a, a.to_radians()))
                .map(|(d, a)| {
                    // A palette with a bite for the thumb.
                    let r = 9.4 - 3.4 * (-((d - 40.0) / 20.0).powi(2)).exp();
                    (12.0 + r * a.cos(), 12.0 + r * 0.9 * a.sin())
                })
                .collect();
            p.fan(Ink, (12.0, 12.0), &pts);
            for (c, t) in [((7.0, 12.4), RED), ((9.2, 7.8), YELLOW), ((14.0, 6.8), GREEN), ((17.6, 10.4), BLUE)] {
                p.disc(t, c, 1.6);
            }
        }
        "genre.poster" => {
            p.slab(Ink, [4.6, 2.8, 19.4, 21.2], 0.6);
            p.disc(Back, (12.0, 9.4), 4.2);
            p.slab(Back, [7.0, 15.4, 17.0, 17.0], 0.2);
            p.slab(Back, [7.0, 18.0, 13.6, 19.2], 0.2);
        }
        "genre.retro-digital" => {
            p.slab(Ink, [3.0, 3.6, 21.0, 17.0], 1.4);
            p.slab(Back, [5.2, 5.8, 18.8, 14.8], 0.8);
            p.slab(Ink, [8.0, 18.0, 16.0, 20.8], 0.6);
            for (x, y) in [(8.0, 8.0), (14.0, 8.0), (8.0, 11.0), (10.0, 11.0), (12.0, 11.0), (14.0, 11.0), (10.0, 9.4), (12.0, 9.4)] {
                p.slab(Ink, [x, y, x + 2.0, y + 1.7], 0.0);
            }
        }
        "genre.dark" => {
            p.fan(
                Ink,
                (12.0, 12.0),
                &[(2.6, 12.0), (7.0, 7.4), (12.0, 5.8), (17.0, 7.4), (21.4, 12.0), (17.0, 16.6), (12.0, 18.2), (7.0, 16.6)],
            );
            p.disc(Back, (12.0, 12.0), 4.6);
            p.fan(Ink, (12.0, 12.0), &[(12.0, 8.2), (13.3, 12.0), (12.0, 15.8), (10.7, 12.0)]);
            for (x, y) in [(5.6, 5.4), (12.0, 2.8), (18.4, 5.4)] {
                p.line(Ink, W, &[(x, y), (12.0 + (x - 12.0) * 0.82, y + 1.6)]);
            }
        }
        "genre.clean" => {
            p.slab(Ink, [3.4, 3.8, 20.6, 20.2], 0.8);
            p.slab(Back, [5.4, 6.0, 11.4, 18.0], 0.2);
            for y in [7.0, 10.0, 13.0, 16.0] {
                p.line(Back, N, &[(13.6, y), (if y == 16.0 { 16.0 } else { 18.4 }, y)]);
            }
        }
        // Several blocks together.
        "group" => {
            p.slab(Ink, [3.4, 12.6, 11.4, 20.6], 1.0);
            p.slab(Soft, [12.6, 12.6, 20.6, 20.6], 1.0);
            p.slab(Ink, [8.0, 3.4, 16.0, 11.4], 1.0);
        }
        _ => return false,
    }
    true
}

fn cloud(p: &mut Pen<'_>, t: Tone, (x, y): P, s: f32) {
    p.disc(t, (x - 5.0 * s, y), 3.6 * s);
    p.disc(t, (x - 0.6 * s, y - 3.0 * s), 5.0 * s);
    p.disc(t, (x + 5.0 * s, y - 0.4 * s), 4.0 * s);
    p.slab(t, [x - 5.2 * s, y - 0.4 * s, x + 5.2 * s, y + 3.6 * s], 1.0 * s);
}
