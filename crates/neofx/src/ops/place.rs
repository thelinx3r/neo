//! Moving the subject about: larger, elsewhere, turned or mirrored, with its outline along, so that
//! every cut-out effect after it works on the subject where it now stands.

use std::sync::Arc;

use super::cutout::{Cut, over};
use crate::color::mix;
use crate::image::{Ctx, Image};
use crate::matte::{Extent, Matte, background_colors, bilinear};
use crate::par;
use neodag::Params;

/// How far the subject may be enlarged by itself: beyond this it would show how few pixels it has.
const LARGEST: f32 = 3.0;

/// Where a subject goes to fill the frame: how much larger, and where the centre of its box ends up.
struct Fit {
    scale: f32,
    centre: [f32; 2],
}

/// Fits the span `a..b` of a side `full` long, with `room` around it. `cut` says whether the picture
/// cuts the subject off at the start and at the end of the side.
fn span(a: f32, b: f32, full: f32, room: f32, cut: (bool, bool)) -> f32 {
    let free = match cut {
        // It runs right through the picture: there is no fitting it, but closer still looks fine.
        (true, true) => return 1.25,
        (false, false) => full - 2.0 * room,
        _ => full - room,
    };
    free.max(full * 0.2) / (b - a).max(1.0)
}

/// Where the centre of a span of length `long` goes. What the picture cuts off stays at that edge,
/// so the cut never shows.
fn settle(a: f32, b: f32, long: f32, full: f32, cut: (bool, bool)) -> f32 {
    match cut {
        (true, true) => (a + b) * 0.5,
        (true, false) => a + long * 0.5,
        (false, true) => b - long * 0.5,
        (false, false) => full * 0.5,
    }
}

fn fit(e: &Extent, w: f32, h: f32, room: f32) -> Fit {
    let near = w.min(h) * 0.012;
    let (across, down) = ((e.x0 <= near, e.x1 >= w - near), (e.y0 <= near, e.y1 >= h - near));
    // A subject that runs through the picture would come apart from its edges if it got smaller.
    let least = if across == (true, true) || down == (true, true) { 1.0 } else { 0.8 };
    let scale = span(e.x0, e.x1, w, room, across).min(span(e.y0, e.y1, h, room, down)).clamp(least, LARGEST);
    let centre =
        [settle(e.x0, e.x1, e.width() * scale, w, across), settle(e.y0, e.y1, e.height() * scale, h, down)];
    Fit { scale, centre }
}

/// Smooth weights for the four pixels around a position (Catmull-Rom): sharper than bilinear, which
/// matters when a small subject becomes a large one.
fn weights(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [(-t3 + 2.0 * t2 - t) * 0.5, (3.0 * t3 - 5.0 * t2 + 2.0) * 0.5, (-3.0 * t3 + 4.0 * t2 + t) * 0.5, (t3 - t2) * 0.5]
}

/// The colour of `px` at continuous coordinates, edges clamped.
fn smooth(px: &[[f32; 4]], w: usize, h: usize, x: f32, y: f32) -> [f32; 4] {
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (wx, wy) = (weights(fx - x0), weights(fy - y0));
    let mut out = [0.0f32; 4];
    for (j, wy) in wy.iter().enumerate() {
        let row = (y0 as isize + j as isize - 1).clamp(0, h as isize - 1) as usize * w;
        for (i, wx) in wx.iter().enumerate() {
            let p = px[row + (x0 as isize + i as isize - 1).clamp(0, w as isize - 1) as usize];
            for (o, c) in out.iter_mut().zip(p) {
                *o += c * wx * wy;
            }
        }
    }
    // The weights overshoot a little at hard edges; no picture is darker than black.
    out.map(|v| v.max(0.0))
}

/// `v` folded back into `0..full`, as if the picture were mirrored at its edges.
fn mirrored(v: f32, full: f32) -> f32 {
    let t = v.rem_euclid(2.0 * full);
    if t > full { 2.0 * full - t } else { t }
}

pub fn place_subject(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let Some(ext) = cut.outline().extent() else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let (fw, fh) = (w as f32, h as f32);
    let from = [(ext.x0 + ext.x1) * 0.5, (ext.y0 + ext.y1) * 0.5];
    let to = fit(&ext, fw, fh, ctx.px(p.num("room")));
    // Straight from one place to the other: an edge that starts and ends at the picture's stays there
    // all the way.
    let fill = p.f("fill");
    let scale = mix(1.0, to.scale, fill) * p.f("size");
    let centre =
        [mix(from[0], to.centre[0], fill) + p.f("x") * fw * 0.5, mix(from[1], to.centre[1], fill) + p.f("y") * fh * 0.5];
    let (sn, cs) = p.f("turn").to_radians().sin_cos();
    let side = if p.flag("mirror") { -1.0 } else { 1.0 };
    let still = (scale - 1.0).abs() < 1e-4 && (centre[0] - from[0]).hypot(centre[1] - from[1]) < 0.01;
    if still && sn.abs() < 1e-5 && cs > 0.0 && side > 0.0 {
        return img.clone();
    }
    // Where in the old picture a point of the new one comes from.
    let back = |x: f32, y: f32| -> [f32; 2] {
        let (dx, dy) = ((x - centre[0]) / scale, (y - centre[1]) / scale);
        [from[0] + (dx * cs + dy * sn) * side, from[1] - dx * sn + dy * cs]
    };
    let whole = p.text("what") == "whole picture";
    let own = cut.colors(img);
    let behind = if whole { Vec::new() } else { background_colors(&img.data, &cut.matte) };
    // Made smaller, a pixel covers several old ones: look at each of them.
    let n = (1.0 / scale).ceil().clamp(1.0, 5.0) as usize;
    let step = 1.0 / n as f32;
    // Made larger, the soft edge grows too; this takes half of that back.
    let crisp = 1.0 + (scale - 1.0).max(0.0) * 0.5;
    let placed: Vec<([f32; 4], f32)> = par::build(w, h, ([0.0f32; 4], 0.0f32), |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (mut c, mut full, mut sum) = ([0.0f32; 4], 0.0f32, [0.0f32; 4]);
            for k in 0..n * n {
                let q = back(x as f32 + ((k % n) as f32 + 0.5) * step, y as f32 + ((k / n) as f32 + 0.5) * step);
                let inside = q[0] >= 0.0 && q[1] >= 0.0 && q[0] <= fw && q[1] <= fh;
                let a = if inside { bilinear(&cut.matte.data, w, h, q[0], q[1]) } else { 0.0 };
                full += a;
                if a > 0.0 {
                    let s = smooth(&own, w, h, q[0], q[1]);
                    c = [c[0] + s[0] * a, c[1] + s[1] * a, c[2] + s[2] * a, c[3] + s[3] * a];
                }
                if whole {
                    let s = smooth(&img.data, w, h, mirrored(q[0], fw), mirrored(q[1], fh));
                    sum = [sum[0] + s[0], sum[1] + s[1], sum[2] + s[2], sum[3] + s[3]];
                }
            }
            let many = (n * n) as f32;
            let a = ((full / many - 0.5) * crisp + 0.5).clamp(0.0, 1.0);
            let c = if full > 1e-6 { c.map(|v| v / full) } else { c };
            *o = if whole {
                (sum.map(|v| v / many), a)
            } else {
                let b = behind[y * w + x];
                (over([b[0], b[1], b[2], img.data[y * w + x][3]], [c[0], c[1], c[2]], a * c[3]), a)
            };
        }
    });
    let (data, matte) = placed.into_iter().unzip();
    let mut out = img.with_data(data);
    out.subject = Some(Arc::new(Matte::new(w, h, matte)));
    out
}
