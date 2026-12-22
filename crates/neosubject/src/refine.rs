//! Making a found subject follow the picture's edges at full size.
//!
//! The finders work on a smaller copy. Enlarging their answer would give soft, wandering edges, so
//! this uses the picture itself as the guide: around the outline, coverage becomes a locally linear
//! function of the picture's colours, which follows hair and fur the finder only saw as a blur.

use neofx::Image;
use neofx::matte::resize;
use rayon::prelude::*;

/// The longest side of the copy the guide is fitted on.
const WORK: usize = 1024;

/// A box average with radius `r`, edges averaged over what is there.
pub(crate) fn box_mean(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut rows = vec![0.0f32; w * h];
    rows.par_chunks_mut(w.max(1)).zip(src.par_chunks(w.max(1))).for_each(|(out, row)| {
        let mut sum = vec![0.0f64; w + 1];
        for (x, v) in row.iter().enumerate() {
            sum[x + 1] = sum[x] + f64::from(*v);
        }
        for (x, o) in out.iter_mut().enumerate() {
            let (lo, hi) = (x.saturating_sub(r), (x + r + 1).min(w));
            *o = ((sum[hi] - sum[lo]) / (hi - lo) as f64) as f32;
        }
    });
    // Down the columns with one running sum per column.
    let mut out = vec![0.0f32; w * h];
    let mut sum = vec![0.0f64; w];
    let add = |sum: &mut [f64], y: usize, k: f64| {
        for (s, v) in sum.iter_mut().zip(&rows[y * w..(y + 1) * w]) {
            *s += k * f64::from(*v);
        }
    };
    for y in 0..r.min(h) {
        add(&mut sum, y, 1.0);
    }
    for y in 0..h {
        if y + r < h {
            add(&mut sum, y + r, 1.0);
        }
        if y > r {
            add(&mut sum, y - r - 1, -1.0);
        }
        let n = ((y + r + 1).min(h) - y.saturating_sub(r)) as f64;
        for (o, s) in out[y * w..(y + 1) * w].iter_mut().zip(&sum) {
            *o = (*s / n) as f32;
        }
    }
    out
}

/// Brings `alpha` (`aw × ah`, 0 to 1) to the size of `img`, its edges following the picture's.
///
/// `radius` is how far around the outline to look, in pixels of a copy [`WORK`] pixels long, and
/// `trust` how closely to follow the picture's colours (smaller values follow more).
///
/// The method is the guided filter with a colour guide (K. He, J. Sun and X. Tang, "Guided Image
/// Filtering", PAMI 2013), fitted on a smaller copy and applied at full size (K. He and J. Sun,
/// "Fast Guided Filter", 2015).
pub(crate) fn refine(img: &Image, alpha: &[f32], aw: usize, ah: usize, radius: usize, trust: f32) -> Vec<f32> {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 || aw == 0 || ah == 0 {
        return Vec::new();
    }
    let by = (w.max(h) as f32 / WORK as f32).max(1.0);
    let (sw, sh) = (((w as f32 / by).round() as usize).max(1), ((h as f32 / by).round() as usize).max(1));
    let n = sw * sh;
    let guide: Vec<Vec<f32>> =
        (0..3).map(|c| resize(&img.data.iter().map(|p| p[c].clamp(0.0, 1.0)).collect::<Vec<_>>(), w, h, sw, sh)).collect();
    let p = resize(alpha, aw, ah, sw, sh);
    let mean = |v: &[f32]| box_mean(v, sw, sh, radius);
    let times = |a: &[f32], b: &[f32]| -> Vec<f32> { a.iter().zip(b).map(|(a, b)| a * b).collect() };
    let mg: Vec<Vec<f32>> = guide.iter().map(|g| mean(g)).collect();
    let mp = mean(&p);
    let mgp: Vec<Vec<f32>> = guide.iter().map(|g| mean(&times(g, &p))).collect();
    // The six different entries of the symmetric covariance matrix.
    const PAIRS: [(usize, usize); 6] = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)];
    let mgg: Vec<Vec<f32>> = PAIRS.iter().map(|(a, b)| mean(&times(&guide[*a], &guide[*b]))).collect();
    let fit: Vec<[f32; 4]> = (0..n)
        .into_par_iter()
        .map(|i| {
            let m = [mg[0][i], mg[1][i], mg[2][i]];
            let s: Vec<f32> =
                PAIRS.iter().enumerate().map(|(k, (a, b))| mgg[k][i] - m[*a] * m[*b] + if a == b { trust } else { 0.0 }).collect();
            let c = [0, 1, 2].map(|k| mgp[k][i] - m[k] * mp[i]);
            let (a11, a12, a13, a22, a23, a33) = (s[0], s[1], s[2], s[3], s[4], s[5]);
            let (c11, c12, c13) = (a22 * a33 - a23 * a23, a13 * a23 - a12 * a33, a12 * a23 - a13 * a22);
            let det = a11 * c11 + a12 * c12 + a13 * c13;
            if det.abs() < 1e-14 {
                return [0.0, 0.0, 0.0, mp[i]];
            }
            let (c22, c23, c33) = (a11 * a33 - a13 * a13, a12 * a13 - a11 * a23, a11 * a22 - a12 * a12);
            let a = [
                (c11 * c[0] + c12 * c[1] + c13 * c[2]) / det,
                (c12 * c[0] + c22 * c[1] + c23 * c[2]) / det,
                (c13 * c[0] + c23 * c[1] + c33 * c[2]) / det,
            ];
            [a[0], a[1], a[2], mp[i] - a[0] * m[0] - a[1] * m[1] - a[2] * m[2]]
        })
        .collect();
    let lines: Vec<Vec<f32>> = (0..4).map(|k| resize(&mean(&fit.iter().map(|f| f[k]).collect::<Vec<_>>()), sw, sh, w, h)).collect();
    // Only around the outline. Well inside or outside, the picture's own texture has no say.
    let near = resize(&mean(&p), sw, sh, w, h);
    let coarse = resize(alpha, aw, ah, w, h);
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let q = img.data[i];
            let fine = (0..3).map(|c| lines[c][i] * q[c].clamp(0.0, 1.0)).sum::<f32>() + lines[3][i];
            // A little contrast takes away the haze a linear fit leaves on both sides.
            let fine = ((fine - 0.5) * 1.15 + 0.5).clamp(0.0, 1.0);
            let m = near[i].clamp(0.0, 1.0);
            let edge = (4.0 * m * (1.0 - m) * 6.0).min(1.0);
            coarse[i] + (fine - coarse[i]) * edge
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_average_matches_the_slow_one() {
        let (w, h) = (23, 17);
        let v: Vec<f32> = (0..w * h).map(|i| ((i * 37) % 101) as f32 / 100.0).collect();
        for r in [1usize, 4, 30] {
            let fast = box_mean(&v, w, h, r);
            for y in 0..h {
                for x in 0..w {
                    let (mut s, mut n) = (0.0f64, 0.0f64);
                    for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
                        for xx in x.saturating_sub(r)..(x + r + 1).min(w) {
                            s += f64::from(v[yy * w + xx]);
                            n += 1.0;
                        }
                    }
                    assert!((f64::from(fast[y * w + x]) - s / n).abs() < 1e-4);
                }
            }
        }
    }

    #[test]
    fn a_coarse_matte_snaps_to_the_pictures_edge() {
        // A dark disc on a light ground, and a matte an eighth of the size that is a little off.
        let (w, h) = (320usize, 240usize);
        let inside = |x: f32, y: f32, r: f32| (x - 160.0).hypot(y - 120.0) < r;
        let img = Image::from_pixels(
            w,
            h,
            (0..w * h)
                .map(|i| {
                    let v = if inside((i % w) as f32, (i / w) as f32, 70.0) { 0.15 } else { 0.85 };
                    [v, v * 0.9, v, 1.0]
                })
                .collect(),
        );
        let coarse: Vec<f32> =
            (0..40 * 30).map(|i| if inside((i % 40) as f32 * 8.0 + 4.0, (i / 40) as f32 * 8.0 + 4.0, 73.0) { 1.0 } else { 0.0 }).collect();
        let a = refine(&img, &coarse, 40, 30, 12, 1e-4);
        let wrong = (0..w * h).filter(|i| (a[*i] >= 0.5) != inside((i % w) as f32, (i / w) as f32, 70.0)).count();
        let before = resize(&coarse, 40, 30, w, h);
        let was = (0..w * h).filter(|i| (before[*i] >= 0.5) != inside((i % w) as f32, (i / w) as f32, 70.0)).count();
        assert!(wrong * 8 < was, "{wrong} wrong pixels, {was} before");
        assert!(a[0] == 0.0 && a[120 * w + 160] == 1.0, "far from the edge nothing changes");
    }
}
