//! Where a block applies, in words a photographer uses instead of ranges of numbers.

use neodag::{Mask, MaskSource};

use crate::i18n::tr;

const fn mask(source: MaskSource, lo: f32, hi: f32, soft: f32) -> Mask {
    Mask::range(source, lo, hi, soft)
}

/// The ready-made places: their name, what they mean, and the mask.
pub const PLACES: [(&str, &str, Mask); 9] = [
    ("Subject", "Only what the picture is of: the person, the animal, the thing", Mask::subject()),
    ("Background", "Only what is behind the subject", Mask::background()),
    ("Shadows", "Only the dark parts of the picture", mask(MaskSource::Luma, 0.0, 0.32, 0.14)),
    ("Midtones", "Only the parts that are neither dark nor bright", mask(MaskSource::Luma, 0.34, 0.66, 0.12)),
    ("Highlights", "Only the bright parts of the picture", mask(MaskSource::Luma, 0.68, 1.0, 0.14)),
    ("Vivid colours", "Only where the colours are strong", mask(MaskSource::Saturation, 0.42, 1.0, 0.14)),
    ("Muted colours", "Only where there is little colour", mask(MaskSource::Saturation, 0.0, 0.24, 0.12)),
    ("Centre", "Only the middle of the picture", mask(MaskSource::Radial, 0.0, 0.42, 0.18)),
    ("Edges", "Only around the edges of the picture", mask(MaskSource::Radial, 0.58, 1.0, 0.18)),
];

/// The place to start from when only what is measured has been chosen.
pub fn first_of(source: MaskSource) -> Mask {
    PLACES.iter().map(|p| p.2).find(|m| m.source == source).unwrap_or(Mask::subject())
}

/// What a place is called.
pub fn label(m: Option<&Mask>) -> String {
    match m {
        None => tr("Everywhere").to_owned(),
        // The subject stays the subject, however its edge is set.
        Some(m) if m.source == MaskSource::Subject => tr(if m.invert { "Background" } else { "Subject" }).to_owned(),
        Some(m) => PLACES.iter().find(|(_, _, p)| p == m).map_or_else(|| tr("Custom").to_owned(), |(name, _, _)| tr(name).to_owned()),
    }
}

/// What a mask measures, for people.
pub fn source_label(s: MaskSource) -> &'static str {
    match s {
        MaskSource::Luma => "Brightness",
        MaskSource::Saturation => "Colourfulness",
        MaskSource::Radial => "Distance from the centre",
        MaskSource::Subject => "Subject",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ready_made_places_pick_what_they_say() {
        let at = |name: &str, v: f32| PLACES.iter().find(|p| p.0 == name).map_or(0.0, |p| p.2.weight(v));
        assert!(at("Shadows", 0.05) > 0.9 && at("Shadows", 0.9) < 0.05);
        assert!(at("Midtones", 0.5) > 0.9 && at("Midtones", 0.0) < 0.05 && at("Midtones", 1.0) < 0.05);
        assert!(at("Highlights", 0.95) > 0.9 && at("Highlights", 0.2) < 0.05);
        assert!(at("Centre", 0.0) > 0.9 && at("Edges", 1.0) > 0.9);
        assert_eq!(label(None), "Everywhere");
        assert_eq!(label(Some(&PLACES[4].2)), "Highlights");
        assert_eq!(label(Some(&Mask { feather: 20.0, ..Mask::background() })), "Background");
    }
}
