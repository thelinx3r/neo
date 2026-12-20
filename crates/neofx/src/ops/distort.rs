//! Distortion kernels: everything that moves pixels rather than changing their colour.
//!
//! Warps that stay within a bounded distance (waves, ripples, glass, facets, scatter, tiles) are
//! band-safe like every other kernel: they declare that distance as their reach. Warps around a
//! point that can move a pixel anywhere in the frame (swirl, pinch, polar mapping, mirror,
//! kaleidoscope) are `full_frame`.

use std::f32::consts::{PI, TAU};

use super::{gen_xy, map_xy};
use crate::blur;
use crate::color::smoothstep;
use crate::image::{Ctx, Image};
use crate::noise;
use neodag::Params;

pub fn wave_warp(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amp = ctx.px(p.num("amplitude"));
    let wl = ctx.px(p.num("wavelength")).max(1.0);
    let phase = p.f("phase").to_radians();
    let vertical = p.text("orientation") == "vertical";
    let c2 = *ctx;
    gen_xy(img, move |x, y| {
        let (ax, ay) = (c2.ax(x) as f32, c2.ay(y) as f32);
        if vertical {
            let d = amp * (std::f32::consts::TAU * ax / wl + phase).sin();
            img.sample(x as f32 + 0.5, y as f32 + 0.5 - d)
        } else {
            let d = amp * (std::f32::consts::TAU * ay / wl + phase).sin();
            img.sample(x as f32 + 0.5 - d, y as f32 + 0.5)
        }
    })
}

pub fn noise_warp(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amp = ctx.px(p.num("amplitude"));
    let scale = ctx.px(p.num("scale")).max(1.0) as f64;
    let oct = p.int("octaves").clamp(1, 6) as u32;
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    gen_xy(img, move |x, y| {
        let (fx, fy) = (c2.ax(x) as f64 / scale, c2.ay(y) as f64 / scale);
        let dx = noise::fbm(fx, fy, oct, seed) * amp;
        let dy = noise::fbm(fx + 31.7, fy - 12.3, oct, seed ^ 0xabcd) * amp;
        img.sample(x as f32 + 0.5 + dx, y as f32 + 0.5 + dy)
    })
}

pub fn mirror(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (cw, ch) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let axis = p.text("axis").to_owned();
    gen_xy(img, move |x, y| {
        let (mut ax, mut ay) = (ox + x as f32 + 0.5, oy + y as f32 + 0.5);
        let (hx, hy) = (cw * 0.5, ch * 0.5);
        match axis.as_str() {
            "right_to_left" => {
                if ax < hx {
                    ax = cw - ax;
                }
            }
            "top_to_bottom" => {
                if ay > hy {
                    ay = ch - ay;
                }
            }
            "bottom_to_top" => {
                if ay < hy {
                    ay = ch - ay;
                }
            }
            "quad" => {
                if ax > hx {
                    ax = cw - ax;
                }
                if ay > hy {
                    ay = ch - ay;
                }
            }
            _ => {
                if ax > hx {
                    ax = cw - ax;
                }
            }
        }
        img.sample(ax - ox, ay - oy)
    })
}

pub fn kaleidoscope(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let n = p.int("segments").clamp(2, 64) as f32;
    let a0 = p.f("angle").to_radians();
    let (cx, cy) = (p.f("center_x") * ctx.canvas[0] as f32, p.f("center_y") * ctx.canvas[1] as f32);
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let seg = std::f32::consts::TAU / n;
    gen_xy(img, move |x, y| {
        let (dx, dy) = (ox + x as f32 + 0.5 - cx, oy + y as f32 + 0.5 - cy);
        let r = (dx * dx + dy * dy).sqrt();
        let mut a = (dy.atan2(dx) - a0).rem_euclid(seg);
        if a > seg * 0.5 {
            a = seg - a;
        }
        let a = a + a0;
        img.sample(cx + r * a.cos() - ox, cy + r * a.sin() - oy)
    })
}

/// The centre `(center_x, center_y)` of a point warp in buffer coordinates, and the buffer origin.
fn centre(p: &Params, ctx: &Ctx) -> (f32, f32, f32, f32) {
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    (p.f("center_x") * ctx.canvas[0] as f32 - ox, p.f("center_y") * ctx.canvas[1] as f32 - oy, ox, oy)
}

pub fn water_rings(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amp = ctx.px(p.num("amplitude"));
    let wl = ctx.px(p.num("wavelength")).max(1.0);
    let phase = p.f("phase").to_radians();
    let (cx, cy, _, _) = centre(p, ctx);
    // Fading is measured against the frame, so a preview fades exactly like the full render.
    let fade = p.f("damping") * 3.0 / (0.5 * (ctx.canvas[0].hypot(ctx.canvas[1]) as f32)).max(1.0);
    let slope = (amp / wl).min(0.5);
    gen_xy(img, move |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let r = (dx * dx + dy * dy).sqrt();
        if r < 1e-3 {
            return img.sample(x as f32 + 0.5, y as f32 + 0.5);
        }
        let decay = crate::fast::exp(-fade * r);
        let wave = TAU * r / wl - phase;
        let d = amp * wave.sin() * decay;
        let q = img.sample(x as f32 + 0.5 + dx / r * d, y as f32 + 0.5 + dy / r * d);
        // The rings catch the light a little on their slopes.
        let shade = 1.0 + 0.6 * slope * wave.cos() * decay;
        [q[0] * shade, q[1] * shade, q[2] * shade, q[3]]
    })
}

/// A soft bump of width `w` centred at `c` (0..1 across a rib).
#[inline]
fn bump(t: f32, c: f32, w: f32) -> f32 {
    let z = (t - c) / w;
    crate::fast::exp(-z * z)
}

pub fn fluted_glass(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let width = ctx.px(p.num("width")).max(2.0);
    let strength = ctx.px(p.num("strength"));
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let frost = ctx.px(p.num("blur"));
    let hl = p.f("highlight");
    let c2 = *ctx;
    // The rib profile: where across its rib a pixel sits (0..1).
    let across = move |x: usize, y: usize| {
        let s = (c2.ax(x) as f32 + 0.5) * cs + (c2.ay(y) as f32 + 0.5) * sn;
        (s / width).rem_euclid(1.0)
    };
    let bent = gen_xy(img, move |x, y| {
        // Each rib is a cylinder lens: it shows a narrowed, shifted strip of what lies behind.
        let d = -strength * (PI * (across(x, y) - 0.5)).sin();
        img.sample(x as f32 + 0.5 + cs * d, y as f32 + 0.5 + sn * d)
    });
    let frosted = blur::gaussian(&bent, frost);
    map_xy(&frosted, move |x, y, c| {
        let t = across(x, y);
        let light = hl * (0.22 * bump(t, 0.18, 0.09) - 0.16 * bump(t, 0.94, 0.07));
        let mut o = c;
        for v in o.iter_mut().take(3) {
            *v = if light >= 0.0 { *v + (1.0 - *v) * light } else { *v * (1.0 + light) };
        }
        o
    })
}

pub fn prism(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let cell = ctx.px(p.num("cell")).max(4.0);
    let offset = ctx.px(p.num("offset"));
    let disp = ctx.px(p.num("dispersion"));
    let shading = p.f("shading");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    let site = move |gx: i64, gy: i64| {
        let jx = noise::rand(gx, gy, seed, 81);
        let jy = noise::rand(gx, gy, seed, 82);
        ((gx as f32 + 0.1 + 0.8 * jx) * cell, (gy as f32 + 0.1 + 0.8 * jy) * cell)
    };
    gen_xy(img, move |x, y| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        let (gx, gy) = ((ax / cell).floor() as i64, (ay / cell).floor() as i64);
        // Nearest and second-nearest facet centres (a Voronoi cell and its border).
        let (mut d1, mut d2, mut best) = (f32::MAX, f32::MAX, (gx, gy, 0.0f32, 0.0f32));
        for oy in -1..=1 {
            for ox in -1..=1 {
                let (sx, sy) = site(gx + ox, gy + oy);
                let d = (ax - sx).hypot(ay - sy);
                if d < d1 {
                    d2 = d1;
                    d1 = d;
                    best = (gx + ox, gy + oy, sx, sy);
                } else if d < d2 {
                    d2 = d;
                }
            }
        }
        let (fx, fy, sx, sy) = best;
        let ang = noise::rand(fx, fy, seed, 83) * TAU;
        let (dy, dx) = ang.sin_cos();
        let m = offset * (0.35 + 0.65 * noise::rand(fx, fy, seed, 84));
        let (bx, by) = (x as f32 + 0.5 + dx * m, y as f32 + 0.5 + dy * m);
        let r = img.sample(bx + dx * disp, by + dy * disp);
        let g = img.sample(bx, by);
        let b = img.sample(bx - dx * disp, by - dy * disp);
        // Each facet is a tilted plane: lit a little differently, brighter on one side.
        let tilt = noise::rand(fx, fy, seed, 85) * TAU;
        let along = ((ax - sx) * tilt.cos() + (ay - sy) * tilt.sin()) / cell;
        let lit = 1.0 + shading * (0.25 * (noise::rand(fx, fy, seed, 86) - 0.5) + 0.3 * along);
        // A bright line where two facets meet.
        let edge = 1.0 - smoothstep(0.0, 1.5 + cell * 0.01, (d2 - d1) * 0.5);
        let glint = shading * 0.55 * edge;
        let px = |c: f32| (c * lit) + (1.0 - c * lit).max(0.0) * glint;
        [px(r[0]), px(g[1]), px(b[2]), g[3]]
    })
}

pub fn diffuse(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let radius = ctx.px(p.num("radius"));
    let dir = p.text("direction").to_owned();
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let (u, v) = (noise::rand(ax, ay, seed, 91), noise::rand(ax, ay, seed, 92));
        let (dx, dy) = match dir.as_str() {
            "horizontal" => ((u * 2.0 - 1.0) * radius, 0.0),
            "vertical" => (0.0, (u * 2.0 - 1.0) * radius),
            _ => {
                // Uniform over the disc.
                let r = u.sqrt() * radius;
                let (s, co) = (v * TAU).sin_cos();
                (r * co, r * s)
            }
        };
        let q = img.at(x as isize + dx.round() as isize, y as isize + dy.round() as isize);
        [q[0], q[1], q[2], c[3]]
    })
}

pub fn tiles(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let cell = ctx.px(p.num("cell")).max(2.0);
    let layout = p.text("layout").to_owned();
    let lens = p.f("lens");
    let bevel = p.f("bevel");
    let grout = ctx.px(p.num("grout"));
    let jitter = p.f("jitter");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    let (ox, oy) = (ctx.origin[0] as f32, ctx.origin[1] as f32);
    let squeeze = 1.0 - lens * 0.7;
    let h = std::f32::consts::FRAC_1_SQRT_2;
    gen_xy(img, move |x, y| {
        let (ax, ay) = (c2.ax(x) as f32 + 0.5, c2.ay(y) as f32 + 0.5);
        // Tile space: (u, v) in tile units, rotated for the diamond layout.
        let (u, v) = if layout == "diamond" { ((ax + ay) * h, (ay - ax) * h) } else { (ax, ay) };
        let row = (v / cell).floor();
        let shift = if layout == "brick" && (row as i64).rem_euclid(2) == 1 { 0.5 * cell } else { 0.0 };
        let col = ((u + shift) / cell).floor();
        let (lu, lv) = ((u + shift) / cell - col, v / cell - row);
        let (cu, cv) = ((col + 0.5) * cell - shift, (row + 0.5) * cell);
        let (ccx, ccy) = if layout == "diamond" { ((cu - cv) * h, (cu + cv) * h) } else { (cu, cv) };
        let (ti, tj) = (col as i64, row as i64);
        let jx = (noise::rand(ti, tj, seed, 101) - 0.5) * jitter * cell * 0.5;
        let jy = (noise::rand(ti, tj, seed, 102) - 0.5) * jitter * cell * 0.5;
        // Each tile lenses its own patch around its centre.
        let sx = ccx + (ax - ccx) * squeeze + jx;
        let sy = ccy + (ay - ccy) * squeeze + jy;
        let q = img.sample(sx - ox, sy - oy);
        // Bevels lit from the top left; grout between tiles.
        let edge = lu.min(lv).min(1.0 - lu).min(1.0 - lv) * cell;
        let b = (bevel * cell * 0.3).max(1e-3);
        let near = 1.0 - smoothstep(0.0, b, edge);
        let side = if lu.min(lv) < (1.0 - lu).min(1.0 - lv) { 1.0 } else { -1.0 };
        let light = near * bevel * 0.55 * side;
        let gap = if grout > 0.0 { 1.0 - smoothstep(grout * 0.5 - 0.5, grout * 0.5 + 0.5, edge) } else { 0.0 };
        let mut o = q;
        for c in o.iter_mut().take(3) {
            let lit = if light >= 0.0 { *c + (1.0 - *c) * light } else { *c * (1.0 + light) };
            *c = lit * (1.0 - gap * 0.65);
        }
        o
    })
}

/// Half the frame's shorter side, in buffer pixels: the unit of a point warp's radius.
fn half_short(ctx: &Ctx) -> f32 {
    (0.5 * ctx.canvas[0].min(ctx.canvas[1]) as f32).max(1.0)
}

pub fn vortex(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let angle = p.f("angle").to_radians();
    let radius = p.f("radius") * half_short(ctx);
    let (cx, cy, _, _) = centre(p, ctx);
    gen_xy(img, move |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let r = (dx * dx + dy * dy).sqrt();
        if r >= radius {
            return img.sample(x as f32 + 0.5, y as f32 + 0.5);
        }
        let t = 1.0 - r / radius;
        let (s, c) = (angle * t * t).sin_cos();
        img.sample(cx + dx * c - dy * s, cy + dx * s + dy * c)
    })
}

pub fn pinch(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let radius = p.f("radius") * half_short(ctx);
    let exponent = crate::fast::exp2(-p.f("amount") * 1.5);
    let (cx, cy, _, _) = centre(p, ctx);
    gen_xy(img, move |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let r = (dx * dx + dy * dy).sqrt();
        if r >= radius || r < 1e-4 {
            return img.sample(x as f32 + 0.5, y as f32 + 0.5);
        }
        let n = r / radius;
        // Warped near the centre, easing into the identity (same value and slope) at the rim.
        let m = (1.0 - n * n) * crate::fast::pow(n, exponent) + n * n * n;
        let k = m / n;
        img.sample(cx + dx * k, cy + dy * k)
    })
}

pub fn polar_wrap(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let to_polar = p.text("mode") != "from_polar";
    let rot = p.f("rotate").to_radians();
    let inside_out = p.flag("inside_out");
    let seamless = p.flag("seamless");
    let (cx, cy, ox, oy) = centre(p, ctx);
    let (cw, ch) = (ctx.canvas[0] as f32, ctx.canvas[1] as f32);
    let rmax = half_short(ctx);
    gen_xy(img, move |x, y| {
        let (ax, ay) = (x as f32 + 0.5 + ox, y as f32 + 0.5 + oy);
        if to_polar {
            // The picture's width wraps around the centre; its height becomes the radius.
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let n = (dx * dx + dy * dy).sqrt() / rmax;
            let a = (dy.atan2(dx) + rot).rem_euclid(TAU) / TAU;
            // Seamless: across the picture in the first half turn and back in the second.
            let a = if seamless { 1.0 - (2.0 * a - 1.0).abs() } else { a };
            let v = if inside_out { n } else { 1.0 - n };
            img.sample(a * cw - ox, v * ch - oy)
        } else {
            let t = ax / cw;
            // Seamless: the strip holds the circle twice, the second time mirrored.
            let t = if seamless { 1.0 - (2.0 * t - 1.0).abs() } else { t };
            let a = t * TAU * if seamless { 0.5 } else { 1.0 } - rot;
            let n = if inside_out { ay / ch } else { 1.0 - ay / ch };
            let (s, c) = a.sin_cos();
            img.sample(cx + c * n * rmax, cy + s * n * rmax)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::{Value, catalog};

    fn defaults(op: &str) -> Params {
        catalog().get(op).map(|s| Params::defaults(&s.params)).unwrap_or_default()
    }

    #[test]
    fn a_vortex_with_no_turn_leaves_the_picture_alone() {
        let img = crate::sample::scene(80, 60);
        let mut p = defaults("vortex");
        p.set("angle", Value::Num(0.0));
        let out = vortex(&img, &p, &Ctx::full(&img));
        let diff = out.data.iter().zip(&img.data).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0f32, f32::max);
        assert!(diff < 1e-3, "an untwisted vortex moved pixels by {diff}");
    }

    #[test]
    fn a_seamless_planet_is_mirrored_with_no_seam() {
        let img = crate::sample::scene(90, 90);
        let ctx = Ctx::full(&img);
        let mut p = defaults("polar_wrap");
        p.set("seamless", Value::Bool(true));
        let out = polar_wrap(&img, &p, &ctx);
        // The two halves of the circle read the picture in opposite directions, so the result is
        // its own mirror image about the vertical through the centre.
        let w = out.width;
        let mut worst = 0.0f32;
        for y in 0..out.height {
            for x in 0..w / 2 {
                let (a, b) = (out.data[y * w + x], out.data[y * w + w - 1 - x]);
                worst = worst.max((0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max));
            }
        }
        assert!(worst < 0.08, "the mirrored halves differ by {worst}");
        // Without it, the picture's left and right edges meet in a visible seam.
        p.set("seamless", Value::Bool(false));
        let plain = polar_wrap(&img, &p, &ctx);
        let seam = |im: &Image| {
            let (x, y) = (w / 2, out.height / 8);
            let (a, b) = (im.data[y * w + x - 2], im.data[y * w + x + 1]);
            (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>()
        };
        assert!(seam(&out) <= seam(&plain) + 1e-3, "the seamless wrap has a stronger seam than the plain one");
    }
}
