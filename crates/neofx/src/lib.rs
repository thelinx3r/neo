//! # neofx
//!
//! The effects engine of **LINXEN NeoSet**: a kernel for every genesis operation of the NeoDAG,
//! blend modes, masks, and a caching renderer that evaluates any node of the graph.
//!
//! Pixels are straight-alpha RGBA `f32`, display-encoded, which is what PhotoCraft hands its
//! plug-ins (after its own conversion from the document's bit depth). Every kernel is band-safe,
//! deterministic and scale-true (see [`ops`]), so the same look renders identically in a live
//! preview, on a full image, and band by band inside PhotoCraft.
#![forbid(unsafe_code)]

pub mod blend;
pub mod blur;
pub mod color;
pub mod fast;
#[cfg(feature = "files")]
pub mod files;
pub mod image;
pub mod matte;
pub mod noise;
pub mod ops;
pub mod par;
pub mod render;
pub mod sample;

pub use image::{Ctx, Image, LOOK_SIDE, look_scale};
pub use matte::Matte;
pub use ops::tone::palette as palette_colors;
pub use render::{RenderError, Renderer, max_reach, reach};

#[cfg(test)]
mod tests;
