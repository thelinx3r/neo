//! Translations, keyed by the English text (the convention PhotoCraft's catalogs use).
//!
//! Every string a person reads goes through [`tr`]. English needs no catalog: the key is the text.
//! A catalog for another language is a JSON object `{ "English text": "translation" }`, loaded
//! from the file named by `NEOSET_CATALOG`; keys it does not have stay in English.

use std::collections::HashMap;
use std::sync::OnceLock;

static CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();

fn catalog() -> &'static HashMap<String, String> {
    CATALOG.get_or_init(|| {
        std::env::var_os("NEOSET_CATALOG")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    })
}

/// The text for `key` in the person's language.
pub fn tr(key: &str) -> &str {
    catalog().get(key).map_or(key, String::as_str)
}

/// [`tr`] with `{name}` placeholders filled in.
pub fn trf(key: &str, args: &[(&str, &str)]) -> String {
    let mut out = tr(key).to_owned();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_the_key_and_placeholders_are_filled() {
        assert_eq!(tr("Undo"), "Undo");
        assert_eq!(trf("Added {name}", &[("name", "Grain")]), "Added Grain");
    }
}
