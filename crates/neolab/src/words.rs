//! Saying in plain words what a change or a block does to the picture.

use neodag::ParamSpec;
use neodag::param::{ParamKind, Unit};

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

/// What turning the control `spec` up or down does.
pub fn turned(spec: &ParamSpec, up: bool) -> String {
    let name = inside(&spec.name);
    let last = name.rsplit(' ').next().unwrap_or_default();
    let either = |more: &str, less: &str| format!("{} {name}", if up { more } else { less });
    if spec.unit_of() == Unit::Degrees || matches!(last, "angle" | "turn" | "rotation" | "direction" | "hue" | "tint" | "phase" | "shift") {
        return format!("Other {name}");
    }
    if matches!(last, "temperature" | "warmth") {
        return if up { "Warmer".into() } else { "Cooler".into() };
    }
    if matches!(spec.kind, ParamKind::Int { .. }) || (last.ends_with('s') && !last.ends_with("ss") && last != "contrast") {
        return either("More", "Fewer");
    }
    let measure =
        ["size", "width", "spacing", "radius", "length", "distance", "wavelength", "period", "cell", "scale", "thickness", "pitch", "gap"];
    if measure.contains(&last) {
        return either("Larger", "Smaller");
    }
    if matches!(last, "balance" | "midpoint" | "threshold" | "level" | "pivot" | "position" | "centre" | "center") {
        return either("Higher", "Lower");
    }
    either("More", "Less")
}

/// What turning all hues by `degrees` does.
pub fn hue(degrees: f64) -> &'static str {
    match degrees.abs() {
        d if d < 45.0 => "Colours turned a little",
        d if d < 80.0 => "Colours turned",
        d if d < 140.0 => "Colours turned far",
        _ => "Opposite colours",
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

const COLOURS: &str = "In the colours of";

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
    }
}
