//! The instant finder: which part of a picture is the subject, by classical computer vision.
//!
//! No model and nothing to download. The method and most of the code are PhotoCraft's Select
//! Subject (`crates/algo/src/segment`, commit d0bea90), Copyright (c) 2026 ArtCraft Team and the
//! PhotoCraft contributors, used under the MIT licence (`LICENSE-MIT` beside this file) or the
//! Apache License 2.0. Every file here says what was changed. Thank you!

pub(crate) mod gmm;
mod grabcut;
pub(crate) mod grid;
mod maxflow;
mod slic;
mod subject;

pub(crate) use subject::select_subject;

/// The caller asked to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cancelled;

/// Asks the caller, now and then, whether to go on.
#[derive(Clone, Copy)]
pub(crate) struct Interrupt<'a>(pub &'a (dyn Fn() -> bool + Sync));

impl Interrupt<'_> {
    pub fn cancelled(&self) -> bool {
        (self.0)()
    }

    pub fn check(&self) -> Result<(), Cancelled> {
        if self.cancelled() { Err(Cancelled) } else { Ok(()) }
    }
}
