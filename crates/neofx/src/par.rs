//! Row parallelism that compiles away on single-threaded builds.

/// Runs `f(y, row)` over every row of a `width`-wide buffer.
pub fn rows<T: Send>(data: &mut [T], width: usize, f: impl Fn(usize, &mut [T]) + Sync + Send) {
    if width == 0 {
        return;
    }
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        data.par_chunks_mut(width).enumerate().for_each(|(y, row)| f(y, row));
    }
    #[cfg(not(feature = "parallel"))]
    {
        data.chunks_mut(width).enumerate().for_each(|(y, row)| f(y, row));
    }
}

/// Builds a `width × height` buffer row by row with `f(y, row)`.
pub fn build<T: Send + Clone>(width: usize, height: usize, fill: T, f: impl Fn(usize, &mut [T]) + Sync + Send) -> Vec<T> {
    let mut v = vec![fill; width * height];
    rows(&mut v, width, f);
    v
}
