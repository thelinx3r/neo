//! GrabCut.
//!
//! Implemented from C. Rother, V. Kolmogorov and A. Blake, "GrabCut: Interactive Foreground
//! Extraction using Iterated Graph Cuts", SIGGRAPH 2004: a trimap (definite / probable
//! foreground and background), 5-component full-covariance GMMs per side, and iterated
//! "assign components → learn GMMs → min cut" steps with the contrast-sensitive smoothness term
//! `γ e^{−β‖z_m − z_n‖²} / dist(m, n)` (γ = 50, β from the mean squared neighbour difference).
//!
//! Adapted from PhotoCraft (`crates/algo/src/segment/grabcut.rs`, commit d0bea90),
//! Copyright (c) 2026 ArtCraft Team and the PhotoCraft contributors, MIT OR Apache-2.0.
//! Changes for NeoSet: GrabCut itself, without Object Selection.

use super::gmm::{DEFAULT_REG, Gmm};
use super::grid::{FREE, HARD_BG, HARD_FG, RgbImage, contrast_beta, data_costs, grid_cut, subsample};
use super::{Cancelled, Interrupt};

/// Definite background.
pub const BG: u8 = 0;
/// Definite foreground.
pub const FG: u8 = 1;
/// Probable background.
pub const PR_BG: u8 = 2;
/// Probable foreground.
pub const PR_FG: u8 = 3;

/// GrabCut's smoothness weight.
pub const GAMMA: f32 = 50.0;
/// Components per GMM.
pub const K: usize = 5;
const MAX_SAMPLES: usize = 40_000;

fn is_fg(t: u8) -> bool {
    t == FG || t == PR_FG
}

/// Runs `iters` GrabCut iterations, updating the probable labels of `trimap` in place. Returns
/// the final (foreground, background) models, or `None` if either side has no pixels. It stops
/// with `Err(Cancelled)` once `ctl` is cancelled; `trimap` is then partly updated.
pub fn grabcut(img: &RgbImage, trimap: &mut [u8], iters: usize, ctl: &Interrupt) -> Result<Option<(Gmm, Gmm)>, Cancelled> {
    let cancel = || ctl.cancelled();
    let beta = contrast_beta(img);
    let fixed: Vec<u8> = trimap
        .iter()
        .map(|t| match *t {
            FG => HARD_FG,
            BG => HARD_BG,
            _ => FREE,
        })
        .collect();
    let mut models: Option<(Gmm, Gmm)> = None;
    for _ in 0..iters.max(1) {
        ctl.check()?;
        let (mut fs, mut bs) = (Vec::new(), Vec::new());
        for (p, t) in img.px.iter().zip(trimap.iter()) {
            if is_fg(*t) { fs.push(*p) } else { bs.push(*p) }
        }
        let (fs, bs) = (subsample(&fs, MAX_SAMPLES), subsample(&bs, MAX_SAMPLES));
        let (fg, bg) = match &models {
            None => match (Gmm::fit(&fs, K, DEFAULT_REG), Gmm::fit(&bs, K, DEFAULT_REG)) {
                (Some(f), Some(b)) => (f, b),
                _ => return Ok(None),
            },
            Some((f, b)) => (f.refit(&fs).unwrap_or_else(|| f.clone()), b.refit(&bs).unwrap_or_else(|| b.clone())),
        };
        let (cf, cb) = data_costs(img, &fg, &bg);
        let cut = grid_cut(img, &cf, &cb, &fixed, |d2| GAMMA * (-beta * d2).exp(), &cancel).ok_or(Cancelled)?;
        let mut changed = 0usize;
        for (t, fgnd) in trimap.iter_mut().zip(&cut) {
            if *t == PR_BG || *t == PR_FG {
                let nt = if *fgnd { PR_FG } else { PR_BG };
                changed += (nt != *t) as usize;
                *t = nt;
            }
        }
        models = Some((fg, bg));
        if changed * 2000 < trimap.len() {
            break;
        }
    }
    Ok(models)
}
