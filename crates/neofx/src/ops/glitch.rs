//! Glitch kernels: signal damage, done carefully.

use super::{map, map_xy};
use crate::color::{luma, mix, oklab_to_rgb, rgb_to_hsl, rgb_to_oklab, smoothstep};
use crate::image::{Ctx, Image};
use crate::{noise, par};
use neodag::Params;

pub fn rgb_shift(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let off = [
        (ctx.px(p.num("red_x")), ctx.px(p.num("red_y"))),
        (ctx.px(p.num("green_x")), ctx.px(p.num("green_y"))),
        (ctx.px(p.num("blue_x")), ctx.px(p.num("blue_y"))),
    ];
    map_xy(img, |x, y, c| {
        let mut o = c;
        for (i, (dx, dy)) in off.iter().enumerate() {
            if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
                o[i] = img.sample(x as f32 + 0.5 - dx, y as f32 + 0.5 - dy)[i];
            }
        }
        o
    })
}

fn sort_key(key: &str, c: [f32; 4]) -> f32 {
    match key {
        "hue" => rgb_to_hsl(c)[0] / 360.0,
        "saturation" => rgb_to_hsl(c)[1],
        "red" => c[0],
        "green" => c[1],
        "blue" => c[2],
        _ => luma(c),
    }
}

/// Sorts one line (row or column) in place. Runs are broken on an absolute grid of `span` pixels,
/// shifted by `phase` for each line so the breaks do not line up into visible seams; a pixel's
/// result never depends on anything further than `span` away (band-safe).
fn sort_line(line: &mut [[f32; 4]], start_abs: i64, phase: i64, span: i64, lo: f32, hi: f32, key: &str, reverse: bool) {
    let n = line.len();
    let mut i = 0;
    while i < n {
        let k = sort_key(key, line[i]);
        if !(lo..=hi).contains(&k) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < n {
            let at_boundary = (start_abs + j as i64 + phase).rem_euclid(span) == 0;
            let kj = sort_key(key, line[j]);
            if at_boundary || !(lo..=hi).contains(&kj) {
                break;
            }
            j += 1;
        }
        let run = &mut line[i..j];
        if run.len() > 1 {
            run.sort_by(|a, b| {
                let (ka, kb) = (sort_key(key, *a), sort_key(key, *b));
                let o = ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal);
                if reverse { o.reverse() } else { o }
            });
        }
        i = j;
    }
}

pub fn pixel_sort(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let (mut lo, mut hi) = (p.f("low"), p.f("high"));
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    let key = p.text("key").to_owned();
    let reverse = p.flag("reverse");
    let span = ctx.px(p.num("span")).round().max(2.0) as i64;
    let (w, h) = (img.width, img.height);
    if p.text("direction") == "vertical" {
        let mut cols = vec![[0.0f32; 4]; w * h];
        par::rows(&mut cols, h, |x, col| {
            for (y, v) in col.iter_mut().enumerate() {
                *v = img.data[y * w + x];
            }
            let phase = (noise::hash3(ctx.ax(x), 0, 0x50f7, 1) % span as u64) as i64;
            sort_line(col, ctx.origin[1], phase, span, lo, hi, &key, reverse);
        });
        let data = par::build(w, h, [0.0f32; 4], |y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = cols[x * h + y];
            }
        });
        return img.with_data(data);
    }
    let mut data = img.data.clone();
    par::rows(&mut data, w, |y, row| {
        let phase = (noise::hash3(0, ctx.ay(y), 0x50f7, 2) % span as u64) as i64;
        sort_line(row, ctx.origin[0], phase, span, lo, hi, &key, reverse);
    });
    img.with_data(data)
}

pub fn scanlines(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let period = ctx.px(p.num("spacing")).max(1.0);
    let thick = p.f("thickness");
    let k = p.f("intensity");
    let vertical = p.text("orientation") == "vertical";
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let a = if vertical { c2.ax(x) } else { c2.ay(y) } as f32 + 0.5;
        let ph = (a / period).rem_euclid(1.0);
        // A soft dark line of width `thick` centred in each period.
        let d = (ph - 0.5).abs() * 2.0;
        let aa = (1.0 / period).min(0.5);
        let w = 1.0 - smoothstep(thick - aa, thick + aa, d);
        let g = 1.0 - k * w;
        [c[0] * g, c[1] * g, c[2] * g, c[3]]
    })
}

pub fn slice_shift(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let slice = ctx.px(p.num("slice")).max(1.0);
    let density = p.f("density");
    let shift = ctx.px(p.num("shift"));
    let vertical = p.text("orientation") == "vertical";
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let a = if vertical { c2.ax(x) } else { c2.ay(y) } as f32;
        let k = (a / slice).floor() as i64;
        if noise::rand(k, 0, seed, 41) >= density {
            return c;
        }
        let s = (noise::rand(k, 0, seed, 42) * 2.0 - 1.0) * shift;
        let q = if vertical { img.sample(x as f32 + 0.5, y as f32 + 0.5 - s) } else { img.sample(x as f32 + 0.5 - s, y as f32 + 0.5) };
        [q[0], q[1], q[2], c[3]]
    })
}

pub fn block_glitch(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let b = ctx.px(p.num("block")).round().max(2.0) as i64;
    let density = p.f("density");
    let shift = ctx.px(p.num("shift"));
    let mode = p.text("channels").to_owned();
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let (bx, by) = (ax.div_euclid(b), ay.div_euclid(b));
        if noise::rand(bx, by, seed, 51) >= density {
            return c;
        }
        let dx = ((noise::rand(bx, by, seed, 52) * 2.0 - 1.0) * shift).round();
        let dy = ((noise::rand(bx, by, seed, 53) * 2.0 - 1.0) * shift * 0.35).round();
        let (mut sx, mut sy) = (x as f32 + 0.5 - dx, y as f32 + 0.5 - dy);
        // Some blocks smear: every row repeats the block's first row, like a stalled decoder.
        if noise::rand(bx, by, seed, 54) < 0.3 {
            let top = (by * b - c2.origin[1]) as f32;
            sy = top.max(0.0) + 0.5 - dy;
        }
        if noise::rand(bx, by, seed, 55) < 0.15 {
            sx = x as f32 + 0.5;
        }
        let q = img.sample(sx, sy);
        match mode.as_str() {
            "red" => [q[0], c[1], c[2], c[3]],
            "green" => [c[0], q[1], c[2], c[3]],
            "blue" => [c[0], c[1], q[2], c[3]],
            "swap" => [q[2], q[0], q[1], c[3]],
            _ => [q[0], q[1], q[2], c[3]],
        }
    })
}

pub fn bit_crush(img: &Image, p: &Params, _: &Ctx) -> Image {
    let q = (1u32 << p.int("bits").clamp(1, 8)) as f32;
    let f = move |x: f32| ((x.clamp(0.0, 1.0) * q).floor().min(q - 1.0)) / (q - 1.0).max(1.0);
    map(img, |c| [f(c[0]), f(c[1]), f(c[2]), c[3]])
}

pub fn data_bend(img: &Image, p: &Params, _: &Ctx) -> Image {
    let pat = p.int("pattern").clamp(0, 255) as u8;
    let op = p.text("operation").to_owned();
    let ch = match p.text("channel") {
        "red" => [true, false, false],
        "green" => [false, true, false],
        "blue" => [false, false, true],
        _ => [true, true, true],
    };
    map(img, move |c| {
        let mut o = c;
        for i in 0..3 {
            if !ch[i] {
                continue;
            }
            let v = (c[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let r = match op.as_str() {
                "and" => v & pat,
                "or" => v | pat,
                "rotate" => v.rotate_left(u32::from(pat % 8)),
                "add" => v.wrapping_add(pat),
                _ => v ^ pat,
            };
            o[i] = r as f32 / 255.0;
        }
        o
    })
}

/// The standard example quantisation tables of the baseline still-image codec (luminance,
/// chrominance), in natural order.
const Q_LUMA: [f32; 64] = [
    16., 11., 10., 16., 24., 40., 51., 61., 12., 12., 14., 19., 26., 58., 60., 55., 14., 13., 16., 24., 40., 57., 69., 56., 14., 17., 22.,
    29., 51., 87., 80., 62., 18., 22., 37., 56., 68., 109., 103., 77., 24., 35., 55., 64., 81., 104., 113., 92., 49., 64., 78., 87., 103.,
    121., 120., 101., 72., 92., 95., 98., 112., 100., 103., 99.,
];
const Q_CHROMA: [f32; 64] = [
    17., 18., 24., 47., 99., 99., 99., 99., 18., 21., 26., 66., 99., 99., 99., 99., 24., 26., 56., 99., 99., 99., 99., 99., 47., 66., 99.,
    99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99., 99.,
    99., 99., 99., 99., 99., 99., 99., 99., 99., 99.,
];

fn scaled_table(base: &[f32; 64], quality: f32) -> [f32; 64] {
    let q = quality.clamp(1.0, 100.0);
    let s = if q < 50.0 { 5000.0 / q } else { 200.0 - 2.0 * q };
    base.map(|v| ((v * s + 50.0) / 100.0).floor().clamp(1.0, 255.0))
}

fn dct_basis() -> [[f32; 8]; 8] {
    let mut m = [[0.0f32; 8]; 8];
    for (u, row) in m.iter_mut().enumerate() {
        let cu = if u == 0 { (0.125f32).sqrt() } else { 0.5 };
        for (x, v) in row.iter_mut().enumerate() {
            *v = cu * (((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI) / 16.0).cos();
        }
    }
    m
}

/// Forward DCT, quantise, dequantise, inverse DCT of one 8×8 block in place.
fn rot_block(block: &mut [f32; 64], table: &[f32; 64], basis: &[[f32; 8]; 8]) {
    let mut tmp = [0.0f32; 64];
    // Rows then columns (separable).
    for y in 0..8 {
        for u in 0..8 {
            tmp[y * 8 + u] = (0..8).map(|x| basis[u][x] * block[y * 8 + x]).sum();
        }
    }
    let mut coef = [0.0f32; 64];
    for u in 0..8 {
        for v in 0..8 {
            coef[v * 8 + u] = (0..8).map(|y| basis[v][y] * tmp[y * 8 + u]).sum();
        }
    }
    for i in 0..64 {
        coef[i] = (coef[i] / table[i]).round() * table[i];
    }
    for u in 0..8 {
        for y in 0..8 {
            tmp[y * 8 + u] = (0..8).map(|v| basis[v][y] * coef[v * 8 + u]).sum();
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            block[y * 8 + x] = (0..8).map(|u| basis[u][x] * tmp[y * 8 + u]).sum();
        }
    }
}

pub fn jpeg_rot(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let quality = p.f("quality");
    let sub = p.flag("chroma_subsample");
    let (tl, tc) = (scaled_table(&Q_LUMA, quality), scaled_table(&Q_CHROMA, quality));
    let basis = dct_basis();
    let (w, h) = (img.width as i64, img.height as i64);
    // Planes in YCbCr, centred on zero, 0–255 scale.
    let to_ycc = |c: [f32; 4]| {
        let (r, g, b) = (c[0].clamp(0.0, 1.0) * 255.0, c[1].clamp(0.0, 1.0) * 255.0, c[2].clamp(0.0, 1.0) * 255.0);
        [0.299 * r + 0.587 * g + 0.114 * b - 128.0, -0.168_736 * r - 0.331_264 * g + 0.5 * b, 0.5 * r - 0.418_688 * g - 0.081_312 * b]
    };
    let ycc: Vec<[f32; 3]> = img.data.iter().map(|c| to_ycc(*c)).collect();
    let at = |x: i64, y: i64| ycc[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    // Blocks sit on an absolute grid (16-pixel units when chroma is subsampled).
    let unit = if sub { 16 } else { 8 };
    let bx0 = ctx.origin[0].div_euclid(unit);
    let by0 = ctx.origin[1].div_euclid(unit);
    let bx1 = (ctx.origin[0] + w - 1).div_euclid(unit);
    let by1 = (ctx.origin[1] + h - 1).div_euclid(unit);
    let cols = (bx1 - bx0 + 1) as usize;
    let rows = (by1 - by0 + 1) as usize;
    let u = unit as usize;
    // Each macro-block is decoded into its own `unit × unit` tile of YCbCr.
    let mut tiles = vec![vec![[0.0f32; 3]; u * u]; cols * rows];
    par::rows(&mut tiles, cols, |ty, row| {
        for (tx, tile) in row.iter_mut().enumerate() {
            let x0 = (bx0 + tx as i64) * unit - ctx.origin[0];
            let y0 = (by0 + ty as i64) * unit - ctx.origin[1];
            // Luma: every 8×8 block of the unit.
            for sy in (0..u).step_by(8) {
                for sx in (0..u).step_by(8) {
                    let mut blk = [0.0f32; 64];
                    for j in 0..8 {
                        for i in 0..8 {
                            blk[j * 8 + i] = at(x0 + (sx + i) as i64, y0 + (sy + j) as i64)[0];
                        }
                    }
                    rot_block(&mut blk, &tl, &basis);
                    for j in 0..8 {
                        for i in 0..8 {
                            tile[(sy + j) * u + sx + i][0] = blk[j * 8 + i];
                        }
                    }
                }
            }
            // Chroma: one 8×8 block of 2×2 averages when subsampled, else per 8×8 block.
            for ch in 1..3 {
                if sub {
                    let mut blk = [0.0f32; 64];
                    for j in 0..8 {
                        for i in 0..8 {
                            let (px, py) = (x0 + 2 * i as i64, y0 + 2 * j as i64);
                            blk[j * 8 + i] = (at(px, py)[ch] + at(px + 1, py)[ch] + at(px, py + 1)[ch] + at(px + 1, py + 1)[ch]) * 0.25;
                        }
                    }
                    rot_block(&mut blk, &tc, &basis);
                    for j in 0..16 {
                        for i in 0..16 {
                            tile[j * u + i][ch] = blk[(j / 2) * 8 + i / 2];
                        }
                    }
                } else {
                    let mut blk = [0.0f32; 64];
                    for j in 0..8 {
                        for i in 0..8 {
                            blk[j * 8 + i] = at(x0 + i as i64, y0 + j as i64)[ch];
                        }
                    }
                    rot_block(&mut blk, &tc, &basis);
                    for j in 0..8 {
                        for i in 0..8 {
                            tile[j * u + i][ch] = blk[j * 8 + i];
                        }
                    }
                }
            }
        }
    });
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let (tx, ty) = ((ax.div_euclid(unit) - bx0) as usize, (ay.div_euclid(unit) - by0) as usize);
        let (lx, ly) = (ax.rem_euclid(unit) as usize, ay.rem_euclid(unit) as usize);
        let v = tiles[ty * cols + tx][ly * u + lx];
        let (yy, cb, cr) = (v[0] + 128.0, v[1], v[2]);
        let r = yy + 1.402 * cr;
        let g = yy - 0.344_136 * cb - 0.714_136 * cr;
        let b = yy + 1.772 * cb;
        [(r / 255.0).clamp(0.0, 1.0), (g / 255.0).clamp(0.0, 1.0), (b / 255.0).clamp(0.0, 1.0), c[3]]
    })
}

pub fn interlace(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let k = ((p.num("spacing") as f32 * ctx.scale).round().max(1.0)) as i64;
    let shift = ctx.px(p.num("shift"));
    let dim = p.f("dim");
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        if (c2.ay(y).div_euclid(k)).rem_euclid(2) == 0 {
            return c;
        }
        let q = img.sample(x as f32 + 0.5 - shift, y as f32 + 0.5);
        [q[0] * (1.0 - dim), q[1] * (1.0 - dim), q[2] * (1.0 - dim), c[3]]
    })
}

pub fn chroma_bleed(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let smear = ctx.px(p.num("amount"));
    let off = ctx.px(p.num("offset"));
    // Chroma planes (YCbCr) blurred horizontally and shifted; luma untouched.
    let chroma = map(img, |c| {
        let y = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
        [c[2] - y, c[0] - y, 0.0, 1.0]
    });
    let mut buf = chroma.data.clone();
    crate::blur::blur_rgba(&mut buf, img.width, img.height, smear.max(0.0), 0.0);
    let soft = chroma.with_data(buf);
    map_xy(img, |x, y, c| {
        let q = soft.sample(x as f32 + 0.5 - off, y as f32 + 0.5);
        let (cb, cr) = (q[0] * 1.15, q[1] * 1.15);
        let yy = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
        let r = yy + cr;
        let b = yy + cb;
        let g = (yy - 0.299 * r - 0.114 * b) / 0.587;
        [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), c[3]]
    })
}

pub fn tracking_noise(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let bands = p.f("bands");
    let jitter = ctx.px(p.num("jitter"));
    let stat = p.f("noise");
    let seed = p.int("seed") as u64 ^ ctx.seed;
    // Slots are a fixed fraction of the canvas, so the bands sit in the same places at any size.
    let slot = (ctx.canvas[1] / 22.0).max(4.0);
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (ax, ay) = (c2.ax(x), c2.ay(y));
        let s = (ay as f64 / slot).floor() as i64;
        let fy = ((ay as f64 / slot) - s as f64) as f32;
        let active = noise::rand(s, 0, seed, 61) < bands * 0.55;
        // Every line wobbles a little; lines inside an active band tear sideways.
        let mut dx = (noise::rand(ay, 0, seed, 62) - 0.5) * jitter * 0.12;
        let mut env = 0.0;
        if active {
            env = (fy * std::f32::consts::PI).sin().powf(0.6) * (0.4 + 0.6 * noise::rand(s, 0, seed, 63));
            dx += (noise::rand(ay, 1, seed, 64) - 0.5) * 2.0 * jitter * env;
        }
        let q = img.sample(x as f32 + 0.5 - dx, y as f32 + 0.5);
        if env <= 0.0 {
            return [q[0], q[1], q[2], c[3]];
        }
        // Static: bright, horizontally streaked speckle.
        let speck = noise::rand(ax.div_euclid(3), ay, seed, 65);
        let streak = smoothstep(1.0 - stat * 0.35 * env, 1.0, speck);
        let line = (1.0 - smoothstep(0.0, 0.08, fy)) * 0.6 * env;
        let lift = (streak + line).min(1.0);
        [q[0] + (0.95 - q[0]) * lift, q[1] + (0.95 - q[1]) * lift, q[2] + (0.95 - q[2]) * lift, c[3]]
    })
}

pub fn tile_slip(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let cw = ctx.px(p.num("cell")).max(2.0);
    let ch = (cw * p.f("aspect")).max(2.0);
    let amount = ctx.px(p.num("amount"));
    let density = p.f("density");
    let axis = p.text("axis").to_owned();
    let split = ctx.px(p.num("split"));
    let seed = p.int("seed") as u64 ^ ctx.seed;
    let c2 = *ctx;
    map_xy(img, move |x, y, c| {
        let (gx, gy) = ((c2.ax(x) as f32 / cw).floor() as i64, (c2.ay(y) as f32 / ch).floor() as i64);
        if noise::rand(gx, gy, seed, 71) >= density {
            return c;
        }
        let r = |s: u64| (noise::rand(gx, gy, seed, s) * 2.0 - 1.0) * amount;
        let (dx, dy) = match axis.as_str() {
            "horizontal" => (r(72).round(), 0.0),
            "vertical" => (0.0, r(73).round()),
            _ => (r(72).round(), r(73).round()),
        };
        let (sx, sy) = (x as f32 + 0.5 - dx, y as f32 + 0.5 - dy);
        let g = img.sample(sx, sy);
        if split <= 0.0 {
            return [g[0], g[1], g[2], c[3]];
        }
        let s = split * (0.5 + 0.5 * noise::rand(gx, gy, seed, 74));
        let red = img.sample(sx - s, sy);
        let blue = img.sample(sx + s, sy);
        [red[0], g[1], blue[2], c[3]]
    })
}

pub fn echo(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let copies = p.int("copies").clamp(1, 12) as usize;
    let dist = ctx.px(p.num("distance"));
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let decay = p.f("decay");
    let mode = p.text("mode").to_owned();
    let step = p.f("hue_step").to_radians();
    map_xy(img, move |x, y, c| {
        let mut out = [c[0], c[1], c[2]];
        let (mut acc, mut wsum) = ([c[0], c[1], c[2]], 1.0f32);
        let mut w = 1.0f32;
        for k in 1..=copies {
            w *= decay;
            let t = k as f32 * dist;
            let q = img.sample(x as f32 + 0.5 - cs * t, y as f32 + 0.5 - sn * t);
            // Each copy can turn a little further round the colour wheel.
            let q = if step != 0.0 {
                let lab = rgb_to_oklab(q);
                let (s, co) = (step * k as f32).sin_cos();
                let r = oklab_to_rgb([lab[0], lab[1] * co - lab[2] * s, lab[1] * s + lab[2] * co], q[3]);
                [r[0], r[1], r[2]]
            } else {
                [q[0], q[1], q[2]]
            };
            for i in 0..3 {
                match mode.as_str() {
                    "screen" => out[i] = 1.0 - (1.0 - out[i]) * (1.0 - q[i] * w),
                    "average" => acc[i] += q[i] * w,
                    "darken" => out[i] = out[i].min(mix(out[i], q[i], w)),
                    _ => out[i] = out[i].max(mix(out[i], q[i], w)),
                }
            }
            wsum += w;
        }
        if mode == "average" {
            out = acc.map(|v| v / wsum);
        }
        [out[0], out[1], out[2], c[3]]
    })
}

pub fn tone_displace(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let amount = ctx.px(p.num("amount"));
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let source = p.text("source").to_owned();
    let (w, h) = (img.width, img.height);
    let mut m: Vec<f32> = img
        .data
        .iter()
        .map(|c| match source.as_str() {
            "red" => c[0],
            "green" => c[1],
            "blue" => c[2],
            "saturation" => rgb_to_hsl(*c)[1],
            _ => luma(*c),
        })
        .collect();
    crate::blur::blur_plane(&mut m, w, h, ctx.px(p.num("smooth")));
    map_xy(img, move |x, y, c| {
        let d = (m[y * w + x].clamp(0.0, 1.0) - 0.5) * 2.0 * amount;
        let q = img.sample(x as f32 + 0.5 - cs * d, y as f32 + 0.5 - sn * d);
        [q[0], q[1], q[2], c[3]]
    })
}
