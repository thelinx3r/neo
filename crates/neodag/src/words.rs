//! Plain words for ready-made controls.
//!
//! In a block's own panel a setting stands under the block's name, and "Threshold" is enough. As a
//! control it stands alone among the sliders of a whole look, where "Bloom threshold" says nothing to
//! most people and "Where it glows" does. This is the table of such words, for the settings a look's
//! controls most often reach; anything else is called by its block and its setting.

use crate::graph::{Binding, Edge};
use crate::param::Value;

/// What a control of the setting `key` of the basic tool `node` is called, used as in `edge`.
pub fn control(node: &str, key: &str, edge: &Edge) -> Option<String> {
    let kind = |k: &str| match edge.values.get(k) {
        Some(Binding::Const(Value::Text(t))) => t.as_str(),
        _ => "",
    };
    if node == "g.particles" {
        let what = match kind("kind") {
            "snow" | "" => "Snowflake",
            "dust" => "Dust",
            "rain" => "Raindrop",
            "petals" => "Petal",
            "sparkles" => "Sparkle",
            "bokeh" => "Light circle",
            "embers" => "Spark",
            _ => return None,
        };
        let of = match key {
            "size" => "size",
            "angle" => "direction",
            "depth" => "depth",
            "grow" => "growth",
            "brightness" => "brightness",
            "color" => "colour",
            "color_2" => "second colour",
            _ => return None,
        };
        return Some(format!("{what} {of}"));
    }
    if node == "g.cast_light" && key != "tint" {
        let what = match kind("kind") {
            "panes" | "" => "Window",
            "blinds" => "Blind",
            "palm" | "leaves" => "Leaf",
            "water" => "Water light",
            _ => "Shadow",
        };
        let of = match key {
            "size" => "size",
            "angle" => "angle",
            "slant" => "slant",
            "softness" => "softness",
            "darkness" => "shade",
            _ => return None,
        };
        return Some(format!("{what} {of}"));
    }
    WORDS.iter().find(|(n, k, _)| node.strip_prefix("g.") == Some(*n) && key == *k).map(|(_, _, w)| (*w).to_owned())
}

/// What a control of how much there is of the basic tool `node` is called, used as in `edge`.
pub fn amount(node: &str, edge: &Edge) -> Option<&'static str> {
    Some(match node.strip_prefix("g.")? {
        "particles" => match edge.values.get("kind") {
            Some(Binding::Const(Value::Text(t))) => match t.as_str() {
                "dust" => "Dust",
                "rain" => "Rain",
                "petals" => "Petals",
                "sparkles" => "Sparkles",
                "bokeh" => "Light circles",
                "embers" => "Sparks",
                _ => "Snow",
            },
            _ => "Snow",
        },
        "diffusion" => "Haze",
        "bloom" => "Glow",
        "vignette" => "Dark corners",
        "ramp" | "gradient_map" => "Colour wash",
        "gradient_fill" | "color_fill" => "Tint",
        "flow" | "brushwork" => "Strokes",
        "line_art" => "Lines",
        "halftone" => "Printed dots",
        "rgb_shift" => "Colour slip",
        "chromatic_aberration" => "Lens split",
        "clouds" => "Clouds",
        "aura" => "Coloured light",
        "star_glints" => "Star glints",
        "night_sky" => "Night sky",
        "print_wall" => "Wall of prints",
        _ => return None,
    })
}

/// The tool, its setting, and what a control of it is called.
const WORDS: &[(&str, &str, &str)] = &[
    // Light
    ("levels", "in_black", "Darkness"),
    ("levels", "in_white", "Lightness"),
    ("levels", "gamma", "Middle brightness"),
    ("levels", "out_black", "Faded blacks"),
    ("levels", "out_white", "Faded whites"),
    ("contrast", "pivot", "Contrast balance"),
    ("clarity", "radius", "Clarity reach"),
    ("fade", "lift", "Faded blacks"),
    ("fade", "cut", "Faded whites"),
    ("tone_curve", "shadows", "Shadow brightness"),
    ("tone_curve", "darks", "Dark tones"),
    ("tone_curve", "lights", "Light tones"),
    ("tone_curve", "highlights", "Highlight brightness"),
    ("film_response", "contrast", "Film contrast"),
    ("film_response", "toe", "Faded blacks"),
    ("film_response", "shoulder", "Soft highlights"),
    ("film_response", "density", "Colour density"),
    ("vignette", "midpoint", "Dark corner reach"),
    ("vignette", "feather", "Dark corner softness"),
    ("vignette", "roundness", "Dark corner roundness"),
    // Colour
    ("split_tone", "shadow_hue", "Shadow tint"),
    ("split_tone", "shadow_amount", "Shadow tint strength"),
    ("split_tone", "highlight_hue", "Highlight tint"),
    ("split_tone", "highlight_amount", "Highlight tint strength"),
    ("split_tone", "balance", "Tint balance"),
    ("monochrome", "red", "Light from reds"),
    ("monochrome", "green", "Light from greens"),
    ("monochrome", "blue", "Light from blues"),
    ("ramp", "c1", "Shadow colour"),
    ("ramp", "c2", "Dark tone colour"),
    ("ramp", "c3", "Middle tone colour"),
    ("ramp", "c4", "Light tone colour"),
    ("ramp", "c5", "Highlight colour"),
    ("ramp", "contrast", "Colour contrast"),
    ("ramp", "shift", "Colour shift"),
    ("duotone", "dark", "Dark ink"),
    ("duotone", "light", "Light ink"),
    ("duotone", "contrast", "Ink contrast"),
    ("gradient_fill", "start", "Tint at the start"),
    ("gradient_fill", "end", "Tint at the end"),
    ("gradient_fill", "angle", "Tint direction"),
    ("color_fill", "color", "Tint colour"),
    // Glow and air
    ("bloom", "threshold", "Where it glows"),
    ("bloom", "radius", "Glow reach"),
    ("bloom", "warmth", "Glow warmth"),
    ("diffusion", "radius", "Haze reach"),
    ("diffusion", "highlights", "Haze in the lights"),
    ("star_glints", "threshold", "Where stars glint"),
    ("star_glints", "length", "Star length"),
    ("star_glints", "points", "Star points"),
    ("star_glints", "angle", "Star angle"),
    ("star_glints", "tint", "Star colour"),
    ("light_leak", "hue", "Light leak colour"),
    ("light_leak", "x", "Light leak left or right"),
    ("light_leak", "y", "Light leak up or down"),
    ("light_leak", "size", "Light leak size"),
    ("light_rays", "center_x", "Sun left or right"),
    ("light_rays", "center_y", "Sun up or down"),
    ("light_rays", "length", "Ray length"),
    ("light_rays", "haze", "Ray haze"),
    ("light_rays", "streaks", "Ray streaks"),
    ("light_rays", "tint", "Sunlight colour"),
    ("cast_light", "tint", "Light colour"),
    ("prism_light", "position", "Rainbow position"),
    ("prism_light", "angle", "Rainbow angle"),
    ("prism_light", "width", "Rainbow width"),
    ("prism_light", "bend", "Rainbow bend"),
    ("clouds", "scale", "Cloud size"),
    ("clouds", "octaves", "Cloud detail"),
    ("clouds", "contrast", "Cloud contrast"),
    ("clouds", "dark", "Cloud shade colour"),
    ("clouds", "light", "Cloud colour"),
    ("aura", "scale", "Colour cloud size"),
    ("aura", "swirl", "Colour cloud swirl"),
    ("aura", "c1", "First light colour"),
    ("aura", "c2", "Second light colour"),
    ("aura", "c3", "Third light colour"),
    ("aura", "c4", "Fourth light colour"),
    ("night_sky", "stars", "Stars"),
    ("night_sky", "size", "Star size"),
    ("night_sky", "shine", "Star glow"),
    ("night_sky", "nebula", "Star cloud"),
    ("night_sky", "angle", "Star cloud angle"),
    ("night_sky", "sky", "Sky colour"),
    ("night_sky", "cloud_1", "First star cloud colour"),
    ("night_sky", "cloud_2", "Second star cloud colour"),
    ("wet_ground", "line", "Waterline"),
    ("wet_ground", "ripple", "Ripples"),
    ("wet_ground", "tint", "Water colour"),
    // Paper and frame
    ("grain", "size", "Grain size"),
    ("grain", "roughness", "Grain roughness"),
    ("grain", "chroma", "Coloured grain"),
    ("dust", "density", "Dust"),
    ("dust", "scratches", "Scratches"),
    ("dust", "size", "Dust size"),
    ("border", "size", "Border width"),
    ("border", "roughness", "Border roughness"),
    ("border", "shadow", "Border shade"),
    ("border", "color", "Border colour"),
    ("paper", "tone", "Paper colour"),
    ("paper", "texture", "Paper texture"),
    ("paper", "fibres", "Paper fibres"),
    ("paper", "creases", "Paper creases"),
    ("print_wall", "size", "Print size"),
    ("print_wall", "turn", "Untidiness"),
    ("print_wall", "shadow", "Print shadows"),
    ("print_wall", "card", "Print frame colour"),
    ("print_wall", "wall", "Wall colour"),
    ("torn_strips", "size", "Strip size"),
    ("torn_strips", "angle", "Strip angle"),
    ("torn_strips", "shift", "Strip shift"),
    ("torn_strips", "tear", "Torn edge"),
    ("torn_strips", "shadow", "Strip shadows"),
    ("torn_strips", "dark", "Dark strip ink"),
    ("torn_strips", "light", "Light strip ink"),
    ("paper_cut", "layers", "Paper layers"),
    ("paper_cut", "smooth", "Smooth cuts"),
    ("paper_cut", "depth", "Layer shadow length"),
    ("paper_cut", "angle", "Layer shadow direction"),
    ("paper_cut", "softness", "Layer shadow softness"),
    ("paper_cut", "back", "Deepest layer colour"),
    ("paper_cut", "front", "Top layer colour"),
    ("date_stamp", "size", "Date size"),
    ("date_stamp", "color", "Date colour"),
    // Paint and ink
    ("brushwork", "size", "Brush size"),
    ("brushwork", "layers", "Layers of strokes"),
    ("brushwork", "length", "Stroke length"),
    ("brushwork", "detail", "Fine strokes"),
    ("brushwork", "relief", "Stroke thickness"),
    ("brushwork", "bare", "Bare ground"),
    ("brushwork", "ground", "Ground colour"),
    ("smooth_paint", "radius", "Dab size"),
    ("smooth_paint", "follow", "Dabs follow shapes"),
    ("smooth_paint", "crisp", "Crisp edges"),
    ("flow", "length", "Stroke length"),
    ("flow", "spacing", "Stroke width"),
    ("line_art", "width", "Line width"),
    ("line_art", "detail", "Line detail"),
    ("line_art", "blacks", "Solid blacks"),
    ("line_art", "softness", "Line softness"),
    ("line_art", "ink", "Line colour"),
    ("line_art", "paper", "Paper colour"),
    ("watercolour", "wash", "Wash size"),
    ("watercolour", "wet", "Wetness"),
    ("watercolour", "edges", "Dried edges"),
    ("watercolour", "pigment", "Uneven pigment"),
    ("watercolour", "granulation", "Paint grain"),
    ("surface_blur", "radius", "Flat patch size"),
    ("surface_blur", "tolerance", "Edges kept"),
    ("cells", "cell", "Piece size"),
    ("cells", "line", "Gap width"),
    ("cells", "line_color", "Gap colour"),
    // Print
    ("halftone", "cell", "Dot size"),
    ("halftone", "angle", "Dot angle"),
    ("spot_inks", "ink_a", "First ink"),
    ("spot_inks", "ink_b", "Second ink"),
    ("spot_inks", "offset", "Ink slip"),
    ("spot_inks", "angle", "Ink slip direction"),
    ("spot_inks", "grain", "Ink grain"),
    ("spot_inks", "grain_size", "Ink grain size"),
    ("stripes", "period", "Stripe spacing"),
    ("stripes", "angle", "Stripe angle"),
    ("stripes", "duty", "Stripe width"),
    ("stripes", "color", "Stripe colour"),
    ("pixelate", "cell", "Pixel size"),
    ("pixelate", "gap", "Gap between pixels"),
    // Lens, screens and tape
    ("sharpen", "radius", "Sharpening reach"),
    ("chromatic_aberration", "falloff", "Lens split at the edges"),
    ("scanlines", "spacing", "Screen line spacing"),
    ("scanlines", "thickness", "Screen line thickness"),
    ("interlace", "spacing", "Split line spacing"),
    ("interlace", "shift", "Split line shift"),
    ("chroma_bleed", "amount", "Colour smear"),
    ("chroma_bleed", "offset", "Colour slip"),
    ("rgb_shift", "red_x", "Red slip sideways"),
    ("rgb_shift", "red_y", "Red slip up or down"),
    ("tracking_noise", "bands", "Tape faults"),
    ("tracking_noise", "jitter", "Tape jitter"),
    ("tracking_noise", "noise", "Tape static"),
    ("slice_shift", "slice", "Slice height"),
    ("slice_shift", "density", "Number of slices"),
    ("holo_foil", "frequency", "Foil bands"),
    ("holo_foil", "shift", "Foil colour"),
    ("holo_foil", "angle", "Foil angle"),
    // Bent
    ("noise_warp", "amplitude", "Wobble"),
    ("noise_warp", "scale", "Wobble size"),
    ("noise_warp", "octaves", "Wobble detail"),
    ("wave_warp", "amplitude", "Ripple height"),
    ("wave_warp", "wavelength", "Ripple length"),
    ("kaleidoscope", "segments", "Mirrors"),
    ("kaleidoscope", "angle", "Mirror angle"),
    ("kaleidoscope", "center_x", "Mirror centre left or right"),
    ("kaleidoscope", "center_y", "Mirror centre up or down"),
    ("disperse", "distance", "Flight distance"),
    ("disperse", "angle", "Flight direction"),
    ("disperse", "start", "Where it breaks up"),
    ("disperse", "particle", "Piece size"),
    ("disperse", "color", "Colour behind"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_word_belongs_to_a_setting_there_is() {
        let g = crate::Graph::new();
        let mut seen = BTreeSet::new();
        for (node, key, word) in WORDS {
            let n = g.node(&format!("g.{node}")).unwrap_or_else(|| panic!("no tool called {node}"));
            assert!(n.settings().iter().any(|s| s.key == *key), "{node} has no {key}");
            assert!(seen.insert((node, key)), "{node}.{key} twice");
            assert!(word.chars().next().is_some_and(char::is_uppercase) && word.chars().count() <= 28, "{word}");
        }
    }

    #[test]
    fn what_floats_in_the_air_is_called_by_its_name() {
        let mut e = Edge::to("g.particles");
        for (kind, name) in [("petals", "Petal size"), ("embers", "Spark size"), ("rain", "Raindrop size")] {
            e.values.insert("kind".into(), Binding::Const(Value::Text(kind.into())));
            assert_eq!(control("g.particles", "size", &e).as_deref(), Some(name));
        }
    }
}
