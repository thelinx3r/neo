//! Kernels for every genesis operation.
//!
//! Each kernel is a pure function `(input, settings, context) -> output`. Rules every kernel keeps:
//!
//! - **Band-safe**: an output pixel depends only on input pixels within the operation's declared
//!   reach and on absolute position (never on the buffer's own size or a running counter), so a
//!   band of a large image renders exactly as that part of the whole would. Operations that cannot
//!   (a distortion around the frame's centre) are flagged `full_frame` in the catalog.
//! - **Deterministic**: randomness is a hash of absolute position and the seed.
//! - **Scale-true**: lengths come through [`Ctx::px`], so a reduced preview matches the full render.
//! - **Total**: any finite settings give finite pixels; nothing panics.

pub mod art;
pub mod cutout;
pub mod distort;
pub mod draw;
pub mod glitch;
pub mod graphic;
pub mod optics;
pub mod paint;
pub mod place;
pub mod print;
pub mod scene;
pub mod stage;
pub mod style;
pub mod tone;
pub mod trace;

use crate::image::{Ctx, Image};
use crate::par;
use neodag::Params;

/// A kernel.
pub type Kernel = fn(&Image, &Params, &Ctx) -> Image;

/// Operations whose output at a pixel depends only on that pixel's colour, smoothly: a run of them
/// is one colour transform, which a renderer may bake into a lookup table ([`crate::Renderer::fused`]).
/// Steps with hard thresholds (posterize, threshold, banded ramps, solarize) are left out, as a
/// table would round their edges, and so are hue-selective steps (hue band, colour splash), whose
/// effect swings across a hair of colour near grey.
pub const POINTWISE: &[&str] = &[
    "exposure",
    "contrast",
    "levels",
    "tone_curve",
    "fade",
    "white_balance",
    "saturation",
    "vibrance",
    "hue_shift",
    "split_tone",
    "lift_gamma_gain",
    "channel_mixer",
    "channel_curves",
    "gradient_map",
    "duotone",
    "monochrome",
    "colorize",
    "channel_swap",
    "invert",
    "color_fill",
    "film_response",
    "middle_tone",
];

/// The kernel of an operation.
pub fn kernel(op: &str) -> Option<Kernel> {
    Some(match op {
        // Light
        "exposure" => tone::exposure,
        "contrast" => tone::contrast,
        "levels" => tone::levels,
        "tone_curve" => tone::tone_curve,
        "shadows_highlights" => tone::shadows_highlights,
        "fade" => tone::fade,
        "clarity" => tone::clarity,
        // Color
        "white_balance" => tone::white_balance,
        "saturation" => tone::saturation,
        "vibrance" => tone::vibrance,
        "hue_shift" => tone::hue_shift,
        "hue_band" => tone::hue_band,
        "split_tone" => tone::split_tone,
        "lift_gamma_gain" => tone::lift_gamma_gain,
        "channel_mixer" => tone::channel_mixer,
        "channel_curves" => tone::channel_curves,
        "gradient_map" => tone::gradient_map,
        "duotone" => tone::duotone,
        "monochrome" => tone::monochrome,
        "colorize" => tone::colorize,
        "channel_swap" => tone::channel_swap,
        "color_splash" => tone::color_splash,
        "palette_map" => tone::palette_map,
        "ramp" => graphic::ramp,
        // Stylize
        "invert" => style::invert,
        "solarize" => style::solarize,
        "threshold" => style::threshold,
        "posterize" => style::posterize,
        "dither" => style::dither,
        "halftone" => style::halftone,
        "pixelate" => style::pixelate,
        "edge_detect" => style::edge_detect,
        "emboss" => style::emboss,
        "kuwahara" => style::kuwahara,
        "surface_blur" => graphic::surface_blur,
        "contours" => graphic::contours,
        "cells" => graphic::cells,
        "crt_mask" => style::crt_mask,
        "hatching" => draw::hatching,
        "stipple" => draw::stipple,
        "ascii" => draw::ascii,
        "sketch" => draw::sketch,
        "chrome" => style::chrome,
        "holo_foil" => style::holo_foil,
        // Print
        "spot_inks" => print::spot_inks,
        "paper_cut" => graphic::paper_cut,
        "ink_spread" => print::ink_spread,
        "paper" => print::paper,
        "border" => print::border,
        // Optics
        "blur" => optics::blur,
        "sharpen" => optics::sharpen,
        "vignette" => optics::vignette,
        "chromatic_aberration" => optics::chromatic_aberration,
        "lens_distortion" => optics::lens_distortion,
        "bloom" => optics::bloom,
        "halation" => optics::halation,
        "diffusion" => optics::diffusion,
        "tilt_shift" => optics::tilt_shift,
        "motion_blur" => optics::motion_blur,
        "radial_blur" => optics::radial_blur,
        "light_leak" => optics::light_leak,
        "star_glints" => optics::star_glints,
        // Distort
        "wave_warp" => distort::wave_warp,
        "noise_warp" => distort::noise_warp,
        "mirror" => distort::mirror,
        "kaleidoscope" => distort::kaleidoscope,
        "water_rings" => distort::water_rings,
        "fluted_glass" => distort::fluted_glass,
        "prism" => distort::prism,
        "diffuse" => distort::diffuse,
        "tiles" => distort::tiles,
        "vortex" => distort::vortex,
        "pinch" => distort::pinch,
        "polar_wrap" => distort::polar_wrap,
        // Cut-out
        "place_subject" => place::place_subject,
        "backdrop" => stage::backdrop,
        "shape_behind" => stage::shape_behind,
        "pop_out" => stage::pop_out,
        "portrait_blur" => stage::portrait_blur,
        "sticker" => cutout::sticker,
        "torn_edge" => cutout::torn_edge,
        "doodle" => cutout::doodle,
        "glow_behind" => cutout::glow_behind,
        "contour_rings" => cutout::contour_rings,
        "repeats" => cutout::repeats,
        "cast_shadow" => cutout::cast_shadow,
        "rim_light" => cutout::rim_light,
        // Glitch
        "rgb_shift" => glitch::rgb_shift,
        "pixel_sort" => glitch::pixel_sort,
        "scanlines" => glitch::scanlines,
        "slice_shift" => glitch::slice_shift,
        "block_glitch" => glitch::block_glitch,
        "bit_crush" => glitch::bit_crush,
        "data_bend" => glitch::data_bend,
        "jpeg_rot" => glitch::jpeg_rot,
        "interlace" => glitch::interlace,
        "tile_slip" => glitch::tile_slip,
        "echo" => glitch::echo,
        "tone_displace" => glitch::tone_displace,
        "chroma_bleed" => glitch::chroma_bleed,
        "tracking_noise" => glitch::tracking_noise,
        // Film
        "grain" => optics::grain,
        "noise" => optics::noise,
        "dust" => optics::dust,
        // Generate
        "color_fill" => optics::color_fill,
        "gradient_fill" => optics::gradient_fill,
        "clouds" => optics::clouds,
        "stripes" => optics::stripes,
        // Art
        "line_field" => art::line_field,
        "flow" => art::flow,
        "textile" => art::textile,
        "bleed" => art::bleed,
        "cracks" => art::cracks,
        "disperse" => art::disperse,
        "interference" => art::interference,
        "tracker" => art::tracker,
        // Paint
        "smooth_paint" => paint::smooth_paint,
        "line_art" => paint::line_art,
        "brushwork" => paint::brushwork,
        "watercolour" => paint::watercolour,
        // Light, air and paper
        "auto_tone" => scene::auto_tone,
        "middle_tone" => scene::middle_tone,
        "film_response" => scene::film_response,
        "light_rays" => scene::light_rays,
        "prism_light" => scene::prism_light,
        "cast_light" => scene::cast_light,
        "particles" => scene::particles,
        "night_sky" => scene::night_sky,
        "aura" => scene::aura,
        "wet_ground" => scene::wet_ground,
        "print_wall" => scene::print_wall,
        "torn_strips" => scene::torn_strips,
        "date_stamp" => scene::date_stamp,
        _ => return None,
    })
}

/// A point operation over every pixel.
/// [`map`], for the renderer.
pub(crate) fn map_pub(img: &Image, f: impl Fn([f32; 4]) -> [f32; 4] + Sync + Send) -> Image {
    map(img, f)
}

pub(crate) fn map(img: &Image, f: impl Fn([f32; 4]) -> [f32; 4] + Sync + Send) -> Image {
    let w = img.width;
    let data = par::build(w, img.height, [0.0f32; 4], |y, row| {
        let src = &img.data[y * w..(y + 1) * w];
        for (o, p) in row.iter_mut().zip(src) {
            *o = f(*p);
        }
    });
    img.with_data(data)
}

/// A per-pixel operation that also sees the buffer position.
pub(crate) fn map_xy(img: &Image, f: impl Fn(usize, usize, [f32; 4]) -> [f32; 4] + Sync + Send) -> Image {
    let w = img.width;
    let data = par::build(w, img.height, [0.0f32; 4], |y, row| {
        let src = &img.data[y * w..(y + 1) * w];
        for (x, (o, p)) in row.iter_mut().zip(src).enumerate() {
            *o = f(x, y, *p);
        }
    });
    img.with_data(data)
}

/// Builds a new image from a function of the buffer position.
pub(crate) fn gen_xy(img: &Image, f: impl Fn(usize, usize) -> [f32; 4] + Sync + Send) -> Image {
    let data = par::build(img.width, img.height, [0.0f32; 4], |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = f(x, y);
        }
    });
    img.with_data(data)
}

/// The luma plane of an image.
pub(crate) fn luma_plane(img: &Image) -> Vec<f32> {
    img.data.iter().map(|p| crate::color::luma(*p)).collect()
}

/// A soft shoulder for encoded values: identity up to `knee`, then easing towards 1, so lifted
/// highlights roll off instead of clipping flat.
#[inline]
pub(crate) fn shoulder(c: f32) -> f32 {
    const KNEE: f32 = 0.85;
    if c <= KNEE {
        c
    } else {
        let r = 1.0 - KNEE;
        KNEE + r * ((c - KNEE) / r).tanh()
    }
}
