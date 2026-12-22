//! # neolab
//!
//! Three ways to find a look and to understand it, for **LINXEN NeoSet**. None needs an AI model:
//! everything is made from the blocks of the NeoDAG and judged by looking at rendered pictures.
//!
//! - [`explore`]: nine versions of a photo; pick one and the next nine grow around it.
//! - [`blend`]: two looks on a pad, mixing their colours and their styles separately.
//! - [`playback`]: a look built up from the photo, one block at a time, in plain words.
//!
//! Everything that comes out is an ordinary look: a project (see [`neodag::project`]) that opens
//! with its blocks and controls, so whatever a person finds here they can go on editing. The crate
//! knows nothing of windows; the studio and the command line both use it.
#![forbid(unsafe_code)]

pub mod blend;
mod dice;
pub mod explore;
pub mod playback;
pub mod sight;
pub mod words;

use neodag::graph::{Node, Origin};
use neodag::{Graph, Params, project};
use neofx::{Ctx, Image, RenderError, Renderer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What went wrong.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Graph(neodag::Error),
    Render(RenderError),
    /// There is nothing to work with (a library without presets, an empty look).
    Nothing(&'static str),
    /// The caller asked to stop.
    Stopped,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Graph(e) => e.fmt(f),
            Error::Render(e) => e.fmt(f),
            Error::Nothing(what) => f.write_str(what),
            Error::Stopped => f.write_str("stopped"),
        }
    }
}

impl std::error::Error for Error {}

impl From<neodag::Error> for Error {
    fn from(e: neodag::Error) -> Self {
        Error::Graph(e)
    }
}

impl From<RenderError> for Error {
    fn from(e: RenderError) -> Self {
        Error::Render(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The picture a project's look makes of `photo`.
pub fn picture(look: &Graph, photo: &Arc<Image>, renderer: &mut Renderer) -> Result<Arc<Image>> {
    Ok(renderer.render(look, project::OUT, &Params::default(), photo, &Ctx::look(photo))?)
}

/// The picture the node `id` makes of `photo`, at its default settings.
pub fn picture_of(g: &Graph, id: &str, photo: &Arc<Image>, renderer: &mut Renderer) -> Result<Arc<Image>> {
    Ok(renderer.render(g, id, &Params::default(), photo, &Ctx::look(photo))?)
}

/// Renders many looks of one photo at once, handing over each picture (with its place in `looks`) as
/// soon as it is there. A look that fails is left out.
pub fn pictures(looks: &[Arc<Graph>], photo: &Arc<Image>, stop: &AtomicBool, done: impl Fn(usize, Arc<Image>) + Sync) -> Result<()> {
    let all: Vec<(usize, &Arc<Graph>)> = looks.iter().enumerate().collect();
    each(&all, stop, |r, (i, look)| {
        if let Ok(p) = picture(look, photo, r) {
            done(*i, p);
        }
    })?;
    Ok(())
}

/// `f` of every item, on all processors, each with its own renderer.
pub(crate) fn each<T: Sync, R: Send>(items: &[T], stop: &AtomicBool, f: impl Fn(&mut Renderer, &T) -> R + Sync) -> Result<Vec<R>> {
    let one = |r: &mut Renderer, t: &T| if stop.load(Ordering::Relaxed) { None } else { Some(f(r, t)) };
    let cache = 24 << 20;
    #[cfg(feature = "parallel")]
    let out: Option<Vec<R>> = {
        use rayon::prelude::*;
        items.par_iter().map_init(|| Renderer::new(cache), one).collect()
    };
    #[cfg(not(feature = "parallel"))]
    let out: Option<Vec<R>> = {
        let mut r = Renderer::new(cache);
        items.iter().map(|t| one(&mut r, t)).collect()
    };
    out.ok_or(Error::Stopped)
}

/// The presets of a library: its finished looks and those people saved.
pub fn presets(library: &Graph) -> impl Iterator<Item = &Node> {
    library
        .composites()
        .into_iter()
        .filter(|n| n.part_of.is_none() && !project::is_project(&n.id) && (n.origin == Origin::User || library.level(&n.id) >= 3))
}

/// Whether the node only puts a frame around the picture.
pub(crate) fn is_frame(g: &Graph, id: &str) -> bool {
    let ops = g.genesis_ops(id);
    !ops.is_empty() && ops.iter().all(|o| o == "border")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small photo-like scene.
    pub fn photo(width: usize) -> Arc<Image> {
        Arc::new(neofx::sample::scene(width, width * 5 / 8))
    }

    /// The presets of a library, by id.
    pub fn ids(g: &Graph) -> Vec<String> {
        presets(g).map(|n| n.id.clone()).collect()
    }

    /// Mean difference of two pictures.
    pub fn difference(a: &Image, b: &Image) -> f32 {
        let sum: f32 = a.data.iter().zip(&b.data).map(|(x, y)| (0..3).map(|c| (x[c] - y[c]).abs()).sum::<f32>()).sum();
        sum / (3 * a.data.len().max(1)) as f32
    }
}
