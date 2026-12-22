//! Painting and drawing: tools that rebuild a photograph the way a hand would make it. Smooth paint
//! that hugs every form, ink lines that flow along contours, brush strokes laid one over another
//! with real paint relief, and watercolour washes that pool, bleed and granulate.
//!
//! They share one idea: a field of directions running along the forms of the picture
//! ([`Forms`]), found from how its colours change from place to place. Everything is laid out in
//! absolute canvas coordinates and reads its input only within the declared reach.

use super::graphic::{plane_at, smooth_luma};
use super::map_xy;
use crate::color::{luma, mix, oklab_to_rgb, rgb_to_oklab, smoothstep};
use crate::fast;
use crate::image::{Ctx, Image};
use crate::noise;
use crate::{blur, par};
use neodag::Params;

fn rgb(c: [f32; 4]) -> [f32; 3] {
    [c[0], c[1], c[2]]
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

fn out(c: [f32; 3], alpha: f32) -> [f32; 4] {
    [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), alpha]
}

// ---------------------------------------------------------------- Forms

/// Which way the forms of a picture run at every pixel: a unit vector along the nearest edge, and
/// how decided that direction is (0 where the picture is flat or evenly rough, 1 along a clean edge).
struct Forms {
    w: usize,
    h: usize,
    dir: Vec<[f32; 3]>,
}

impl Forms {
    /// From the smoothed structure tensor of the colours. `smooth` (buffer pixels) sets how broad the
    /// forms are; `calm` is the direction (radians) taken where the picture is flat.
    fn of(img: &Image, smooth: f32, calm: f32) -> Self {
        let (w, h) = (img.width, img.height);
        let mut tensor = par::build(w, h, [0.0f32; 4], |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let (xi, yi) = (x as isize, y as isize);
                let (l, r) = (img.at(xi - 1, yi), img.at(xi + 1, yi));
                let (u, d) = (img.at(xi, yi - 1), img.at(xi, yi + 1));
                let (tl, tr) = (img.at(xi - 1, yi - 1), img.at(xi + 1, yi - 1));
                let (bl, br) = (img.at(xi - 1, yi + 1), img.at(xi + 1, yi + 1));
                let mut t = [0.0f32; 4];
                for k in 0..3 {
                    let gx = (tr[k] + 2.0 * r[k] + br[k] - tl[k] - 2.0 * l[k] - bl[k]) * 0.25;
                    let gy = (bl[k] + 2.0 * d[k] + br[k] - tl[k] - 2.0 * u[k] - tr[k]) * 0.25;
                    t[0] += gx * gx;
                    t[1] += gx * gy;
                    t[2] += gy * gy;
                }
                *o = t;
            }
        });
        blur::blur_rgba(&mut tensor, w, h, smooth, smooth);
        // The tensor doubles angles, so the calm direction joins it as a faint tensor of its own.
        let (sc, cc) = (2.0 * calm).sin_cos();
        let faint = 6e-5f32;
        let dir = par::build(w, h, [0.0f32; 3], |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let t = tensor[y * w + x];
                let (dx, dy) = (t[2] - t[0] + cc * faint, -2.0 * t[1] + sc * faint);
                let m = (dx * dx + dy * dy).sqrt();
                let angle = 0.5 * dy.atan2(dx);
                let (s, c) = angle.sin_cos();
                *o = [c, s, (m / (t[0] + t[2] + faint * 1.5)).clamp(0.0, 1.0)];
            }
        });
        Self { w, h, dir }
    }

    /// The direction at buffer coordinates (nearest pixel, clamped to the edge).
    #[inline]
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let ix = (x.floor().max(0.0) as usize).min(self.w - 1);
        let iy = (y.floor().max(0.0) as usize).min(self.h - 1);
        self.dir[iy * self.w + ix]
    }

    /// The direction at `(x, y)`, turned to carry on from `(px, py)` (directions have no sign).
    #[inline]
    fn onward(&self, x: f32, y: f32, px: f32, py: f32) -> (f32, f32) {
        let d = self.at(x, y);
        if d[0] * px + d[1] * py < 0.0 { (-d[0], -d[1]) } else { (d[0], d[1]) }
    }
}

// ---------------------------------------------------------------- Smooth paint

/// Paint that hugs the forms: every pixel takes the calmest of eight wedges of an ellipse stretched
/// along the nearest edge, so texture melts into clean dabs while contours turn crisp and flowing.
pub fn smooth_paint(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let radius = ctx.px(p.num("radius")).max(1.0);
    let follow = ctx.px(p.num("follow")).max(0.6);
    let crisp = p.f("crisp").clamp(0.0, 1.0);
    let passes = p.int("passes").clamp(1, 4);
    if img.width < 3 || img.height < 3 {
        return img.clone();
    }
    let mut cur = img.clone();
    for _ in 0..passes {
        cur = wedge_pass(&cur, radius, follow, 2.0 + 10.0 * crisp);
    }
    cur.fp = img.fp;
    cur
}

fn wedge_pass(img: &Image, radius: f32, follow: f32, power: f32) -> Image {
    let forms = Forms::of(img, follow, 0.8);
    // Large radii read every second or third pixel: the wedges only need averages.
    let stride = ((radius / 5.0).round() as i32).max(1);
    map_xy(img, |x, y, c| {
        let [tx, ty, a] = forms.dir[y * forms.w + x];
        // An ellipse as long as twice the radius along clean edges, a circle where there are none.
        let (long, short) = (radius * (1.0 + a), radius / (1.0 + a));
        let hx = ((long * tx).powi(2) + (short * ty).powi(2)).sqrt();
        let hy = ((long * ty).powi(2) + (short * tx).powi(2)).sqrt();
        let (nx, ny) = ((hx / stride as f32) as i32, (hy / stride as f32) as i32);
        // Sums per wedge: red, green, blue, weight, and the square for the spread.
        let mut sums = [[0.0f32; 8]; 5];
        // How softly neighbouring wedges overlap, near the centre and further out.
        const NEAR: f32 = 0.33;
        const SPREAD: f32 = 0.58;
        for j in -ny..=ny {
            for i in -nx..=nx {
                let (dx, dy) = ((i * stride) as f32, (j * stride) as f32);
                let u = (dx * tx + dy * ty) / long;
                let v = (-dx * ty + dy * tx) / short;
                let r2 = u * u + v * v;
                if r2 > 1.0 {
                    continue;
                }
                let q = img.at(x as isize + dx as isize, y as isize + dy as isize);
                let q2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2];
                let s = std::f32::consts::FRAC_1_SQRT_2;
                let (d1, d2) = (s * (u - v), s * (u + v));
                let along = [v, d2, -u, -d1, -v, -d2, u, d1];
                let (a0, a1, a2, a3) = (u * u, d1 * d1, v * v, d2 * d2);
                let across = [a0, a1, a2, a3, a0, a1, a2, a3];
                let mut w = [0.0f32; 8];
                let mut sum = 1e-6f32;
                for k in 0..8 {
                    let t = (along[k] + NEAR - SPREAD * across[k]).max(0.0);
                    w[k] = t * t;
                    sum += w[k];
                }
                let g = fast::exp(-2.5 * r2) / sum;
                let [sr, sg, sb, sn, sq] = &mut sums;
                for k in 0..8 {
                    let wk = w[k] * g;
                    sr[k] += q[0] * wk;
                    sg[k] += q[1] * wk;
                    sb[k] += q[2] * wk;
                    sn[k] += wk;
                    sq[k] += q2 * wk;
                }
            }
        }
        let mut acc = [0.0f32; 3];
        let mut total = 0.0f32;
        for k in 0..8 {
            let n = sums[3][k];
            if n <= 1e-6 {
                continue;
            }
            let m = [sums[0][k] / n, sums[1][k] / n, sums[2][k] / n];
            let var = (sums[4][k] / n - (m[0] * m[0] + m[1] * m[1] + m[2] * m[2])).max(0.0);
            // The calmer a wedge, the more it counts.
            let wgt = 1.0 / (1.0 + fast::pow(255.0 * var.sqrt() * 0.35, power));
            total += wgt;
            for i in 0..3 {
                acc[i] += m[i] * wgt;
            }
        }
        if total <= 1e-20 { c } else { out([acc[0] / total, acc[1] / total, acc[2] / total], c[3]) }
    })
}

// ---------------------------------------------------------------- Line art

/// Ink drawing: smooth, tapering lines along the contours and solid blacks in the shadows, from the
/// difference between two softened copies of the picture measured across each form and drawn out
/// along it.
pub fn line_art(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w < 3 || h < 3 {
        return img.clone();
    }
    let width = ctx.px(p.num("width")).max(0.45);
    let flow = ctx.px(p.num("flow")).max(0.0);
    let detail = p.f("detail").clamp(0.0, 1.0);
    let blacks = p.f("blacks").clamp(0.0, 1.0);
    let soft = p.f("softness").clamp(0.0, 1.0);
    let even = p.f("even").clamp(0.0, 1.0);
    let (ink, paper) = (p.color("ink"), p.color("paper"));
    let on = p.text("on").to_owned();
    let mut l = smooth_luma(img, width * 0.35);
    if even > 0.0 {
        // Evens the light, so a face in shadow is drawn as fully as one in the sun.
        let mut broad = l.clone();
        blur::blur_plane(&mut broad, w, h, ctx.px(60.0).max(2.0));
        for (v, b) in l.iter_mut().zip(&broad) {
            let lit = (*v + 0.02) / (*b + 0.02) * 0.62;
            *v = mix(*v, lit.min(1.4), even);
        }
    }
    let forms = Forms::of(img, width * 2.2, 0.0);
    // Across the forms: a sharpened difference of Gaussians, positive on the light side of an edge.
    let (s1, s2) = (width, width * 1.6);
    let reach = (s2 * 2.4).ceil().max(1.0);
    let steps = (reach.min(24.0)) as i32;
    let step = reach / steps as f32;
    let g = |d: f32, s: f32| fast::exp(-0.5 * d * d / (s * s));
    let taps: Vec<(f32, f32, f32)> = (-steps..=steps).map(|i| i as f32 * step).map(|d| (d, g(d, s1), g(d, s2))).collect();
    let (n1, n2) = (taps.iter().map(|t| t.1).sum::<f32>(), taps.iter().map(|t| t.2).sum::<f32>());
    let sharpen = 6.0 + 34.0 * detail;
    let across = par::build(w, h, 0.0f32, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let [tx, ty, _] = forms.dir[y * w + x];
            let (mut a, mut b) = (0.0f32, 0.0f32);
            for (d, g1, g2) in &taps {
                let v = plane_at(&l, w, h, x as f32 - ty * d, y as f32 + tx * d);
                a += v * g1;
                b += v * g2;
            }
            let (a, b) = (a / n1, b / n2);
            *o = a + sharpen * (a - b);
        }
    });
    // Along the forms: joins broken pieces into long clean lines.
    let along = if flow < 0.5 {
        across
    } else {
        let n = (flow * 2.0).ceil().clamp(2.0, 40.0) as i32;
        let step = flow * 2.0 / n as f32;
        par::build(w, h, 0.0f32, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                let mut acc = across[y * w + x];
                let mut sum = 1.0f32;
                for sign in [1.0f32, -1.0] {
                    let d = forms.dir[y * w + x];
                    let (mut vx, mut vy) = (d[0] * sign, d[1] * sign);
                    let (mut px, mut py) = (x as f32, y as f32);
                    for i in 1..=n {
                        px += vx * step;
                        py += vy * step;
                        let g = fast::exp(-0.5 * (i as f32 * step / flow).powi(2) * 2.0);
                        acc += plane_at(&across, w, h, px, py) * g;
                        sum += g;
                        (vx, vy) = forms.onward(px + 0.5, py + 0.5, vx, vy);
                    }
                }
                *o = acc / sum;
            }
        })
    };
    // Tones above the cut are paper; below it they fall to ink, at once or gently.
    let cut = 0.04 + 0.62 * blacks;
    let slope = mix(26.0, 2.2, soft.sqrt());
    map_xy(img, |x, y, c| {
        let v = along[y * w + x];
        let light = if v >= cut { 1.0 } else { (1.0 + (slope * (v - cut)).tanh()).clamp(0.0, 1.0) };
        let base = match on.as_str() {
            "picture" => rgb(c),
            _ => paper,
        };
        out(mix3(ink, base, light), c[3])
    })
}

// ---------------------------------------------------------------- Brushwork

/// What the strokes are made of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Medium {
    Oil,
    Knife,
    Gouache,
    Pastel,
    Pencil,
    Thread,
}

impl Medium {
    fn of(name: &str) -> Self {
        match name {
            "knife" => Medium::Knife,
            "gouache" => Medium::Gouache,
            "pastel" => Medium::Pastel,
            "pencil" => Medium::Pencil,
            "thread" => Medium::Thread,
            _ => Medium::Oil,
        }
    }

    /// Whether the ground shows between strokes (dry media on paper, thread on cloth).
    fn on_paper(self) -> bool {
        matches!(self, Medium::Pastel | Medium::Pencil | Medium::Thread)
    }
}

/// One stroke: a path through the picture and the paint it carries.
struct Stroke {
    /// Path points in buffer coordinates.
    path: Vec<[f32; 2]>,
    /// Length along the path up to each point.
    run: Vec<f32>,
    half: f32,
    colour: [f32; 3],
    /// The colours picked up by the two edges of the brush.
    edges: [[f32; 3]; 2],
    id: u64,
    y0: f32,
    y1: f32,
}

/// Paints the picture stroke by stroke: broad strokes first, finer ones only where there is
/// detail, each following the forms, carrying the colour it was loaded with, and leaving bristle
/// marks and ridges that catch the light.
pub fn brushwork(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w < 4 || h < 4 {
        return img.clone();
    }
    let medium = Medium::of(p.text("medium"));
    let size = ctx.px(p.num("size")).max(1.6);
    let layers = p.int("layers").clamp(1, 5) as i32;
    let length = p.f("length").clamp(1.0, 20.0);
    let detail = p.f("detail").clamp(0.0, 1.0);
    let variation = p.f("variation").clamp(0.0, 1.0);
    let relief = p.f("relief").clamp(0.0, 1.0);
    let bare = p.f("bare").clamp(0.0, 1.0);
    // How hard dry media are pressed into the paper's tooth, around the usual hand.
    let push = 1.0 + 1.4 * (p.f("pressure").clamp(0.0, 1.0) - 0.5);
    let ground = p.color("ground");
    let follow = ctx.px(p.num("follow")).max(0.8);
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let calm = p.f("angle").to_radians();
    let forms = Forms::of(img, follow, calm);
    let l = smooth_luma(img, ctx.px(1.0).max(0.5));

    // The ground: a soft underpainting, or bare paper or cloth.
    let mut canvas: Vec<[f32; 4]> = if medium.on_paper() {
        // Dry media start on the bare sheet, pencil over a faint first pass of colour.
        let first = if medium == Medium::Pencil { 0.42 } else { 0.0 };
        img.data.iter().map(|c| [0, 1, 2].map(|k| ground[k] * mix(1.0, c[k], first))).map(|c| [c[0], c[1], c[2], 0.0]).collect()
    } else {
        let under = blur::gaussian(img, size * 0.8);
        under.data.iter().map(|c| [c[0], c[1], c[2], 0.0]).collect()
    };

    for layer in 0..layers {
        let width = size * 0.5f32.powi(layer);
        if width < 1.2 && layer > 0 {
            break;
        }
        let strokes = lay_strokes(img, &l, &forms, ctx, &StrokePlan { medium, width, layer, length, detail, variation, bare, seed, calm });
        paint_strokes(&mut canvas, w, h, &strokes, Touch { medium, push }, ctx, seed);
    }

    // Light rakes across the paint from the top left.
    let depth = match medium {
        Medium::Oil => 1.0,
        Medium::Knife => 1.25,
        Medium::Gouache => 0.25,
        Medium::Pastel | Medium::Pencil => 0.0,
        Medium::Thread => 0.0,
    } * relief;
    let height = |x: isize, y: isize| {
        let xi = x.clamp(0, w as isize - 1) as usize;
        let yi = y.clamp(0, h as isize - 1) as usize;
        canvas[yi * w + xi][3]
    };
    let unit = ctx.px(1.6).max(1.0);
    let step = unit.round().max(1.0) as isize;
    map_xy(img, |x, y, c| {
        let q = canvas[y * w + x];
        let mut o = rgb(q);
        if depth > 0.0 {
            let (xi, yi) = (x as isize, y as isize);
            let gx = height(xi + step, yi) - height(xi - step, yi);
            let gy = height(xi, yi + step) - height(xi, yi - step);
            let lit = -(gx * 0.62 + gy * 0.78);
            let shade = 1.0 + depth * 0.55 * lit.clamp(-1.0, 1.0);
            let shine = depth * 0.30 * smoothstep(0.28, 0.95, lit) * (0.35 + 0.65 * luma(q));
            for v in &mut o {
                *v = *v * shade + shine;
            }
        }
        out(o, c[3])
    })
}

/// What marks the sheet, and how hard it is pressed.
#[derive(Clone, Copy)]
struct Touch {
    medium: Medium,
    push: f32,
}

struct StrokePlan {
    medium: Medium,
    width: f32,
    layer: i32,
    length: f32,
    detail: f32,
    variation: f32,
    bare: f32,
    seed: u64,
    calm: f32,
}

/// Decides every stroke of one layer: where it starts, how it runs and what colour it carries.
fn lay_strokes(img: &Image, l: &[f32], forms: &Forms, ctx: &Ctx, plan: &StrokePlan) -> Vec<Stroke> {
    let (w, h) = (img.width, img.height);
    let width = plan.width;
    // Dry media and thread sit closer together than wet paint.
    let pitch = match plan.medium {
        Medium::Oil | Medium::Gouache => width * 0.62,
        Medium::Knife => width * 0.8,
        Medium::Pastel => width * 0.7,
        Medium::Pencil => width * 0.92,
        Medium::Thread => width * 0.95,
    }
    .max(1.0);
    // The brush loads the average colour under it.
    let load = blur::gaussian(img, (width * 0.28).max(0.5));
    // How much the picture changes under a brush of this width.
    let mut busy = par::build(w, h, 0.0f32, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let at = |x: usize, y: usize| l[y * w + x];
            let gx = at((x + 1).min(w - 1), y) - at(x.saturating_sub(1), y);
            let gy = at(x, (y + 1).min(h - 1)) - at(x, y.saturating_sub(1));
            *o = (gx * gx + gy * gy).sqrt() * 0.5;
        }
    });
    blur::blur_plane(&mut busy, w, h, (width * 0.6).max(0.6));
    let need = 0.16 * (1.15 - plan.detail);
    let max_run = width * plan.length;
    let margin = max_run * 0.6 + width;
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let gx0 = ((ox - margin) / pitch).floor() as i64;
    let gx1 = ((ox + w as f32 + margin) / pitch).ceil() as i64;
    let gy0 = ((oy - margin) / pitch).floor() as i64;
    let gy1 = ((oy + h as f32 + margin) / pitch).ceil() as i64;
    let salt = plan.seed ^ (plan.layer as u64 + 1).wrapping_mul(0x51ed_270b);
    let mut strokes = Vec::new();
    for gy in gy0..=gy1 {
        for gx in gx0..=gx1 {
            let r = |s: u64| noise::rand(gx, gy, salt, s);
            let sx = (gx as f32 + r(1)) * pitch - ox;
            let sy = (gy as f32 + r(2)) * pitch - oy;
            // Strokes start on the canvas; those starting past this band's margin cannot reach it.
            let (ax, ay) = (sx + ox, sy + oy);
            if ax < -width || ay < -width || ax > ctx.canvas[0] as f32 + width || ay > ctx.canvas[1] as f32 + width {
                continue;
            }
            if plan.layer > 0 && plane_at(&busy, w, h, sx, sy) * width < need {
                continue;
            }
            let here = load.sample(sx, sy);
            if plan.bare > 0.0 {
                // Light areas keep their paper.
                let keep = smoothstep(1.0 - 0.55 * plan.bare, 1.02, luma(here));
                if r(3) < keep {
                    continue;
                }
            }
            let mut lab = rgb_to_oklab(here);
            let v = plan.variation;
            lab[0] += (r(4) - 0.5) * 0.16 * v;
            lab[1] = lab[1] * (1.0 + 0.35 * v) + (r(5) - 0.5) * 0.07 * v;
            lab[2] = lab[2] * (1.0 + 0.35 * v) + (r(6) - 0.5) * 0.07 * v;
            let colour = rgb(oklab_to_rgb([lab[0].clamp(0.0, 1.0), lab[1], lab[2]], 1.0));
            let run = max_run * (0.55 + 0.6 * r(7));
            let Some(stroke) = trace(&load, forms, plan, [sx, sy], rgb(here), run, r(8)) else { continue };
            let half = 0.5 * width * (0.75 + 0.5 * r(9));
            let d = forms.at(sx, sy);
            let side = |s: f32| {
                let q = load.sample(sx - d[1] * half * s, sy + d[0] * half * s);
                mix3(rgb(q), colour, 0.35)
            };
            let (path, runs) = stroke;
            let (mut y0, mut y1) = (f32::MAX, f32::MIN);
            for q in &path {
                y0 = y0.min(q[1]);
                y1 = y1.max(q[1]);
            }
            let id = noise::hash3(gx, gy, salt, 11);
            strokes.push(Stroke {
                path,
                run: runs,
                half,
                colour,
                edges: [side(-1.0), side(1.0)],
                id,
                y0: y0 - half * 1.8 - 1.0,
                y1: y1 + half * 1.8 + 1.0,
            });
        }
    }
    // A painter's order that depends only on each stroke, not on which band is being painted.
    strokes.sort_unstable_by_key(|s| s.id);
    strokes
}

/// The path of a stroke through `start`: both ways along the forms, until its length runs out or the
/// picture no longer matches the colour on the brush.
#[allow(clippy::type_complexity)]
fn trace(
    load: &Image,
    forms: &Forms,
    plan: &StrokePlan,
    start: [f32; 2],
    colour: [f32; 3],
    run: f32,
    chance: f32,
) -> Option<(Vec<[f32; 2]>, Vec<f32>)> {
    let step = (plan.width * 0.5).max(1.0);
    let tolerance = if plan.medium == Medium::Thread { 0.10 } else { 0.16 };
    let straight = matches!(plan.medium, Medium::Knife | Medium::Pencil);
    let d0 = forms.at(start[0], start[1]);
    let (mut dx0, mut dy0) = (d0[0], d0[1]);
    if plan.medium == Medium::Pencil {
        // Hatching keeps the hand's own slant and only leans towards the forms.
        let (s, c) = plan.calm.sin_cos();
        let sign = if c * dx0 + s * dy0 < 0.0 { -1.0 } else { 1.0 };
        let lean = 0.35 * d0[2];
        let (x, y) = (mix(c, dx0 * sign, lean), mix(s, dy0 * sign, lean));
        let n = (x * x + y * y).sqrt().max(1e-4);
        (dx0, dy0) = (x / n, y / n);
    } else if plan.medium == Medium::Knife {
        let turn = (chance - 0.5) * 0.9;
        let (s, c) = turn.sin_cos();
        (dx0, dy0) = (dx0 * c - dy0 * s, dx0 * s + dy0 * c);
    }
    let mut halves: [Vec<[f32; 2]>; 2] = [Vec::new(), Vec::new()];
    for (side, points) in halves.iter_mut().enumerate() {
        let sign = if side == 0 { 1.0 } else { -1.0 };
        let (mut vx, mut vy) = (dx0 * sign, dy0 * sign);
        let (mut x, mut y) = (start[0], start[1]);
        let mut left = run * 0.5;
        while left > 0.0 {
            x += vx * step;
            y += vy * step;
            left -= step;
            let q = load.sample(x, y);
            let diff = (q[0] - colour[0]).abs().max((q[1] - colour[1]).abs()).max((q[2] - colour[2]).abs());
            if diff > tolerance {
                break;
            }
            points.push([x, y]);
            if !straight {
                let (nx, ny) = forms.onward(x, y, vx, vy);
                // Strokes bend, they do not kink.
                let (bx, by) = (vx * 0.45 + nx * 0.55, vy * 0.45 + ny * 0.55);
                let n = (bx * bx + by * by).sqrt().max(1e-4);
                (vx, vy) = (bx / n, by / n);
            }
        }
    }
    let [ahead, behind] = halves;
    let mut path: Vec<[f32; 2]> = behind.into_iter().rev().collect();
    path.push(start);
    path.extend(ahead);
    if path.len() < 2 {
        // A dab: one short touch of the brush.
        path = vec![[start[0] - dx0 * step * 0.6, start[1] - dy0 * step * 0.6], [start[0] + dx0 * step * 0.6, start[1] + dy0 * step * 0.6]];
    }
    let mut runs = Vec::with_capacity(path.len());
    let mut total = 0.0f32;
    for (i, q) in path.iter().enumerate() {
        if i > 0 {
            let a = path[i - 1];
            total += ((q[0] - a[0]).powi(2) + (q[1] - a[1]).powi(2)).sqrt();
        }
        runs.push(total);
    }
    (total > 0.0).then_some((path, runs))
}

/// Lays strokes over the canvas (colour and paint height), in order, a few rows at a time.
fn paint_strokes(canvas: &mut [[f32; 4]], w: usize, h: usize, strokes: &[Stroke], touch: Touch, ctx: &Ctx, seed: u64) {
    const ROWS: usize = 48;
    let bands = h.div_ceil(ROWS);
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); bands];
    for (i, s) in strokes.iter().enumerate() {
        if s.y1 < 0.0 || s.y0 > h as f32 {
            continue;
        }
        let b0 = (s.y0.max(0.0) as usize / ROWS).min(bands - 1);
        let b1 = (s.y1.max(0.0) as usize / ROWS).min(bands - 1);
        for bucket in &mut buckets[b0..=b1] {
            bucket.push(i as u32);
        }
    }
    par::rows(canvas, w * ROWS, |band, rows| {
        let top = band * ROWS;
        let count = rows.len() / w;
        let mut near: Vec<[f32; 3]> = Vec::new();
        for &i in &buckets[band] {
            stroke_rows(rows, w, top, count, &strokes[i as usize], touch, ctx, seed, &mut near);
        }
    });
}

/// Paints the part of one stroke that falls on the rows `top..top + count`.
#[allow(clippy::too_many_arguments)]
fn stroke_rows(
    rows: &mut [[f32; 4]],
    w: usize,
    top: usize,
    count: usize,
    s: &Stroke,
    Touch { medium, push }: Touch,
    ctx: &Ctx,
    seed: u64,
    near: &mut Vec<[f32; 3]>,
) {
    let pad = s.half * if medium == Medium::Thread { 1.7 } else { 1.15 } + 1.0;
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for q in &s.path {
        x0 = x0.min(q[0]);
        x1 = x1.max(q[0]);
        y0 = y0.min(q[1]);
        y1 = y1.max(q[1]);
    }
    let bx0 = (x0 - pad).floor().max(0.0) as usize;
    let bx1 = ((x1 + pad).ceil().max(0.0) as usize).min(w);
    let by0 = ((y0 - pad).floor().max(0.0) as usize).max(top);
    let by1 = ((y1 + pad).ceil().max(0.0) as usize).min(top + count);
    if bx0 >= bx1 || by0 >= by1 {
        return;
    }
    let (bw, bh) = (bx1 - bx0, by1 - by0);
    near.clear();
    near.resize(bw * bh, [f32::MAX, 0.0, 0.0]);
    // Each pixel's nearest point on the path: distance squared, signed distance, length along.
    let last = s.path.len() - 2;
    for (i, pair) in s.path.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let (ux, uy) = (dx / len, dy / len);
        let sx0 = ((a[0].min(b[0]) - pad).floor().max(bx0 as f32)) as usize;
        let sx1 = ((a[0].max(b[0]) + pad).ceil().max(0.0) as usize).min(bx1);
        let sy0 = ((a[1].min(b[1]) - pad).floor().max(by0 as f32)) as usize;
        let sy1 = ((a[1].max(b[1]) + pad).ceil().max(0.0) as usize).min(by1);
        for y in sy0..sy1 {
            for x in sx0..sx1 {
                let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                let t = px * ux + py * uy;
                let across = -px * uy + py * ux;
                // Beyond the ends the stroke carries on straight for the round of the brush.
                let over = if t < 0.0 && i > 0 {
                    t
                } else if t > len && i < last {
                    t - len
                } else {
                    0.0
                };
                let d2 = across * across + over * over;
                let o = &mut near[(y - by0) * bw + (x - bx0)];
                if d2 < o[0] {
                    *o = [d2, across, s.run[i] + t];
                }
            }
        }
    }
    let total = s.run.last().copied().unwrap_or(1.0).max(1e-3);
    let own = s.id;
    let r = |k: u64| noise::unit(noise::mix64(own ^ k.wrapping_mul(0x9e37_79b9)));
    let bristles = (s.half / ctx.px(1.15).max(0.4)).clamp(2.0, 16.0);
    let lane = f64::from(r(1)) * 997.0;
    let hair = noise::ValueNoise::new(own);
    let tooth = noise::ValueNoise::new(seed ^ 0x7007);
    let grain = f64::from(ctx.px(1.5).max(0.8));
    let load = 0.75 + 0.5 * r(2);
    let (dir_x, dir_y) = {
        let (a, b) = (s.path[0], s.path[s.path.len() - 1]);
        let n = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-3);
        ((b[0] - a[0]) / n, (b[1] - a[1]) / n)
    };
    let sheen = 0.78 + 0.40 * (dir_x * 0.35 + dir_y * 0.94).abs().powi(2);
    for y in by0..by1 {
        for x in bx0..bx1 {
            let [d2, across, along] = near[(y - by0) * bw + (x - bx0)];
            if d2 == f32::MAX {
                continue;
            }
            let o = &mut rows[(y - top) * w + x];
            let u = along / total;
            let v = across / s.half;
            // Distance past either end, in brush widths.
            let past = (-along).max(along - total).max(0.0) / s.half;
            let (ax, ay) = (ctx.ax(x) as f64, ctx.ay(y) as f64);
            let edge = s.half.max(0.5);
            match medium {
                Medium::Thread => {
                    let r2 = v * v + past * past;
                    if r2 > 1.0 {
                        // The thread's shadow on what lies below.
                        let dark = 0.22 * (1.0 - smoothstep(1.0, 2.4, r2));
                        for v in o.iter_mut().take(3) {
                            *v *= 1.0 - dark;
                        }
                        continue;
                    }
                    let cover = ((1.0 - r2.sqrt()) * edge + 0.5).clamp(0.0, 1.0);
                    let round = (1.0 - v * v).max(0.0).sqrt();
                    let twist = 0.88 + 0.12 * fast::sin_turns(along / (s.half * 2.6) + v * 0.45);
                    let shade = (0.50 + 0.66 * round) * twist * sheen;
                    for k in 0..3 {
                        o[k] = mix(o[k], (s.colour[k] * shade).min(1.0), cover);
                    }
                }
                Medium::Pastel | Medium::Pencil => {
                    let r2 = v * v + past * past;
                    if r2 > 1.0 {
                        continue;
                    }
                    let t = 0.5 + 0.5 * tooth.value2(ax / grain, ay / grain);
                    let t2 = 0.5 + 0.5 * tooth.value2(ax / (grain * 2.7) + 31.0, ay / (grain * 2.7));
                    let ends = smoothstep(0.0, 0.18, u.min(1.0 - u) + 0.05);
                    let press = if medium == Medium::Pastel {
                        (1.0 - 0.55 * r2) * load * (0.7 + 0.3 * ends)
                    } else {
                        (1.0 - 0.8 * r2) * load * 0.8 * ends
                    };
                    let paper = 0.62 * t + 0.38 * t2;
                    let (rough, give, strength) = if medium == Medium::Pastel {
                        (paper, 0.16, 0.9)
                    } else {
                        // A point leaves fine parallel streaks, its own on every stroke.
                        let streak = 0.5 + 0.5 * hair.value2(f64::from(across) / (grain * 0.75) + lane, f64::from(along) / (grain * 9.0));
                        (0.30 * paper + 0.70 * streak, 0.26, 0.78)
                    };
                    let cover = smoothstep(rough - give, rough + give, press * push * 0.86);
                    for k in 0..3 {
                        let laid = if medium == Medium::Pencil {
                            // Pencil glazes: it darkens what is under it.
                            o[k] * mix(1.0, s.colour[k], 0.55) * 0.45 + s.colour[k] * 0.55
                        } else {
                            s.colour[k]
                        };
                        o[k] = mix(o[k], laid, cover * strength);
                    }
                }
                Medium::Gouache => {
                    let wob = 0.10 * hair.value2(f64::from(along / (s.half * 0.9)), 3.0 + f64::from(v.signum()));
                    let r = (v.abs() + wob).max(0.0);
                    let body = (r * r + past * past).sqrt();
                    if body > 1.0 {
                        continue;
                    }
                    let cover = ((1.0 - body) * edge + 0.3).clamp(0.0, 1.0);
                    let streak = hair.value2(f64::from(v * bristles * 0.5) + lane, f64::from(along / (s.half * 7.0)));
                    let dry = smoothstep(0.72, 1.0, u) * 0.6;
                    let a = cover * (1.0 - dry * smoothstep(0.0, 0.5, streak));
                    let tone = 1.0 + 0.035 * streak;
                    for k in 0..3 {
                        o[k] = mix(o[k], s.colour[k] * tone, a);
                    }
                    o[3] = mix(o[3], 0.5 + 0.2 * streak, a);
                }
                Medium::Oil | Medium::Knife => {
                    let square = medium == Medium::Knife;
                    let body = if square { v.abs().max(past * 2.2) } else { (v * v + past * past).sqrt() };
                    if body > 1.0 {
                        continue;
                    }
                    let fine = hair.value2(f64::from(v * bristles) + lane, f64::from(along / (s.half * 9.0)));
                    let broad = hair.value2(f64::from(v * bristles * 0.35) + lane * 1.7, f64::from(along / (s.half * 14.0)) + 9.0);
                    let hairs = 0.5 + 0.32 * fine + 0.24 * broad;
                    let cover = ((1.0 - body) * edge + 0.25).clamp(0.0, 1.0);
                    // The paint runs out towards the end, and only the fullest bristles still mark.
                    let spent = smoothstep(0.55 * load, 1.15, u) * if square { 0.55 } else { 0.95 };
                    let a = cover * smoothstep(spent - 0.18, spent + 0.12, hairs + 0.16);
                    if a <= 0.0 {
                        continue;
                    }
                    let lean = (v * 0.5 + 0.5 + 0.35 * broad).clamp(0.0, 1.0);
                    let picked = mix3(s.edges[0], s.edges[1], smoothstep(0.1, 0.9, lean));
                    let wet = if square { 0.75 } else { 0.42 };
                    let mut col = mix3(s.colour, picked, wet);
                    let streak = 1.0 + 0.10 * fine;
                    for c in &mut col {
                        *c *= streak;
                    }
                    let rim = smoothstep(0.55, 0.92, v.abs()) * (1.0 - smoothstep(0.92, 1.0, body));
                    let lift = if square { 0.35 + 0.18 * hairs + 0.6 * rim } else { 0.22 + 0.62 * hairs + 0.3 * rim };
                    for k in 0..3 {
                        o[k] = mix(o[k], col[k], a);
                    }
                    o[3] = mix(o[3], lift * load.min(1.05) + 0.25 * o[3], a);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- Watercolour

/// Watercolour: transparent washes on white paper. Colours simplify into pools with dark, dried
/// edges; pigment settles into the paper's tooth and drifts in slow clouds; wet passages bleed;
/// highlights stay bare paper; and the painting can stop short of the sheet's edges in loose strokes.
pub fn watercolour(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (w, h) = (img.width, img.height);
    if w < 4 || h < 4 {
        return img.clone();
    }
    let wash = ctx.px(p.num("wash")).max(1.0);
    let wet = p.f("wet").clamp(0.0, 1.0);
    let edges = p.f("edges").clamp(0.0, 1.0);
    let pigment = p.f("pigment").clamp(0.0, 1.0);
    let granulation = p.f("granulation").clamp(0.0, 1.0);
    let light = p.f("light").clamp(0.0, 1.0);
    let margin = p.f("margin").clamp(0.0, 0.3);
    let splatter = p.f("splatter").clamp(0.0, 1.0);
    let splash = p.f("splatter_size").clamp(0.3, 4.0);
    let paper = p.color("paper");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let (cw, ch) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let short = cw.min(ch);

    // Washes: the picture simplified into flowing pools, laid in a few glazes from light to dark.
    let flat = wedge_pass(img, wash, wash * 0.8, 8.0);
    let flat = wedge_pass(&flat, wash * 1.3, wash, 8.0);
    const GLAZES: f32 = 5.0;
    let flat = map_xy(&flat, |_, _, c| {
        let mut lab = rgb_to_oklab(c);
        let t = lab[0].clamp(0.0, 1.0) * GLAZES;
        let step = t.floor() + smoothstep(0.30, 0.70, t.fract());
        let l = mix(lab[0], step / GLAZES, 0.62);
        // Thin paint lets the paper through: tones rise and colours clear.
        lab[0] = 1.0 - (1.0 - l).max(0.0).powf(1.0 + 0.55 * light) * (1.0 - 0.24 * light);
        lab[1] *= 1.12 + 0.35 * light;
        lab[2] *= 1.12 + 0.35 * light;
        oklab_to_rgb(lab, c[3])
    });
    // Where a passage was wet, its colours run into each other.
    let run = blur::gaussian(&flat, wash * 2.6);
    let c2 = *ctx;
    let wobble = noise::FbmNoise::new(2, seed ^ 0x3a);
    let damp = noise::FbmNoise::new(3, seed ^ 0x5b);
    let hand = f64::from(wash * 3.0);
    let pools = map_xy(img, |x, y, c| {
        let (ax, ay) = (c2.ax(x) as f64, c2.ay(y) as f64);
        let dx = wobble.at(ax / hand, ay / hand) * wash * 0.75;
        let dy = wobble.at(ax / hand + 91.0, ay / hand - 37.0) * wash * 0.75;
        let (sx, sy) = (x as f32 + 0.5 + dx, y as f32 + 0.5 + dy);
        let n = damp.at(ax / (hand * 4.5), ay / (hand * 4.5));
        let soak = wet * smoothstep(-0.12, 0.35, n + 0.35 * (wet - 0.5));
        let q = mix3(rgb(flat.sample(sx, sy)), rgb(run.sample(sx, sy)), soak);
        [q[0], q[1], q[2], c[3]]
    });
    // Tide lines: pigment carried to the rim of each pool, darkest just inside a paler neighbour.
    let tone: Vec<f32> = pools.data.iter().map(|c| luma(*c)).collect();
    let mut wide = tone.clone();
    blur::blur_plane(&mut wide, w, h, (wash * 0.42).max(0.8));
    let drift = noise::FbmNoise::new(5, seed ^ 0x9d);
    let tooth = noise::FbmNoise::new(3, seed ^ 0x2f);
    let ragged = noise::FbmNoise::new(2, seed ^ 0x71);
    let blooms = noise::FbmNoise::new(4, seed ^ 0x8b);
    let grain = f64::from(ctx.px(3.2).max(1.0));
    let cloud = f64::from(ctx.px(150.0).max(4.0));
    let brush = f64::from((short * 0.11).max(2.0));
    let drops = Drops::of(img, ctx, seed ^ 0x1d, splatter, splash);
    map_xy(&pools, move |x, y, c| {
        let i = y * w + x;
        let (ax, ay) = (c2.ax(x) as f64, c2.ay(y) as f64);
        let rim = ((wide[i] - tone[i]) * 11.0).clamp(0.0, 1.0);
        let settle = drift.at(ax / cloud, ay / cloud);
        let t = tooth.at(ax / grain, ay / grain);
        // A bloom: water dropped into a drying wash pushes pigment out to a crinkled rim.
        let b = blooms.at(ax / (cloud * 1.5) + 7.0, ay / (cloud * 1.5));
        let front = (b - 0.17) * 26.0;
        let bloom = if front > 0.0 { -0.55 * fast::exp(-front * 0.55) } else { 1.1 * fast::exp(front * 2.6) };
        // Density: how much pigment sits here. 1 leaves the wash as it is.
        let dark = 1.0 - luma(c);
        let mut dens = 1.0 + 1.5 * edges * rim + 1.15 * pigment * settle + 0.55 * wet * bloom;
        dens += granulation * 1.1 * t * (0.30 + 0.9 * dark);
        let mut o = rgb(c).map(|v| fast::pow(v.clamp(0.004, 1.0), dens.clamp(0.08, 4.0)));
        // Loose edges: the washes stop before the sheet does, in the sweeps of a wide brush.
        if margin > 0.0 {
            let m = margin * short;
            let (fx, fy) = (ax as f32 + 0.5, ay as f32 + 0.5);
            let sweep = |along: f32, side: f64| {
                let a = f64::from(along);
                m * (1.0 + 1.0 * ragged.at(a / brush, side) + 0.10 * tooth.at(a / (brush * 0.09), side)).max(0.05)
            };
            let d = (fx - sweep(fy, 3.0)).min(cw - fx - sweep(fy, 17.0)).min(fy - sweep(fx, 29.0)).min(ch - fy - sweep(fx, 43.0));
            let d = d + m * 0.30 * ragged.at(ax / (brush * 0.6), ay / (brush * 0.6));
            let soft = (m * 0.035).max(0.8);
            // Here and there the brush was running dry and only marks the tooth of the paper.
            let dry = smoothstep(0.05, 0.4, drift.at(ax / brush + 60.0, ay / brush)) * m * 0.55;
            let on = smoothstep(-soft, soft, d - dry * smoothstep(-0.35, 0.45, t));
            // The dried rim of the wash runs along its outer edge too.
            let lip = edges * 1.1 * fast::exp(-d.max(0.0) / (m * 0.05).max(1.0));
            for v in &mut o {
                *v = mix(1.0, fast::pow(v.max(0.004), 1.0 + lip), on);
            }
        }
        if let Some((col, a)) = drops.at(ax as f32 + 0.5, ay as f32 + 0.5) {
            // Heavy splashes show on the bare sheet; the painting mostly drinks them.
            let a = a * mix(1.0, 0.3 + 0.7 * smoothstep(0.70, 0.95, luma([o[0], o[1], o[2], 1.0])), (splash - 1.0).clamp(0.0, 1.0));
            for k in 0..3 {
                o[k] *= mix(1.0, col[k], a);
            }
        }
        let press = 1.0 - 0.06 * (0.5 - 0.5 * t);
        out([o[0] * paper[0] * press, o[1] * paper[1] * press, o[2] * paper[2] * press], c[3])
    })
}

/// Drops flicked off a loaded brush, each in the colour of the picture where it landed.
struct Drops {
    cell: f32,
    seed: u64,
    amount: f32,
    /// How large they are, against the usual flick of the brush.
    size: f32,
    small: Image,
    origin: [f32; 2],
}

impl Drops {
    fn of(img: &Image, ctx: &Ctx, seed: u64, amount: f32, size: f32) -> Self {
        let cell = ctx.px(46.0).max(4.0);
        let small = if amount > 0.0 { blur::gaussian(img, ctx.px(10.0).max(1.0)) } else { Image::filled(1, 1, [1.0; 4]) };
        Self { cell, seed, amount, size, small, origin: [ctx.origin[0] as f32, ctx.origin[1] as f32] }
    }

    fn at(&self, ax: f32, ay: f32) -> Option<([f32; 3], f32)> {
        if self.amount <= 0.0 {
            return None;
        }
        let (gx, gy) = ((ax / self.cell).floor() as i64, (ay / self.cell).floor() as i64);
        for j in -1..=1 {
            for i in -1..=1 {
                let (cx, cy) = (gx + i, gy + j);
                let r = |s: u64| noise::rand(cx, cy, self.seed, s);
                if r(1) > self.amount * 0.55 {
                    continue;
                }
                let size = self.cell * (0.025 + 0.17 * r(2).powi(4)) * self.size;
                let (x, y) = ((cx as f32 + r(3)) * self.cell, (cy as f32 + r(4)) * self.cell);
                let (dx, dy) = (ax - x, ay - y);
                let far = (dx * dx + dy * dy).sqrt();
                let mut wob = 1.0 + 0.16 * noise::value2(f64::from(dx / size), f64::from(dy / size), self.seed ^ cx as u64);
                if self.size > 1.0 {
                    // A heavy drop bursts where it lands: its rim runs out in a few fingers.
                    let round = 2.6 / far.max(1e-3);
                    let finger =
                        noise::value2(f64::from(dx * round), f64::from(dy * round), self.seed ^ (cy as u64).rotate_left(17) ^ cx as u64);
                    wob += (self.size - 1.0).min(1.0) * (0.75 * smoothstep(0.1, 0.8, finger) - 0.15);
                }
                let d = far / (size * wob);
                if d < 1.0 {
                    let q = self.small.sample(x - self.origin[0], y - self.origin[1]);
                    let mut lab = rgb_to_oklab(q);
                    lab[0] = lab[0].clamp(0.35, 0.8);
                    lab[1] *= 1.5;
                    lab[2] *= 1.5;
                    let col = rgb(oklab_to_rgb(lab, 1.0));
                    let rim = 0.62 + 0.38 * smoothstep(0.55, 0.95, d);
                    return Some((col, rim * (1.0 - smoothstep(0.86, 1.0, d))));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::{Value, catalog};

    fn with(op: &str, set: &[(&str, Value)]) -> Params {
        let mut p = catalog().get(op).map(|s| Params::defaults(&s.params)).unwrap_or_default();
        for (k, v) in set {
            p.set(k, v.clone());
        }
        p
    }

    fn flat(c: [f32; 3]) -> Image {
        Image::from_pixels(96, 64, vec![[c[0], c[1], c[2], 1.0]; 96 * 64])
    }

    fn mean(img: &Image) -> [f32; 3] {
        let n = img.data.len() as f32;
        [0, 1, 2].map(|k| img.data.iter().map(|c| c[k]).sum::<f32>() / n)
    }

    /// How much neighbours differ: fine detail.
    fn detail(img: &Image) -> f32 {
        let w = img.width;
        let d = |i: usize| (luma(img.data[i]) - luma(img.data[i + 1])).abs();
        (0..img.data.len()).filter(|i| i % w + 1 < w).map(d).sum::<f32>() / img.data.len() as f32
    }

    #[test]
    fn every_medium_paints_the_picture_it_is_given() {
        let img = crate::sample::scene(240, 160);
        let ctx = Ctx::full(&img);
        let spec = catalog().get("brushwork").expect("spec");
        let neodag::ParamKind::Choice { options, .. } = &spec.params.iter().find(|p| p.key == "medium").expect("medium").kind else {
            panic!("medium is a choice")
        };
        let mut seen: Vec<Image> = Vec::new();
        for m in options {
            let p = with("brushwork", &[("medium", Value::Text(m.clone())), ("size", Value::Num(12.0))]);
            let out = brushwork(&img, &p, &ctx);
            let (a, b) = (mean(&img), mean(&out));
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 0.2), "{m} repaints the picture in other colours: {a:?} {b:?}");
            assert!(out.data == brushwork(&img, &p, &ctx).data, "{m} paints the same picture twice");
            assert!(seen.iter().all(|s| s.data != out.data), "{m} looks like another medium");
            seen.push(out);
        }
    }

    #[test]
    fn a_bigger_brush_leaves_less_detail() {
        let img = crate::sample::scene(240, 160);
        let ctx = Ctx::full(&img);
        let at = |size: f64| {
            let p = with("brushwork", &[("size", Value::Num(size)), ("relief", Value::Num(0.0)), ("detail", Value::Num(0.0))]);
            detail(&brushwork(&img, &p, &ctx))
        };
        assert!(at(40.0) < at(8.0));
    }

    #[test]
    fn lines_follow_edges_and_leave_empty_paper_empty() {
        let p = with("line_art", &[("blacks", Value::Num(0.0))]);
        let empty = flat([0.6, 0.6, 0.6]);
        let paper = line_art(&empty, &p, &Ctx::full(&empty));
        assert!(paper.data.iter().all(|c| (luma(*c) - luma(paper.data[0])).abs() < 0.02), "lines on an empty sheet");
        let mut two = flat([0.85, 0.85, 0.85]);
        for (i, c) in two.data.iter_mut().enumerate() {
            if i % 96 < 48 {
                *c = [0.15, 0.15, 0.15, 1.0];
            }
        }
        let out = line_art(&two, &p, &Ctx::full(&two));
        let row = |x: usize| luma(out.data[32 * 96 + x]);
        let at_edge = (42..54).map(row).fold(1.0f32, f32::min);
        assert!(at_edge < row(90) - 0.3, "no line along the edge: {at_edge} against {}", row(90));
    }

    #[test]
    fn smoothing_flattens_texture_but_keeps_edges() {
        let mut img = flat([0.0; 3]);
        for (i, c) in img.data.iter_mut().enumerate() {
            let (x, y) = (i % 96, i / 96);
            let v = if x < 48 { 0.2 } else { 0.8 } + if (x + y) % 2 == 0 { 0.04 } else { -0.04 };
            *c = [v, v, v, 1.0];
        }
        let out = smooth_paint(&img, &with("smooth_paint", &[]), &Ctx::full(&img));
        assert!(detail(&out) < 0.5 * detail(&img), "{} {}", detail(&out), detail(&img));
        let row = |x: usize| luma(out.data[32 * 96 + x]);
        assert!(row(56) - row(40) > 0.5, "the edge went soft");
    }

    #[test]
    fn a_watercolour_stops_short_of_the_sheet_and_never_paints_white() {
        let img = crate::sample::scene(240, 160);
        let ctx = Ctx::full(&img);
        let p = with("watercolour", &[("margin", Value::Num(0.12)), ("splatter", Value::Num(0.0))]);
        let out = watercolour(&img, &p, &ctx);
        assert!(luma(out.data[0]) > 0.85, "the corner is bare paper: {:?}", out.data[0]);
        let white = flat([1.0; 3]);
        let left = watercolour(&white, &with("watercolour", &[("splatter", Value::Num(0.0))]), &Ctx::full(&white));
        assert!(mean(&left).iter().all(|v| *v > 0.85), "highlights stay paper: {:?}", mean(&left));
    }
}
