//! Cut-out kernels: what stands behind the subject. A new background, a graphic shape, a window it
//! steps out of, a lens blur.

use super::cutout::{Cut, Rgb, between, cover, matched, over, shadow_of};
use crate::blur::blur_rgba;
use crate::color::{luma, mix, smoothstep, to_linear, to_srgb};
use crate::image::{Ctx, Image};
use crate::matte::{background_colors, resize};
use crate::{noise, par};
use neodag::Params;

/// A tiny random offset that keeps smooth gradients from showing steps in an eight-bit file.
fn dither(x: usize, y: usize) -> f32 {
    (noise::rand(x as i64, y as i64, 0x5eed, 31) - 0.5) / 255.0
}

/// Coverage of a halftone dot: `u, v` in cells, `size` 0 (none) to 1 (they just merge).
fn dot(u: f32, v: f32, cell: f32, size: f32) -> f32 {
    let (du, dv) = (u - u.floor() - 0.5, v - v.floor() - 0.5);
    let r = size * 0.72;
    if r <= 0.02 {
        return 0.0;
    }
    cover((du.hypot(dv) - r) * cell)
}

/// Coverage of stripes `cell` pixels apart, half of them painted.
fn stripe(u: f32, cell: f32) -> f32 {
    let t = u - u.floor();
    cover(((t - 0.5).abs() - 0.25) * cell)
}

pub fn backdrop(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let Some(ext) = cut.matte.extent() else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let mut colors = [p.color("color"), p.color("color2")];
    matched(img, p, &mut colors);
    let [c1, c2] = colors;
    let size = ctx.px(p.num("size")).max(2.0);
    let (sn, cs) = p.f("angle").to_radians().sin_cos();
    let (shade, keep) = (p.f("shade"), p.f("keep"));
    let trim = ctx.px(p.num("trim"));
    let matte = if trim > 0.05 { std::sync::Arc::new(cut.matte.shaped(-trim, 0.0)) } else { cut.matte.clone() };
    let own = cut.colors(img);
    let style = p.text("style").to_owned();
    let around = (style == "blurred").then(|| {
        let mut b = background_colors(&img.data, &cut.matte);
        blur_rgba(&mut b, w, h, size * 0.35, size * 0.35);
        b
    });
    // The light and the rays centre on the upper part of the subject, where a face would be.
    let heart = [ext.centre[0], ext.y0 + ext.height().min(ext.width() * 1.4) * 0.45];
    let half = (w as f32).hypot(h as f32) * 0.5;
    // The gradient runs from corner to corner whatever its angle.
    let run = (w as f32 * cs.abs() + h as f32 * sn.abs()).max(1.0);
    let rays = (std::f32::consts::PI * ctx.px(1000.0) / size).round().clamp(3.0, 120.0);
    let line = (size * 0.045).max(ctx.px(1.2));
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (rx, ry) = (px - w as f32 * 0.5, py - h as f32 * 0.5);
            let (u, v) = (rx * cs + ry * sn, -rx * sn + ry * cs);
            let (hx, hy) = (px - heart[0], py - heart[1]);
            let far = hx.hypot(hy) / half;
            let mut c: Rgb = match style.as_str() {
                "gradient" => between(c1, c2, (u / run + 0.5).clamp(0.0, 1.0)),
                "spotlight" => between(c1, c2, smoothstep(0.12, 1.0, far)),
                "sun rays" => {
                    let a = (hy.atan2(hx) + p.f("angle").to_radians()) / std::f32::consts::TAU * rays;
                    let cell = hx.hypot(hy) * std::f32::consts::TAU / rays;
                    between(c1, c2, stripe(a, cell))
                }
                "dots" => {
                    // Dots that grow across the page, as in a printed poster.
                    let t = (v / (w as f32 * sn.abs() + h as f32 * cs.abs()).max(1.0) + 0.5).clamp(0.0, 1.0);
                    between(c1, c2, dot(u / size * 2.0, v / size * 2.0, size * 0.5, 0.12 + 0.86 * t))
                }
                "grid" => {
                    let (a, b) = (rx / size, ry / size);
                    let near = |t: f32| (t - t.round()).abs() * size;
                    between(c1, c2, cover(near(a).min(near(b)) - line * 0.5))
                }
                "stripes" => between(c1, c2, stripe(u / size, size)),
                "blurred" => around.as_ref().map_or(c1, |b| [b[i][0], b[i][1], b[i][2]]),
                _ => c1,
            };
            if shade > 0.0 {
                let dark = 1.0 - shade * 0.8 * smoothstep(0.25, 1.25, far);
                // A lamp on the wall behind the subject, and less of it towards the corners.
                let lamp = shade * 0.22 * (1.0 - smoothstep(0.0, 0.7, far));
                c = c.map(|k| to_srgb(to_linear(k) * dark * dark * (1.0 + lamp)));
            }
            if keep > 0.0 {
                // The old background as light and shade on the new one.
                let l = to_linear(luma(img.data[i]));
                let g = mix(1.0, 0.18 + 1.75 * l.sqrt() * l.sqrt().max(0.2), keep);
                c = c.map(|k| to_srgb((to_linear(k) * g).min(1.0)));
            }
            let d = dither(x, y);
            let f = own[i];
            *o = over([c[0] + d, c[1] + d, c[2] + d, 1.0], [f[0], f[1], f[2]], matte.data[i] * f[3]);
        }
    });
    img.with_data(data)
}

pub fn shape_behind(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let Some(ext) = cut.matte.extent() else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let mut colors = [p.color("color"), p.color("color2")];
    matched(img, p, &mut colors);
    let [c1, c2] = colors;
    // As big as the subject, but not so big that it no longer reads as a shape.
    let base = (ext.width() * ext.height()).sqrt() * 0.62;
    let r = base.clamp(ctx.px(120.0), ctx.px(430.0)) * p.f("size");
    // Behind the upper part of a standing subject, because a halo belongs to the head and not to the
    // belt, and not cut off by the top of the picture where there is room below.
    let middle = (ext.y0 + ext.height().min(ext.width() * 1.3) * 0.5 + p.f("y") * r).max((r + ctx.px(24.0)).min(h as f32 * 0.5));
    let centre = [ext.centre[0] + p.f("x") * r, if p.f("y") < -0.4 { middle.min(ext.y0 + r * (1.0 + p.f("y"))) } else { middle }];
    // An arch is a niche: it reaches down to where the subject stands.
    let floor = r.max(ext.y1 - centre[1]);
    let (sn, cs) = p.f("turn").to_radians().sin_cos();
    let shape = p.text("shape").to_owned();
    let fill = p.text("fill").to_owned();
    let cell = ctx.px(p.num("pattern")).max(1.5);
    let own = cut.colors(img);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let (dx, dy) = (x as f32 + 0.5 - centre[0], y as f32 + 0.5 - centre[1]);
            let (qx, qy) = (dx * cs + dy * sn, -dx * sn + dy * cs);
            let len = qx.hypot(qy);
            let around = || qy.atan2(qx);
            // Signed distance to the shape's edge.
            let d = match shape.as_str() {
                "ring" => (len - r * 0.86).abs() - r * 0.14,
                "arch" => {
                    let a = r * 0.74;
                    let top = -r + a;
                    if qy < top { qx.hypot(qy - top) - a } else { (qx.abs() - a).max(qy - floor) }
                }
                "square" => qx.abs().max(qy.abs()) - r * 0.88,
                "diamond" => (qx.abs() + qy.abs()) * std::f32::consts::FRAC_1_SQRT_2 - r * 0.8,
                "burst" => {
                    let t = around() / std::f32::consts::TAU * 22.0;
                    let tooth = 1.0 - 2.0 * (t - t.floor() - 0.5).abs();
                    (len - r * (0.84 + 0.2 * tooth)) * 0.62
                }
                "blob" => {
                    let a = around();
                    let lobe = 0.1 * (2.0 * a + 0.7).sin() + 0.075 * (3.0 * a + 2.1).sin() + 0.03 * (5.0 * a + 4.0).sin();
                    (len - r * (0.95 + lobe)) * 0.95
                }
                "retro sun" => {
                    // Gaps that open up towards the horizon.
                    let step = r * 0.165;
                    let t = (qy + r * 0.12) / step;
                    let gap = if t > 0.0 {
                        let k = t.floor();
                        let open = (0.1 + 0.085 * k).min(0.8) * 0.5;
                        ((t - k - 0.5).abs() - open) * step
                    } else {
                        f32::MAX
                    };
                    (len - r).max(-gap)
                }
                _ => len - r,
            };
            let a = cover(d);
            let mut c = img.data[i];
            if a > 0.0 {
                let along = (qy / (2.0 * r) + 0.5).clamp(0.0, 1.0);
                let paint = match (shape.as_str(), fill.as_str()) {
                    ("retro sun", _) | (_, "gradient") => between(c1, c2, along).map(|k| k + dither(x, y)),
                    (_, "dots") => {
                        let (u, v) =
                            ((qx + qy) * std::f32::consts::FRAC_1_SQRT_2 / cell, (qy - qx) * std::f32::consts::FRAC_1_SQRT_2 / cell);
                        between(c1, c2, dot(u, v, cell, 0.1 + 0.85 * along))
                    }
                    (_, "stripes") => between(c1, c2, stripe((qx + qy) * std::f32::consts::FRAC_1_SQRT_2 / cell, cell)),
                    _ => c1,
                };
                c = over(c, paint, a);
            }
            let f = own[i];
            *o = over(c, [f[0], f[1], f[2]], cut.matte.data[i] * f[3]);
        }
    });
    img.with_data(data)
}

pub fn pop_out(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let Some(ext) = cut.matte.extent() else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let mut pages = [p.color("paper")];
    matched(img, p, &mut pages);
    let edge = p.color("border_color");
    let border = ctx.px(p.num("border"));
    let margin = border + ctx.px(26.0);
    let (fw, fh) = (w as f32, h as f32);
    let shape = p.text("shape").to_owned();
    // The window: its top crosses the subject, its foot is below the subject or near the frame's.
    let top = (ext.y0 + p.f("rise") * ext.height()).min(fh * 0.8).max(margin);
    let foot = (ext.y1 + ext.height() * 0.05).min(fh - margin).max(top + ctx.px(60.0));
    let tall = foot - top;
    let wide = (ext.width() * p.f("width")).max(tall * 0.62).min(fw - 2.0 * margin).max(1.0);
    let circle = shape == "circle";
    let half = if circle { [(wide * 0.5).min(tall * 0.5); 2] } else { [wide * 0.5, tall * 0.5] };
    let middle = (ext.x0 + ext.x1) * 0.5;
    let centre = [
        middle.clamp(half[0] + margin, (fw - half[0] - margin).max(half[0] + margin)),
        if circle { top + half[1] } else { (top + foot) * 0.5 },
    ];
    let corner = ctx.px(p.num("corner")).min(half[0]).min(half[1]).max(0.0);
    let window = |x: f32, y: f32| -> f32 {
        let (qx, qy) = (x - centre[0], y - centre[1]);
        match shape.as_str() {
            "circle" => qx.hypot(qy) - half[0],
            "arch" => {
                let a = half[0].min(2.0 * half[1]);
                let spring = -half[1] + a;
                if qy < spring { qx.hypot(qy - spring) - a } else { (qx.abs() - half[0]).max(qy - half[1]) }
            }
            _ => {
                let (ax, ay) = (qx.abs() - half[0] + corner, qy.abs() - half[1] + corner);
                ax.max(0.0).hypot(ay.max(0.0)) + ax.max(ay).min(0.0) - corner
            }
        }
    };
    // Where the subject may leave the window: anywhere above its foot. In a round window the
    // lower half holds it, and above the middle it goes straight up.
    let free = |x: f32, y: f32| -> f32 {
        if circle {
            if y < centre[1] { (x - centre[0]).abs() - half[0] } else { window(x, y) }
        } else {
            (y - (centre[1] + half[1])).max(f32::MIN)
        }
    };
    let dark = p.f("shadow");
    let plane = |f: &(dyn Fn(f32, f32, usize) -> f32 + Sync)| -> Vec<f32> {
        par::build(w, h, 0.0f32, |y, row| {
            for (x, o) in row.iter_mut().enumerate() {
                *o = f(x as f32 + 0.5, y as f32 + 0.5, y * w + x);
            }
        })
    };
    let figure = plane(&|x, y, i| cut.matte.data[i] * cover(free(x, y)));
    let shadows = (dark > 0.0).then(|| {
        let card = plane(&|x, y, _| cover(window(x, y) - border));
        (
            shadow_of(&card, w, h, 0.0, ctx.px(12.0), ctx.px(16.0) + 0.4),
            shadow_of(&figure, w, h, ctx.px(3.0), ctx.px(9.0), ctx.px(9.0) + 0.4),
        )
    });
    let own = cut.colors(img);
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let d = window(x as f32 + 0.5, y as f32 + 0.5);
            let mut c = over([0.0; 4], pages[0], 1.0);
            if let Some((card, _)) = &shadows {
                c = over(c, [0.03, 0.02, 0.05], card[i] * 0.6 * dark);
            }
            c = over(c, edge, cover(d - border));
            let inside = cover(d);
            if let Some((_, body)) = &shadows {
                c = over(c, [0.03, 0.02, 0.05], body[i] * 0.55 * dark);
            }
            let q = img.data[i];
            c = over(c, [q[0], q[1], q[2]], inside * q[3]);
            let f = own[i];
            *o = over(c, [f[0], f[1], f[2]], figure[i] * f[3]);
        }
    });
    img.with_data(data)
}

/// Averages `buf` over a disc of radius `r` pixels, weighted by the fourth channel.
fn disc_blur(buf: &[[f32; 4]], w: usize, h: usize, r: f32) -> Vec<[f32; 4]> {
    if r < 0.4 {
        return buf.to_vec();
    }
    // Running sums along each row make a chord of the disc cost the same however long it is.
    let sums = par::build(w + 1, h, [0.0f32; 4], |y, row| {
        let mut acc = [0.0f64; 4];
        for x in 0..w {
            let q = buf[y * w + x];
            for k in 0..3 {
                acc[k] += f64::from(q[k] * q[3]);
            }
            acc[3] += f64::from(q[3]);
            row[x + 1] = acc.map(|v| v as f32);
        }
    });
    let reach = r.ceil() as isize;
    let chords: Vec<(isize, f32)> =
        (-reach..=reach).filter_map(|dy| (r * r - (dy * dy) as f32 > 0.0).then(|| (dy, (r * r - (dy * dy) as f32).sqrt()))).collect();
    let upto = |y: usize, x: f32| -> [f32; 4] {
        let x = x.clamp(0.0, w as f32);
        let i = (x as usize).min(w - 1);
        let t = x - i as f32;
        let (a, b) = (sums[y * (w + 1) + i], sums[y * (w + 1) + i + 1]);
        [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t)
    };
    par::build(w, h, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let mut acc = [0.0f32; 4];
            for (dy, half) in &chords {
                let sy = y as isize + dy;
                if sy < 0 || sy >= h as isize {
                    continue;
                }
                let m = x as f32 + 0.5;
                let (a, b) = (upto(sy as usize, m - half), upto(sy as usize, m + half));
                for k in 0..4 {
                    acc[k] += b[k] - a[k];
                }
            }
            let n = acc[3].max(1e-6);
            *o = [acc[0] / n, acc[1] / n, acc[2] / n, 1.0];
        }
    })
}

/// A disc blur of any size: large ones are done on a smaller picture, where they look the same.
fn lens(buf: &[[f32; 4]], w: usize, h: usize, r: f32) -> Vec<[f32; 4]> {
    let by = (r / 18.0).max(1.0);
    if by < 1.3 {
        return disc_blur(buf, w, h, r);
    }
    let (sw, sh) = (((w as f32 / by) as usize).max(8), ((h as f32 / by) as usize).max(8));
    let planes: Vec<Vec<f32>> = (0..4)
        .map(|k| {
            // Weighted by the fourth channel, so what is masked out stays out.
            let p: Vec<f32> = buf.iter().map(|q| if k < 3 { q[k] * q[3] } else { q[3] }).collect();
            resize(&p, w, h, sw, sh)
        })
        .collect();
    let small: Vec<[f32; 4]> = (0..sw * sh)
        .map(|i| {
            let a = planes[3][i].max(1e-6);
            [planes[0][i] / a, planes[1][i] / a, planes[2][i] / a, planes[3][i]]
        })
        .collect();
    let soft = disc_blur(&small, sw, sh, r * sw as f32 / w as f32);
    let up: Vec<Vec<f32>> = (0..3).map(|k| resize(&soft.iter().map(|q| q[k]).collect::<Vec<_>>(), sw, sh, w, h)).collect();
    (0..w * h).map(|i| [up[0][i], up[1][i], up[2][i], 1.0]).collect()
}

pub fn portrait_blur(img: &Image, p: &Params, ctx: &Ctx) -> Image {
    let Some(cut) = Cut::of(img) else { return img.clone() };
    let Some(ext) = cut.matte.extent() else { return img.clone() };
    let (w, h) = (cut.w, cut.h);
    let r = ctx.px(p.num("amount"));
    if r < 0.4 {
        return img.clone();
    }
    let glow = p.f("highlights");
    // Only a subject whose feet are in the picture stands on ground that can be seen.
    let foot = ext.y1;
    let ground = if foot < h as f32 * 0.985 { p.f("ground") } else { 0.0 };
    let filled = background_colors(&img.data, &cut.matte);
    // In linear light, with small bright spots lifted above white: that is what makes discs of them.
    let scene: Vec<[f32; 4]> = filled
        .iter()
        .zip(&cut.matte.data)
        .map(|(q, a)| {
            let c = [0, 1, 2].map(|k| to_linear(q[k]));
            let top = c[0].max(c[1]).max(c[2]);
            let lift = 1.0 + glow * 7.0 * smoothstep(0.55, 1.0, top);
            // What is behind the subject is a guess; it counts for little next to what is seen.
            [c[0] * lift, c[1] * lift, c[2] * lift, (1.0 - a).max(0.04)]
        })
        .collect();
    let levels: Vec<Vec<[f32; 4]>> = if ground > 0.0 {
        vec![lens(&scene, w, h, r * 0.2), lens(&scene, w, h, r * 0.5), lens(&scene, w, h, r)]
    } else {
        vec![lens(&scene, w, h, r)]
    };
    let own = cut.colors(img);
    let tall = ext.height().max(ctx.px(80.0));
    let tone = |v: f32| if v <= 0.8 { v } else { 0.8 + 0.2 * (1.0 - (-(v - 0.8) / 0.2).exp()) };
    let data = par::build(w, h, [0.0f32; 4], |y, row| {
        // The ground recedes from the subject's feet; the blur grows with it.
        let off = (y as f32 + 0.5 - foot) / tall;
        let away = if off < 0.0 { smoothstep(0.0, 0.25 + 0.6 * ground, -off) } else { smoothstep(0.0, 0.2 + 0.5 * ground, off) };
        let blur = if ground > 0.0 { mix(1.0, away, ground.sqrt()) } else { 1.0 };
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let c = if let [near, middle, far] = levels.as_slice() {
                let sharp = scene[i];
                // Between the blurs of radius 0, 0.2, 0.5 and 1.
                let (a, b, t) = if blur < 0.2 {
                    (&sharp, &near[i], blur / 0.2)
                } else if blur < 0.5 {
                    (&near[i], &middle[i], (blur - 0.2) / 0.3)
                } else {
                    (&middle[i], &far[i], (blur - 0.5) / 0.5)
                };
                [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
            } else {
                let q = levels[0][i];
                [q[0], q[1], q[2]]
            };
            let c = c.map(|v| to_srgb(tone(v)));
            let f = own[i];
            *o = over([c[0], c[1], c[2], img.data[i][3]], [f[0], f[1], f[2]], cut.matte.data[i] * f[3]);
        }
    });
    img.with_data(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_blur_spreads_a_dot_into_an_even_disc() {
        let (w, h) = (61, 61);
        let mut buf = vec![[0.0f32, 0.0, 0.0, 1.0]; w * h];
        buf[30 * w + 30] = [1.0, 1.0, 1.0, 1.0];
        let out = disc_blur(&buf, w, h, 10.0);
        let sum: f32 = out.iter().map(|p| p[0]).sum();
        assert!((sum - 1.0).abs() < 0.02, "{sum}");
        assert!((out[30 * w + 24][0] - out[30 * w + 30][0]).abs() < 1e-4);
        assert_eq!(out[30 * w + 45][0], 0.0);
    }

    #[test]
    fn large_blurs_done_small_look_like_the_real_one() {
        let (w, h) = (200, 160);
        let buf: Vec<[f32; 4]> = (0..w * h)
            .map(|i| {
                let v = if (i % w / 25 + i / w / 25) % 2 == 0 { 0.9 } else { 0.1 };
                [v, v, v, 1.0]
            })
            .collect();
        let (a, b) = (lens(&buf, w, h, 40.0), disc_blur(&buf, w, h, 40.0));
        let worst = a.iter().zip(&b).map(|(p, q)| (p[0] - q[0]).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.04, "{worst}");
    }
}
