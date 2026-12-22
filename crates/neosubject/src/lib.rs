//! Which part of a picture is its subject.
//!
//! Two finders, one answer (a [`Matte`]):
//!
//! - **Instant** is built in: classical computer vision, about a second, good when the subject
//!   stands out from what is behind it.
//! - **Precise** runs a neural network on this computer, about ten seconds, good on busy pictures
//!   and on hair and fur. Its [`Model`] is an optional download, or comes built in with copies of
//!   NeoSet that include it.
//!
//! What neither gets right, a [`Stroke`] of the brush puts right ([`fix`]).
//!
//! No picture ever leaves the computer.

mod brush;
mod classic;
mod model;
#[cfg(feature = "precise")]
mod network;
mod refine;

use neofx::matte::resize;
use neofx::{Image, Matte};
use serde::{Deserialize, Serialize};

pub use brush::{Stroke, fix};
#[cfg(feature = "precise")]
pub use model::download;
pub use model::{DownloadError, Model, folder, folders};

use classic::grid::RgbImage;

/// The longest side the instant finder cuts outlines at; the picture's own edges do the rest.
const INSTANT_SIDE: usize = 1024;

/// How to find the subject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// The best one on this computer: precise if its model is here, otherwise instant.
    #[default]
    Best,
    Instant,
    Precise,
    Finest,
}

impl Method {
    pub const ALL: [Method; 4] = [Method::Best, Method::Instant, Method::Precise, Method::Finest];

    pub fn key(self) -> &'static str {
        match self {
            Method::Best => "best",
            Method::Instant => "instant",
            Method::Precise => "precise",
            Method::Finest => "finest",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }

    /// The model it needs, if any.
    pub fn model(self) -> Option<Model> {
        match self {
            Method::Best | Method::Instant => None,
            Method::Precise => Some(Model::Precise),
            Method::Finest => Some(Model::Finest),
        }
    }

    /// Whether it can run now.
    pub fn ready(self) -> bool {
        self.model().is_none_or(|m| cfg!(feature = "precise") && m.installed())
    }

    /// What it comes down to on this computer: never [`Method::Best`], and never one whose model is
    /// missing.
    pub fn settled(self) -> Method {
        match self {
            Method::Instant => Method::Instant,
            m if m != Method::Best && m.ready() => m,
            _ if Method::Precise.ready() => Method::Precise,
            _ => Method::Instant,
        }
    }
}

/// Why there is no answer.
#[derive(Debug, thiserror::Error)]
pub enum FindError {
    #[error("stopped")]
    Stopped,
    #[error("the {0} finder needs its model, which has not been downloaded yet")]
    NoModel(&'static str),
    #[error("the precise finder could not run: {0}")]
    Failed(String),
}

/// Finds the subject of `img`. Returns `None` when nothing stands out as one.
///
/// A picture that is cut out already (with transparent parts) keeps its own outline, whatever the
/// method. `progress` is called with the share done and stops the search by returning `false`.
pub fn find(img: &Image, method: Method, progress: &(dyn Fn(f32) -> bool + Sync)) -> Result<Option<Matte>, FindError> {
    if img.width < 8 || img.height < 8 {
        return Ok(None);
    }
    if let Some(m) = own_outline(img) {
        return Ok(Some(m));
    }
    let found = match method {
        Method::Best => return find(img, Method::Best.settled(), progress),
        Method::Instant => instant(img, progress)?,
        Method::Precise | Method::Finest => precise(img, method, progress)?,
    };
    Ok(found.map(|a| Matte::new(img.width, img.height, a)).filter(|m| !m.is_flat()))
}

/// The outline a picture brings along as transparency, if it has one worth the name.
fn own_outline(img: &Image) -> Option<Matte> {
    let clear = img.data.iter().filter(|p| p[3] < 0.5).count();
    let share = clear as f32 / img.data.len().max(1) as f32;
    (0.01..=0.995).contains(&share).then(|| Matte::new(img.width, img.height, img.data.iter().map(|p| p[3]).collect()))
}

fn instant(img: &Image, progress: &(dyn Fn(f32) -> bool + Sync)) -> Result<Option<Vec<f32>>, FindError> {
    let by = (img.width.max(img.height) as f32 / INSTANT_SIDE as f32).max(1.0);
    let (w, h) = (((img.width as f32 / by).round() as usize).max(4), ((img.height as f32 / by).round() as usize).max(4));
    let mut small = RgbImage::new(w, h);
    for c in 0..3 {
        let plane: Vec<f32> = img.data.iter().map(|p| p[c].clamp(0.0, 1.0)).collect();
        for (o, v) in small.px.iter_mut().zip(resize(&plane, img.width, img.height, w, h)) {
            o[c] = v;
        }
    }
    let go = || !progress(0.5);
    let ctl = classic::Interrupt(&go);
    let Some(mask) = classic::select_subject(&small, &ctl).map_err(|_| FindError::Stopped)? else { return Ok(None) };
    let mask: Vec<f32> = mask.iter().map(|m| if *m { 1.0 } else { 0.0 }).collect();
    let alpha = refine::refine(img, &mask, w, h, 6, 2e-4);
    progress(1.0);
    Ok(Some(alpha))
}

#[cfg(feature = "precise")]
fn precise(img: &Image, method: Method, progress: &(dyn Fn(f32) -> bool + Sync)) -> Result<Option<Vec<f32>>, FindError> {
    use rten_tensor::NdTensor;

    const S: usize = network::SIDE;
    // What the network was trained on: the average colour taken off, scaled by the spread.
    const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
    const SPREAD: [f32; 3] = [0.229, 0.224, 0.225];
    let missing = FindError::NoModel(method.key());
    let Some(path) = method.model().and_then(Model::found) else { return Err(missing) };
    if !progress(0.0) {
        return Err(FindError::Stopped);
    }
    let mut input = Vec::with_capacity(3 * S * S);
    for c in 0..3 {
        // Transparent parts count as mid grey.
        let plane: Vec<f32> = img.data.iter().map(|p| p[c].clamp(0.0, 1.0) * p[3] + 0.5 * (1.0 - p[3])).collect();
        input.extend(resize(&plane, img.width, img.height, S, S).into_iter().map(|v| (v - MEAN[c]) / SPREAD[c]));
    }
    let failed = |e: Box<dyn std::error::Error + Send + Sync>| FindError::Failed(e.to_string());
    let net = network::Network::load(&path).map_err(failed)?;
    let step = |t: f32| progress(0.05 + t * 0.9);
    let Some(scores) = net.run(NdTensor::from_data([1, 3, S, S], input), &step).map_err(failed)? else { return Err(FindError::Stopped) };
    drop(net);
    let mask: Vec<f32> = scores.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect();
    let alpha = refine::refine(img, &mask, S, S, 3, 1e-4);
    progress(1.0);
    Ok(Some(alpha))
}

#[cfg(not(feature = "precise"))]
fn precise(_: &Image, method: Method, _: &(dyn Fn(f32) -> bool + Sync)) -> Result<Option<Vec<f32>>, FindError> {
    Err(FindError::NoModel(method.key()))
}
