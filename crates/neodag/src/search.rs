//! Finding things by their words.

/// Words people spell in two ways, and the spelling NeoSet uses.
const SPELLINGS: [(&str, &str); 8] = [
    ("colour", "color"),
    ("grey", "gray"),
    ("centre", "center"),
    ("fibre", "fiber"),
    ("vapour", "vapor"),
    ("neighbour", "neighbor"),
    ("favourite", "favorite"),
    ("sombre", "somber"),
];

/// `text` as a search compares it: in lower case and in one spelling, so that "Watercolour" finds
/// "Watercolor" and the other way round.
pub fn folded(text: &str) -> String {
    let lower = text.to_lowercase();
    SPELLINGS.iter().fold(lower, |t, (british, american)| if t.contains(british) { t.replace(british, american) } else { t })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_spellings_are_one() {
        assert_eq!(folded("Grey WATERCOLOUR at the centre"), folded("gray watercolor at the Center"));
        assert_ne!(folded("grey"), folded("green"));
    }
}
