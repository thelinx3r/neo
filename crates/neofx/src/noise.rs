//! Deterministic, position-keyed randomness.
//!
//! Every random-looking pattern is a pure function of absolute pixel position and a seed, never
//! of a running generator, so a band rendered on its own matches the same band of a whole-image
//! render, and the same settings always give the same picture.

/// A strong 64-bit integer mix (splitmix64 finaliser).
#[inline]
pub fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Hash of a 2-D integer position, a seed and a channel/stream index.
#[inline]
pub fn hash3(x: i64, y: i64, seed: u64, stream: u64) -> u64 {
    mix64(
        (x as u64).wrapping_mul(0x8cb9_2ba7_2f3d_8dd7)
            ^ mix64((y as u64).wrapping_mul(0x9e6c_63d0_676a_9a99) ^ mix64(seed ^ stream.wrapping_mul(0xd6e8_feb8_6659_fd93))),
    )
}

/// Uniform in `[0, 1)`.
#[inline]
pub fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Uniform in `[0, 1)` at a position.
#[inline]
pub fn rand(x: i64, y: i64, seed: u64, stream: u64) -> f32 {
    unit(hash3(x, y, seed, stream))
}

/// Standard normal at a position (Box–Muller on two hashes).
#[inline]
pub fn gauss(x: i64, y: i64, seed: u64, stream: u64) -> f32 {
    let h = hash3(x, y, seed, stream);
    let u1 = ((h >> 40) as f32 + 1.0) / ((1u64 << 24) as f32 + 1.0);
    let u2 = ((h & 0x00ff_ffff) as f32) / (1u64 << 24) as f32;
    (-2.0 * crate::fast::ln(u1)).sqrt() * crate::fast::cos_turns(u2)
}

/// Smooth value noise in about `[-1, 1]` at continuous coordinates (lattice spacing 1).
#[inline]
pub fn value2(x: f64, y: f64, seed: u64) -> f32 {
    let x0 = x.floor();
    let y0 = y.floor();
    let tx = (x - x0) as f32;
    let ty = (y - y0) as f32;
    let (xi, yi) = (x0 as i64, y0 as i64);
    let s = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (sx, sy) = (s(tx), s(ty));
    let v = |dx: i64, dy: i64| rand(xi + dx, yi + dy, seed, 7) * 2.0 - 1.0;
    let a = v(0, 0) + (v(1, 0) - v(0, 0)) * sx;
    let b = v(0, 1) + (v(1, 1) - v(0, 1)) * sx;
    a + (b - a) * sy
}

/// Fractal (fBm) value noise in about `[-1, 1]`.
pub fn fbm(x: f64, y: f64, octaves: u32, seed: u64) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let (mut fx, mut fy) = (x, y);
    for o in 0..octaves.max(1) {
        sum += amp * value2(fx, fy, seed.wrapping_add(u64::from(o) * 1013));
        norm += amp;
        amp *= 0.5;
        // Rotate a little each octave so lattice artefacts do not line up.
        let (rx, ry) = (fx * 1.6 + fy * 1.2, -fx * 1.2 + fy * 1.6);
        fx = rx + 17.3;
        fy = ry - 9.1;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

/// [`value2`] for one seed, with the seed's share of the hash worked out once and each lattice
/// row's share once per sample: half the hashing of [`value2`], bit for bit the same values (for
/// kernels that sample noise many times per pixel, along streamlines say).
#[derive(Clone, Copy, Debug)]
pub struct ValueNoise {
    seed: u64,
}

impl ValueNoise {
    pub fn new(seed: u64) -> Self {
        Self { seed: mix64(seed ^ 7u64.wrapping_mul(0xd6e8_feb8_6659_fd93)) }
    }

    /// [`value2`] at `(x, y)`.
    #[inline]
    pub fn value2(self, x: f64, y: f64) -> f32 {
        let x0 = x.floor();
        let y0 = y.floor();
        let tx = (x - x0) as f32;
        let ty = (y - y0) as f32;
        let (xi, yi) = (x0 as i64, y0 as i64);
        let s = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let (sx, sy) = (s(tx), s(ty));
        let row = |y: i64| mix64((y as u64).wrapping_mul(0x9e6c_63d0_676a_9a99) ^ self.seed);
        let (r0, r1) = (row(yi), row(yi + 1));
        let (c0, c1) = ((xi as u64).wrapping_mul(0x8cb9_2ba7_2f3d_8dd7), ((xi + 1) as u64).wrapping_mul(0x8cb9_2ba7_2f3d_8dd7));
        let v = |c: u64, r: u64| unit(mix64(c ^ r)) * 2.0 - 1.0;
        let (v00, v10, v01, v11) = (v(c0, r0), v(c1, r0), v(c0, r1), v(c1, r1));
        let a = v00 + (v10 - v00) * sx;
        let b = v01 + (v11 - v01) * sx;
        a + (b - a) * sy
    }
}

/// [`fbm`] for one seed and number of octaves, built on [`ValueNoise`]: bit for bit the same.
#[derive(Clone, Debug)]
pub struct FbmNoise {
    octaves: Vec<ValueNoise>,
}

impl FbmNoise {
    pub fn new(octaves: u32, seed: u64) -> Self {
        Self { octaves: (0..octaves.max(1)).map(|o| ValueNoise::new(seed.wrapping_add(u64::from(o) * 1013))).collect() }
    }

    /// [`fbm`] at `(x, y)`.
    #[inline]
    pub fn at(&self, x: f64, y: f64) -> f32 {
        let mut sum = 0.0;
        let mut amp = 0.5;
        let mut norm = 0.0;
        let (mut fx, mut fy) = (x, y);
        for n in &self.octaves {
            sum += amp * n.value2(fx, fy);
            norm += amp;
            amp *= 0.5;
            let (rx, ry) = (fx * 1.6 + fy * 1.2, -fx * 1.2 + fy * 1.6);
            fx = rx + 17.3;
            fy = ry - 9.1;
        }
        if norm > 0.0 { sum / norm } else { 0.0 }
    }
}
