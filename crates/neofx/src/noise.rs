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
