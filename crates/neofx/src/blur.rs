//! Blurs: Gaussian (exact kernel for small radii, three box passes for large ones, so the cost does
//! not grow with the radius), plus directional line blurs.
//!
//! Colour is blurred premultiplied by alpha, so transparent pixels never bleed their (meaningless)
//! colour into opaque ones.

use crate::image::Image;
use crate::par;

/// A Gaussian blur of an RGBA image with standard deviation `sigma` (buffer pixels).
pub fn gaussian(img: &Image, sigma: f32) -> Image {
    if sigma.is_nan() || sigma <= 0.05 || img.is_empty() {
        return img.clone();
    }
    let (w, h) = (img.width, img.height);
    let mut buf: Vec<[f32; 4]> = img.data.iter().map(|p| [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]).collect();
    blur_rgba(&mut buf, w, h, sigma, sigma);
    let data = buf.iter().map(|p| if p[3] > 1e-6 { [p[0] / p[3], p[1] / p[3], p[2] / p[3], p[3]] } else { [0.0, 0.0, 0.0, 0.0] }).collect();
    img.with_data(data)
}

/// A Gaussian blur of an opaque-colour working buffer (no alpha handling), separate x/y sigmas.
pub fn blur_rgba(buf: &mut Vec<[f32; 4]>, w: usize, h: usize, sx: f32, sy: f32) {
    if sx > 0.05 {
        pass_rows(buf, w, sx);
    }
    if sy > 0.05 {
        let mut t = transpose(buf, w, h);
        pass_rows(&mut t, h, sy);
        *buf = transpose(&t, h, w);
    }
}

/// A Gaussian blur of one channel: the same arithmetic as [`blur_rgba`] on a single lane, so the
/// result equals blurring that channel of an RGBA buffer, at a quarter of the cost.
pub fn blur_plane(buf: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma.is_nan() || sigma <= 0.05 || buf.is_empty() || w * h != buf.len() {
        return;
    }
    plane_rows(buf, w, sigma);
    let mut t = transpose(buf, w, h);
    plane_rows(&mut t, h, sigma);
    buf.copy_from_slice(&transpose(&t, h, w));
}

fn plane_rows(buf: &mut [f32], w: usize, sigma: f32) {
    if w == 0 {
        return;
    }
    if sigma < 2.5 {
        let kernel = gauss_kernel(sigma);
        par::rows(buf, w, |_, row| {
            let n = row.len() as isize;
            let r = (kernel.len() / 2) as isize;
            let src = row.to_vec();
            for (x, out) in row.iter_mut().enumerate() {
                let mut acc = 0.0f32;
                for (i, k) in kernel.iter().enumerate() {
                    acc += src[(x as isize + i as isize - r).clamp(0, n - 1) as usize] * k;
                }
                *out = acc;
            }
        });
    } else {
        let boxes = boxes_for_gauss(sigma, 3);
        par::rows(buf, w, |_, row| {
            let mut tmp = row.to_vec();
            for r in &boxes {
                plane_box_row(&tmp, row, *r);
                tmp.copy_from_slice(row);
            }
        });
    }
}

fn plane_box_row(src: &[f32], dst: &mut [f32], r: usize) {
    let n = src.len();
    if r == 0 || n == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let ri = r as isize;
    let at = |i: isize| f64::from(src[i.clamp(0, n as isize - 1) as usize]);
    let inv = 1.0 / (2 * r + 1) as f64;
    let mut acc: f64 = (-ri..=ri).map(at).sum();
    for (x, d) in dst.iter_mut().enumerate() {
        *d = (acc * inv) as f32;
        acc += at(x as isize + ri + 1) - at(x as isize - ri);
    }
}

fn transpose<T: Copy + Default + Send + Sync>(src: &[T], w: usize, h: usize) -> Vec<T> {
    let mut out = vec![T::default(); w * h];
    // Rows of the output are columns of the input.
    par::rows(&mut out, h, |x, row| {
        for (y, v) in row.iter_mut().enumerate() {
            *v = src[y * w + x];
        }
    });
    out
}

fn pass_rows(buf: &mut [[f32; 4]], w: usize, sigma: f32) {
    if w == 0 {
        return;
    }
    if sigma < 2.5 {
        let kernel = gauss_kernel(sigma);
        par::rows(buf, w, |_, row| convolve_row(row, &kernel));
    } else {
        let boxes = boxes_for_gauss(sigma, 3);
        par::rows(buf, w, |_, row| {
            let mut tmp = row.to_vec();
            for r in &boxes {
                box_row(&tmp, row, *r);
                tmp.copy_from_slice(row);
            }
        });
    }
}

fn gauss_kernel(sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil().max(1.0) as usize;
    let mut k: Vec<f32> = (0..=2 * r).map(|i| (-((i as f32 - r as f32).powi(2)) / (2.0 * sigma * sigma)).exp()).collect();
    let s: f32 = k.iter().sum();
    for v in &mut k {
        *v /= s;
    }
    k
}

fn convolve_row(row: &mut [[f32; 4]], k: &[f32]) {
    let n = row.len() as isize;
    let r = (k.len() / 2) as isize;
    let src = row.to_vec();
    for (x, out) in row.iter_mut().enumerate() {
        let mut acc = [0.0f32; 4];
        for (i, w) in k.iter().enumerate() {
            let sx = (x as isize + i as isize - r).clamp(0, n - 1) as usize;
            let p = src[sx];
            for c in 0..4 {
                acc[c] += p[c] * w;
            }
        }
        *out = acc;
    }
}

/// Box radii whose successive application approximates a Gaussian of `sigma`.
fn boxes_for_gauss(sigma: f32, n: usize) -> Vec<usize> {
    let nf = n as f32;
    let w_ideal = (12.0 * sigma * sigma / nf + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - nf * (wl * wl) as f32 - 4.0 * nf * wl as f32 - 3.0 * nf) / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round() as i64;
    (0..n as i64).map(|i| (((if i < m { wl } else { wu }) - 1) / 2).max(0) as usize).collect()
}

fn box_row(src: &[[f32; 4]], dst: &mut [[f32; 4]], r: usize) {
    let n = src.len();
    if r == 0 || n == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let ri = r as isize;
    let at = |i: isize| src[i.clamp(0, n as isize - 1) as usize];
    let inv = 1.0 / (2 * r + 1) as f64;
    // A running sum in f64: its rounding no longer depends on where the row starts, so a band
    // rendered on its own matches the same pixels of the whole picture.
    let mut acc = [0.0f64; 4];
    for i in -ri..=ri {
        let p = at(i);
        for c in 0..4 {
            acc[c] += f64::from(p[c]);
        }
    }
    for (x, d) in dst.iter_mut().enumerate() {
        *d = [(acc[0] * inv) as f32, (acc[1] * inv) as f32, (acc[2] * inv) as f32, (acc[3] * inv) as f32];
        let add = at(x as isize + ri + 1);
        let sub = at(x as isize - ri);
        for c in 0..4 {
            acc[c] += f64::from(add[c]) - f64::from(sub[c]);
        }
    }
}

/// Averages `taps` samples along the direction `(dx, dy)` (a unit vector) over `length` buffer
/// pixels centred on each pixel: a motion blur.
pub fn line(img: &Image, dx: f32, dy: f32, length: f32) -> Image {
    if length < 0.5 {
        return img.clone();
    }
    let taps = (length.ceil() as usize).clamp(2, 256);
    let w = img.width;
    let data = par::build(w, img.height, [0.0f32; 4], |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let mut acc = [0.0f32; 4];
            for t in 0..taps {
                let s = (t as f32 / (taps - 1) as f32 - 0.5) * length;
                let p = img.sample(x as f32 + 0.5 + dx * s, y as f32 + 0.5 + dy * s);
                acc[0] += p[0] * p[3];
                acc[1] += p[1] * p[3];
                acc[2] += p[2] * p[3];
                acc[3] += p[3];
            }
            let a = acc[3];
            *out = if a > 1e-6 { [acc[0] / a, acc[1] / a, acc[2] / a, a / taps as f32] } else { [0.0; 4] };
        }
    });
    img.with_data(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_preserves_flat_areas_and_softens_edges() {
        let mut img = Image::filled(64, 8, [0.0, 0.0, 0.0, 1.0]);
        for y in 0..8 {
            for x in 32..64 {
                img.data[y * 64 + x] = [1.0, 1.0, 1.0, 1.0];
            }
        }
        for sigma in [1.0, 6.0] {
            let b = gaussian(&img, sigma);
            assert!(b.data[4 * 64].iter().take(3).all(|c| c.abs() < 1e-4), "flat dark area stays dark");
            let edge = b.data[4 * 64 + 31][0];
            assert!(edge > 0.05 && edge < 0.6, "edge is softened at sigma {sigma}: {edge}");
        }
    }

    #[test]
    fn a_plane_blurs_exactly_like_one_channel_of_a_colour_buffer() {
        let (w, h) = (37usize, 23usize);
        let plane: Vec<f32> = (0..w * h).map(|i| ((i * 7919) % 101) as f32 / 100.0).collect();
        for sigma in [0.8f32, 2.0, 6.5] {
            let mut a = plane.clone();
            blur_plane(&mut a, w, h, sigma);
            let mut b: Vec<[f32; 4]> = plane.iter().map(|v| [*v, 0.0, 0.0, 0.0]).collect();
            blur_rgba(&mut b, w, h, sigma, sigma);
            assert!(a.iter().zip(&b).all(|(x, y)| *x == y[0]), "sigma {sigma}: the plane and the colour blur differ");
        }
    }
}
