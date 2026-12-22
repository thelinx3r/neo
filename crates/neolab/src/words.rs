//! Saying in plain words what a change or a block does to the picture.

use neodag::param::{ParamKind, Unit};
use neodag::{ParamSpec, Params, catalog};

use crate::blend::At;

/// "Film Grain" inside a sentence: "film grain". Names in capitals (*RGB Split*) keep them.
pub fn inside(name: &str) -> String {
    let word = |w: &str| {
        let capitals = w.chars().filter(|c| c.is_uppercase()).count();
        if capitals > 1 || w.chars().any(|c| c.is_ascii_digit()) { w.to_owned() } else { w.to_lowercase() }
    };
    name.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// An option's key as people read it: `cross_stitch` is "cross stitch".
pub fn plain(option: &str) -> String {
    option.replace(['_', '-'], " ")
}

/// `text` with its first letter in upper case.
fn sentence(text: &str) -> String {
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// What turning the control `spec` up or down does.
pub fn turned(spec: &ParamSpec, up: bool) -> String {
    let name = inside(&spec.name);
    if let Some(said) = phrase(&name, up) {
        return said;
    }
    let name = name.strip_prefix("number of ").unwrap_or(&name);
    // What there is more or less of stands before the first of these: "haze in the lights" is haze.
    let head = [" of ", " in ", " from ", " at ", " on ", " between ", " around ", " behind "]
        .iter()
        .filter_map(|p| name.find(p))
        .min()
        .map_or(name, |i| &name[..i]);
    let last = head.rsplit(' ').next().unwrap_or_default();
    let either = |more: &str, less: &str| format!("{} {name}", if up { more } else { less });
    if spec.unit_of() == Unit::Degrees || matches!(last, "angle" | "turn" | "rotation" | "direction" | "hue" | "tint" | "phase" | "shift") {
        return format!("Other {name}");
    }
    if matches!(last, "temperature" | "warmth") {
        return if up { "Warmer".into() } else { "Cooler".into() };
    }
    // Several, but nobody counts them.
    if matches!(last, "colors" | "tones" | "blacks" | "shadows" | "highlights" | "corners" | "edges") {
        return either("Stronger", "Weaker");
    }
    if matches!(spec.kind, ParamKind::Int { .. }) || (last.ends_with('s') && !last.ends_with("ss") && last != "lens") {
        return either("More", "Fewer");
    }
    let measure =
        ["size", "width", "spacing", "radius", "length", "distance", "wavelength", "period", "cell", "scale", "thickness", "pitch", "gap"];
    if measure.contains(&last) {
        return either("Larger", "Smaller");
    }
    if matches!(last, "balance" | "midpoint" | "threshold" | "level" | "pivot" | "position" | "center") {
        return either("Higher", "Lower");
    }
    either("More", "Less")
}

/// The same for controls whose name is not a thing there can be more or less of.
fn phrase(name: &str, up: bool) -> Option<String> {
    let far = if up { "farther" } else { "less far" };
    if let Some(what) = name.strip_prefix("where ") {
        return Some(sentence(&format!("{} in other places", what.strip_prefix("it ").unwrap_or(what))));
    }
    if let Some(what) = name.strip_prefix("how far it ") {
        return Some(sentence(&format!("{what} {far}")));
    }
    if let Some(what) = name.strip_prefix("how far ").or_else(|| name.starts_with("into ").then_some(name)) {
        return Some(sentence(&format!("{far} {what}")));
    }
    if let Some(what) = [" left or right", " up or down", " sideways"].iter().find_map(|s| name.strip_suffix(s)) {
        return Some(sentence(&format!("{what} moved")));
    }
    if let Some(what) = name.strip_prefix("its ") {
        return Some(format!("Other {what}"));
    }
    let (more, less) = match name {
        "fill the frame" => ("Closer", "Farther away"),
        "dabs follow shapes" => ("Dabs follow shapes more", "Dabs follow shapes less"),
        "darker around it" => ("Darker around it", "Lighter around it"),
        "smooth sticker edge" => ("Smoother sticker edge", "Rougher sticker edge"),
        "rough tear" => ("Rougher tear", "Smoother tear"),
        "round window corners" => ("Rounder window corners", "Sharper window corners"),
        _ => return None,
    };
    Some(if up { more } else { less }.into())
}

/// What turning all hues by `degrees` does.
pub fn hue(degrees: f64) -> &'static str {
    match degrees.abs() {
        d if d < 45.0 => "Colors turned a little",
        d if d < 80.0 => "Colors turned",
        d if d < 140.0 => "Colors turned far",
        _ => "Opposite colors",
    }
}

/// What people call the colour at `degrees` of the (perceptual) colour wheel.
pub fn hue_name(degrees: f32) -> &'static str {
    match degrees.rem_euclid(360.0) {
        h if h < 10.0 => "Pink",
        h if h < 45.0 => "Red",
        h if h < 75.0 => "Orange",
        h if h < 110.0 => "Gold",
        h if h < 130.0 => "Lime",
        h if h < 165.0 => "Green",
        h if h < 215.0 => "Teal",
        h if h < 275.0 => "Blue",
        h if h < 310.0 => "Violet",
        h if h < 345.0 => "Purple",
        _ => "Pink",
    }
}

/// What a crossing with the preset `other` gives.
pub fn crossed(other: &str, at: At) -> String {
    match (at.style, at.colours) {
        (s, c) if s >= 0.9 && c <= 0.1 => format!("Drawn like {other}"),
        (s, c) if s <= 0.1 && c >= 0.9 => format!("{COLOURS} {other}"),
        (s, _) if s < 0.35 => format!("A touch of {other}"),
        _ => format!("Crossed with {other}"),
    }
}

const COLOURS: &str = "In the colors of";

/// What one effect does to the picture with these settings, as a sentence.
pub fn effect(op: &str, v: &Params) -> String {
    let n = |k: &str| v.num(k);
    let is = |k: &str, x: &str| v.text(k) == x;
    let up = |k: &str, a: &str, b: &str| if n(k) >= 0.0 { a.to_owned() } else { b.to_owned() };
    // How much, for effects that go from a hint to a lot.
    let much = |k: &str, a_lot: f64| match n(k).abs() / a_lot {
        x if x < 0.35 => " a little",
        x if x < 1.0 => "",
        _ => " a lot",
    };
    let said = match op {
        "exposure" => format!("{} the whole picture{}.", if n("ev") >= 0.0 { "Brightens" } else { "Darkens" }, much("ev", 1.2)),
        "contrast" => up("amount", "Pushes darks and lights further apart.", "Brings darks and lights closer together."),
        "levels" => match (n("in_black") > 0.12 || n("in_white") < 0.85, n("out_black") > 0.05 || n("out_white") < 0.95) {
            (true, _) => "Stretches the tones until the darkest go black and the lightest go white.".into(),
            (_, true) => "Holds the tones back from full black and white.".into(),
            _ if n("gamma") > 1.02 => "Lifts the middle tones.".into(),
            _ if n("gamma") < 0.98 => "Deepens the middle tones.".into(),
            _ => "Sets where black and white begin.".into(),
        },
        "tone_curve" => match (n("shadows") + n("darks"), n("lights") + n("highlights")) {
            (d, l) if d < 0.0 && l > 0.0 => "Deepens the darks and lifts the lights.".into(),
            (d, l) if d > 0.0 && l < 0.0 => "Lifts the darks and calms the lights.".into(),
            (d, l) if d + l >= 0.0 => "Lifts the tones along a smooth curve.".into(),
            _ => "Deepens the tones along a smooth curve.".into(),
        },
        "shadows_highlights" => match (n("shadows") > 0.05, n("highlights") < -0.05) {
            (true, true) => "Opens up the shadows and brings detail back into the bright parts.".into(),
            (true, false) => "Opens up the shadows.".into(),
            (false, true) => "Brings detail back into the bright parts.".into(),
            _ => "Evens out shadows and bright parts, area by area.".into(),
        },
        "fade" => "Turns black into soft gray, like a faded print.".into(),
        "clarity" => up("amount", "Makes surfaces and textures stand out.", "Smooths surfaces and textures."),
        "white_balance" => match (n("temperature"), n("tint")) {
            (t, g) if t.abs() >= g.abs() => {
                if t >= 0.0 { "Warms the light towards amber." } else { "Cools the light towards blue." }.into()
            }
            (_, g) => if g >= 0.0 { "Tints the light towards magenta." } else { "Tints the light towards green." }.into(),
        },
        "saturation" | "vibrance" if n("amount") <= -0.95 => "Takes all the color out.".into(),
        "saturation" => up("amount", "Makes every color stronger.", "Mutes every color."),
        "vibrance" => up("amount", "Wakes up the quiet colors.", "Mutes the quiet colors."),
        "hue_shift" => "Turns every color into another one.".into(),
        "hue_band" => format!("Changes only the {}s.", hue_word(n("center"))),
        "split_tone" => match (n("shadow_amount") > 0.05, n("highlight_amount") > 0.05) {
            (true, false) => format!("Tints the shadows {}.", hue_word(n("shadow_hue"))),
            (false, true) => format!("Tints the bright parts {}.", hue_word(n("highlight_hue"))),
            _ => format!("Tints the shadows {} and the bright parts {}.", hue_word(n("shadow_hue")), hue_word(n("highlight_hue"))),
        },
        "lift_gamma_gain" => "Colors the shadows, middle tones and bright parts separately.".into(),
        "channel_mixer" => "Rebuilds every color from a new mix of red, green and blue.".into(),
        "channel_curves" => "Bends red, green and blue apart, like film developed the wrong way.".into(),
        "gradient_map" => "Repaints the picture in three colors: one for darks, one for middle tones, one for lights.".into(),
        "duotone" => "Prints the picture in two inks.".into(),
        "monochrome" => "Turns the picture black and white.".into(),
        "colorize" => format!("Paints the whole picture {}.", hue_word(n("hue"))),
        "channel_swap" => "Swaps red, green and blue for each other.".into(),
        "color_splash" => format!("Keeps the {}s and turns the rest gray.", hue_word(n("hue"))),
        "ramp" if v.int("steps") > 0 => "Repaints the picture in a few flat colors, from dark to light.".into(),
        "ramp" => "Repaints the picture in five colors that run from dark to light.".into(),
        "palette_map" => "Allows only the few colors of an old computer.".into(),
        "invert" => "Turns the picture into its negative.".into(),
        "solarize" => "Flips the bright parts into darkness.".into(),
        "threshold" => "Leaves only pure black and pure white.".into(),
        "posterize" => "Cuts smooth shading into flat steps.".into(),
        "dither" => "Mixes the shades from tiny dots of only a few colors.".into(),
        "halftone" => match v.text("shape") {
            "line" => "Prints the picture with lines that swell in the dark parts.".into(),
            "square" => "Prints the picture with little squares that grow in the dark parts.".into(),
            _ => "Prints the picture with dots that grow in the dark parts.".into(),
        },
        "pixelate" => {
            if is("shape", "dots") { "Builds the picture from round lamps." } else { "Builds the picture from big square pixels." }.into()
        }
        "edge_detect" => match v.text("mode") {
            "ink" => "Traces every outline in ink.".into(),
            "neon" => "Lights up every outline on black.".into(),
            _ => "Makes every outline glow.".into(),
        },
        "emboss" => "Presses the picture into relief, lit from one side.".into(),
        "surface_blur" => "Smooths surfaces into clean areas and keeps their edges.".into(),
        "contours" => "Draws lines around equal brightness, like heights on a map.".into(),
        "cells" => match v.text("style") {
            "glass" => "Rebuilds the picture as leaded glass.".into(),
            "facets" => "Cuts the picture into crystal facets.".into(),
            _ => "Lays the picture as mosaic tiles.".into(),
        },
        "kuwahara" => "Turns surfaces into dabs of paint.".into(),
        "crt_mask" => "Shows the picture through the red, green and blue dots of a tube screen.".into(),
        "hatching" => "Shades the picture with pen strokes, layer over layer.".into(),
        "stipple" => if is("style", "color") {
            "Paints the picture with dots of pure color."
        } else {
            "Draws the picture with ink dots, dense in the dark parts."
        }
        .into(),
        "ascii" => "Writes the picture with letters and signs.".into(),
        "sketch" => "Draws the outlines and shading in pencil.".into(),
        "chrome" => "Pours the picture in liquid metal.".into(),
        "holo_foil" => "Prints the picture on rainbow foil.".into(),
        "line_field" => match v.text("style") {
            "rings" => "Draws the picture with rings that swell where it is dark.".into(),
            "spiral" => "Draws the picture with a single spiral line.".into(),
            "waves" => "Draws the picture with waves that ripple in the dark parts.".into(),
            _ => "Draws the picture with lines that rise over its bright parts.".into(),
        },
        "flow" => match v.text("style") {
            "paint" => "Pulls thick paint along every form.".into(),
            "woodcut" => "Carves the picture in wood, along its forms.".into(),
            _ => "Draws with pen strokes that follow every form.".into(),
        },
        "textile" => match v.text("style") {
            "cross_stitch" => "Stitches the picture on cloth, cross by cross.".into(),
            "knit" => "Knits the picture from colored yarn.".into(),
            "canvas" => "Presses a canvas weave into the picture.".into(),
            _ => "Weaves the picture as a tapestry.".into(),
        },
        "bleed" => format!("Lets fine fibers grow out of the {} parts.", if is("source", "light") { "bright" } else { "dark" }),
        "paper_cut" => "Stacks the picture from layers of cut paper.".into(),
        "spot_inks" => "Prints the picture in two inks that do not quite line up.".into(),
        "ink_spread" => "Lets the ink soak into the paper and feather out.".into(),
        "paper" if n("creases") > 0.3 => "Crumples the picture like a sheet of paper and smooths it out again.".into(),
        "paper" => "Puts the picture on paper you can almost feel.".into(),
        "border" => match v.text("style") {
            "instant" => "Mounts it like an instant photo.".into(),
            "rounded" => "Rounds the corners.".into(),
            "film_strip" => "Sets it in a strip of film.".into(),
            "torn" => "Tears the edges of the paper.".into(),
            "deckle" => "Gives the paper rough, handmade edges.".into(),
            _ => "Leaves a clean margin around the picture.".into(),
        },
        "cracks" => match v.text("style") {
            "peeling" => "Lets the surface peel off in flakes.".into(),
            "dry_earth" => "Splits the picture like dry earth.".into(),
            _ => "Covers the picture in the fine cracks of old varnish.".into(),
        },
        "wave_warp" => "Bends the picture in waves.".into(),
        "noise_warp" => "Lets the picture run like liquid.".into(),
        "mirror" => "Mirrors one side of the picture onto the other.".into(),
        "kaleidoscope" => format!("Folds the picture into a kaleidoscope of {} wedges.", v.int("segments")),
        "water_rings" => "Sends ripples across the picture, as if a drop fell in.".into(),
        "fluted_glass" => "Looks at the picture through ribbed glass.".into(),
        "prism" => "Breaks the picture up in cut crystal, with rainbow edges.".into(),
        "diffuse" => "Scatters every point a little, like frosted glass.".into(),
        "tiles" => "Rebuilds the picture as a wall of glass blocks.".into(),
        "vortex" => "Twists the picture around a point.".into(),
        "pinch" => up("amount", "Pulls the picture in towards a point.", "Swells the picture out like a lens."),
        "polar_wrap" => if is("mode", "from_polar") {
            "Unrolls the picture from a circle into a strip."
        } else {
            "Wraps the picture into a little planet."
        }
        .into(),
        "disperse" => "Breaks the picture into particles that blow away.".into(),
        "blur" => "Blurs the picture softly.".into(),
        "sharpen" => "Sharpens every edge.".into(),
        "vignette" => up("amount", "Lets the corners fade to white.", "Darkens the corners, so the middle stands out."),
        "chromatic_aberration" => "Adds thin color fringes towards the corners, like an old lens.".into(),
        "lens_distortion" => up("amount", "Bulges the picture like a wide lens.", "Bends the edges of the picture inwards."),
        "bloom" => "Makes the bright parts glow into what is around them.".into(),
        "halation" => "Draws a red glow around the bright edges, as film does.".into(),
        "diffusion" => "Softens the light, as if there were mist in the air.".into(),
        "tilt_shift" => "Keeps one band sharp and blurs the rest, so the scene looks like a model.".into(),
        "motion_blur" => "Smears the picture in one direction, like a moving camera.".into(),
        "radial_blur" => {
            if is("mode", "spin") { "Spins the picture around a point." } else { "Rushes the picture towards a point." }.into()
        }
        "light_leak" => "Lets stray light in from one side.".into(),
        "star_glints" => "Puts stars on the brightest points.".into(),
        "rgb_shift" => "Slides red, green and blue apart.".into(),
        "pixel_sort" => if is("direction", "vertical") {
            "Sorts the pixels by brightness, so they drip down the picture."
        } else {
            "Sorts the pixels by brightness, so they streak across the picture."
        }
        .into(),
        "scanlines" => "Lays the dark lines of an old screen over the picture.".into(),
        "slice_shift" => "Cuts the picture into slices and slides some of them away.".into(),
        "block_glitch" => "Breaks blocks out of the picture, like a damaged video.".into(),
        "bit_crush" => "Throws most of the color information away and leaves raw bands.".into(),
        "data_bend" => "Scrambles the colors in the raw data.".into(),
        "jpeg_rot" => "Saves the picture so badly that blocks and smears appear.".into(),
        "interlace" => "Shifts every other line, like an old video frame.".into(),
        "chroma_bleed" => "Lets the colors smear sideways, like on tape.".into(),
        "tracking_noise" => "Runs bands of static across the picture, like a worn tape.".into(),
        "tile_slip" => "Slides tiles of the picture out of place.".into(),
        "echo" => "Repeats the picture in fading copies.".into(),
        "tone_displace" => "Drags every point by its own brightness, so the picture melts.".into(),
        "interference" => "Turns the tones into rippling bands of rainbow color.".into(),
        "grain" => "Adds the grain of film.".into(),
        "noise" => "Sprinkles digital noise over everything.".into(),
        "dust" => "Scatters dust and scratches, as on an old print.".into(),
        "color_fill" => "Lays one flat color over the picture.".into(),
        "gradient_fill" => "Lays a wash of two colors over the picture.".into(),
        "clouds" => "Lays soft clouds of color over the picture.".into(),
        "stripes" => "Lays stripes over the picture.".into(),
        "tracker" => if is("style", "survey") {
            "Lays a survey grid with numbers over the picture."
        } else {
            "Marks the busiest spots with boxes and labels."
        }
        .into(),
        "middle_tone" => "Moves the middle tones to where you want them; black and white stay.".into(),
        "auto_tone" => "Finds the darkest, middle and lightest tones and sets them where they belong.".into(),
        "film_response" => "Answers light the way film does: soft in the darks and brights, with deep, rich colors.".into(),
        "smooth_paint" => "Melts the texture into clean dabs of paint, with crisp contours.".into(),
        "line_art" => "Draws the picture in ink: a tapering line along every contour, and solid black shadows.".into(),
        "brushwork" => format!(
            "Paints the picture stroke by stroke {}, broad strokes first and finer ones where there is detail.",
            match v.text("medium") {
                "knife" => "with a palette knife",
                "gouache" => "in gouache",
                "pastel" => "in soft pastel",
                "pencil" => "in colored pencil",
                "thread" => "in embroidery thread",
                _ => "in oil",
            }
        ),
        "watercolour" => "Paints in transparent washes that pool, bleed and dry with dark edges on white paper.".into(),
        "print_wall" => "Pins the picture up as a wall of overlapping instant prints.".into(),
        "torn_strips" => "Tears the picture into strips and lays them back a little out of place.".into(),
        "wet_ground" => "Lays a wet street below the scene that mirrors it, broken by ripples.".into(),
        "light_rays" => "Sends shafts of light through the haze.".into(),
        "cast_light" => match v.text("kind") {
            "blinds" => "Lets the light in through the slats of a blind.",
            "palm" => "Lets the light in through palm fronds.",
            "leaves" => "Lets the light fall through leaves.",
            "water" => "Lays the light of rippling water over the picture.",
            _ => "Lets the light in through the panes of a window.",
        }
        .into(),
        "place_subject" => {
            if n("fill") > 0.05 { "Brings the subject close, so it fills the frame." } else { "Puts the subject where you want it." }.into()
        }
        "backdrop" => format!(
            "Puts the subject in front of {}.",
            match v.text("style") {
                "gradient" => "a background that runs from one color to another",
                "spotlight" => "a wall lit by a spotlight",
                "sun rays" => "bright rays in two colors",
                "dots" => "a wall of dots",
                "grid" => "a grid",
                "stripes" => "stripes",
                "blurred" => "its own surroundings, softly blurred",
                _ => "a plain studio wall",
            }
        ),
        "shape_behind" => format!(
            "Sets {} behind the subject.",
            match v.text("shape") {
                "ring" => "a big ring",
                "arch" => "an arch",
                "square" => "a big square",
                "diamond" => "a diamond",
                "burst" => "a burst with points",
                "blob" => "a soft blob",
                "retro sun" => "a big striped sun",
                _ => "a big circle",
            }
        ),
        "pop_out" => "Puts the picture in a smaller window and lets the subject step out of it.".into(),
        "portrait_blur" => "Blurs what is behind the subject, like a fast portrait lens.".into(),
        "sticker" => "Cuts the subject out as a sticker with a smooth border and a soft shadow.".into(),
        "torn_edge" => "Tears the subject out by hand, with a rough white paper edge.".into(),
        "doodle" => format!(
            "Draws {} around the subject by hand.",
            match v.text("style") {
                "rays" => "little rays",
                "loops" => "loops",
                "zigzag" => "a zigzag",
                "dashes" => "dashes",
                "sparkles" => "sparkles",
                _ if n("lines") > 1.0 => "loose outlines",
                _ => "a loose outline",
            }
        ),
        "glow_behind" => if n("neon") > 0.0 {
            "Bends a glowing neon tube around the subject."
        } else {
            "Lights the subject from behind, with a soft halo."
        }
        .into(),
        "contour_rings" => "Repeats the subject's outline outwards in bands of color.".into(),
        "repeats" => format!(
            "Lines up {} behind the subject.",
            match v.text("fill") {
                "photo" => "copies of the photo",
                "outline" => "outlines",
                _ => "flat copies in color",
            }
        ),
        "cast_shadow" => match v.text("style") {
            "long" => "Gives the subject a long, flat poster shadow.",
            "floor" => "Lays the subject's shadow on the floor.",
            _ => "Throws the subject's soft shadow on the wall behind.",
        }
        .into(),
        "rim_light" => "Runs colored light along the subject's edges, as if lamps stood behind it.".into(),
        "date_stamp" => "Burns a glowing date into the corner, like a compact camera.".into(),
        "particles" => match v.text("kind") {
            "rain" => "Lets it rain between the camera and the scene.",
            "petals" => "Lets petals drift through the picture.",
            "embers" => "Lets glowing sparks rise through the picture.",
            "dust" => "Lets fine dust float in the light.",
            "sparkles" => "Scatters sparkles through the air.",
            "bokeh" => "Floats soft discs of light in front of the scene.",
            _ => "Lets it snow between the camera and the scene.",
        }
        .into(),
        "night_sky" => "Fills the sky with stars and drifting clouds of color.".into(),
        "aura" => "Bathes the picture in soft pools of four colors.".into(),
        "prism_light" => "Throws a band of rainbow light across the picture.".into(),
        _ => String::new(),
    };
    if said.is_empty() { catalog().get(op).map(|s| s.description.clone()).unwrap_or_default() } else { said }
}

/// The everyday word for a hue of the ordinary (red at 0, green at 120) colour wheel.
fn hue_word(degrees: f64) -> &'static str {
    match degrees.rem_euclid(360.0) {
        h if h < 18.0 => "red",
        h if h < 48.0 => "orange",
        h if h < 72.0 => "yellow",
        h if h < 160.0 => "green",
        h if h < 200.0 => "teal",
        h if h < 255.0 => "blue",
        h if h < 290.0 => "violet",
        h if h < 342.0 => "pink",
        _ => "red",
    }
}

/// `items` as a list in a sentence: "a, b and c".
pub fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_control_reads_like_a_sentence() {
        let n = |name: &str| ParamSpec::number("k", name, 0.0, 1.0, 0.5);
        assert_eq!(turned(&n("Film Grain"), true), "More film grain");
        assert_eq!(turned(&n("RGB Split"), false), "Less RGB split");
        assert_eq!(turned(&n("Cell size"), true), "Larger cell size");
        assert_eq!(turned(&n("Scanlines"), false), "Fewer scanlines");
        assert_eq!(turned(&n("Screen angle"), true), "Other screen angle");
        assert_eq!(turned(&n("Haze in the lights"), false), "Less haze in the lights");
        assert_eq!(turned(&n("Dark corners"), true), "Stronger dark corners");
        assert_eq!(turned(&n("Number of inks"), false), "Fewer inks");
        assert_eq!(turned(&n("Where it glows"), true), "Glows in other places");
        assert_eq!(turned(&n("Sun up or down"), false), "Sun moved");
    }

    #[test]
    fn every_effect_has_a_plain_sentence() {
        for spec in catalog().all() {
            let mut v = Params::defaults(&spec.params);
            let said = effect(&spec.op, &v);
            assert!(said.ends_with('.') && said.starts_with(char::is_uppercase) && said.len() < 200, "{}: {said}", spec.op);
            // And one for every option.
            for p in &spec.params {
                if let ParamKind::Choice { options, .. } = &p.kind {
                    for o in options {
                        v.set(&p.key, neodag::Value::Text(o.clone()));
                        assert!(!effect(&spec.op, &v).is_empty());
                    }
                }
            }
        }
    }

    #[test]
    fn a_sentence_follows_the_settings() {
        let v = |k: &str, x: f64| {
            let mut p = Params::default();
            p.set(k, neodag::Value::Num(x));
            p
        };
        assert_eq!(effect("exposure", &v("ev", 2.0)), "Brightens the whole picture a lot.");
        assert_eq!(effect("exposure", &v("ev", -0.3)), "Darkens the whole picture a little.");
        assert_eq!(effect("saturation", &v("amount", -1.0)), "Takes all the color out.");
        assert_eq!(list(&["a".into(), "b".into(), "c".into()]), "a, b and c");
    }
}
