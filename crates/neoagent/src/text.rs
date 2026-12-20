//! Reading a prompt: words → concepts, with intensity, negation and typo tolerance.
//!
//! This is a small, deterministic classifier, not a language model: the prompt is normalised and
//! stemmed, the longest known phrases are matched first, modifier words ("very", "slightly", "less",
//! "no") scale, turn around or forbid the concept that follows, and unknown words of five or more
//! letters are matched to the vocabulary within one or two typing mistakes. Everything it decides is
//! reported, so an explanation can say which words led where.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::lexicon::{Concept, LESS, LEXICON, MORE, NEGATE, STOP, STRONGER, WEAKER};

/// Lowercases, unifies spelling and splits a text into word tokens.
pub fn normalize(text: &str) -> Vec<String> {
    let mut s = text.to_lowercase();
    for (from, to) in [("b&w", " bw "), ("b/w", " bw "), ("n't", " not"), ("&", " and "), ("colour", "color"), ("grey", "gray"), ("’", "'")]
    {
        s = s.replace(from, to);
    }
    s.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(str::to_owned).collect()
}

fn is_vowel(c: u8) -> bool {
    matches!(c, b'a' | b'e' | b'i' | b'o' | b'u')
}

/// A light English stemmer, applied the same way to the vocabulary and to prompts, so "faded",
/// "fading" and "fade" meet, as do "grainy" and "grain" or "glitches" and "glitch".
pub fn stem(word: &str) -> String {
    let mut w = word.to_owned();
    if !w.bytes().all(|b| b.is_ascii_lowercase()) || w.len() <= 3 {
        return w;
    }
    let strip = |w: &mut String, suffix: &str, min: usize| -> bool {
        if w.len() >= min + suffix.len() && w.ends_with(suffix) {
            w.truncate(w.len() - suffix.len());
            true
        } else {
            false
        }
    };
    if strip(&mut w, "ness", 3) {
    } else if w.len() > 4 && w.ends_with("ies") {
        w.truncate(w.len() - 3);
        w.push('y');
    } else if strip(&mut w, "ing", 3) || strip(&mut w, "ed", 3) || strip(&mut w, "er", 3) {
    } else if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") {
        w.pop();
    }
    if w.len() > 4 && w.ends_with('y') {
        w.pop();
    }
    if w.len() > 3 && w.ends_with('e') {
        w.pop();
    }
    let b = w.as_bytes();
    if b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] && !is_vowel(b[b.len() - 1]) && b[b.len() - 1] != b's' && b[b.len() - 1] != b'l' {
        w.pop();
    }
    w
}

/// Optimal-string-alignment edit distance (a swap of two neighbours counts once).
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

struct Vocabulary {
    /// Stemmed phrase → concept index.
    phrases: BTreeMap<Vec<String>, usize>,
    longest: usize,
    /// Single-word forms (raw and stemmed) for typo matching.
    words: Vec<(String, String, usize)>,
}

fn vocabulary() -> &'static Vocabulary {
    static V: OnceLock<Vocabulary> = OnceLock::new();
    V.get_or_init(|| {
        let mut phrases = BTreeMap::new();
        let mut words = Vec::new();
        let mut longest = 1;
        for (i, c) in LEXICON.iter().enumerate() {
            for f in c.forms {
                let toks: Vec<String> = normalize(f).iter().map(|t| stem(t)).collect();
                longest = longest.max(toks.len());
                if toks.len() == 1 {
                    words.push(((*f).to_owned(), toks[0].clone(), i));
                }
                phrases.entry(toks).or_insert(i);
            }
        }
        Vocabulary { phrases, longest, words }
    })
}

/// One concept found in a prompt.
#[derive(Clone, Debug)]
pub struct Hit {
    pub concept: &'static Concept,
    /// How strongly it was asked for (1 = plainly).
    pub weight: f32,
    /// +1, or −1 when turned around ("less contrast").
    pub sign: f32,
    /// Asked *not* to have ("no grain").
    pub forbid: bool,
    /// The words of the prompt that named it.
    pub words: String,
    /// The vocabulary word a misspelling was read as.
    pub corrected: Option<String>,
}

/// What a prompt asks for.
#[derive(Clone, Debug, Default)]
pub struct Intent {
    pub prompt: String,
    pub hits: Vec<Hit>,
    /// Stemmed words for searching the library by name, tag and description, with weights.
    pub terms: Vec<(String, f32)>,
    /// Stemmed tags whose nodes should not be suggested.
    pub forbidden_terms: Vec<String>,
    /// Content words that matched nothing.
    pub unknown: Vec<String>,
    /// Share of the content words the vocabulary understood.
    pub coverage: f32,
}

impl Intent {
    /// Whether nothing usable was found.
    pub fn is_empty(&self) -> bool {
        self.hits.is_empty() && self.terms.is_empty()
    }
}

fn find(list: &[&str], t: &str) -> bool {
    list.contains(&t)
}

/// Reads a prompt.
pub fn parse(prompt: &str) -> Intent {
    let v = vocabulary();
    let tokens = normalize(prompt);
    let stems: Vec<String> = tokens.iter().map(|t| stem(t)).collect();
    let mut hits = Vec::new();
    let mut unknown = Vec::new();
    let mut content = 0usize;
    let mut understood = 0usize;
    let mut terms: BTreeMap<String, f32> = BTreeMap::new();
    let (mut mult, mut sign, mut forbid, mut scope) = (1.0f32, 1.0f32, false, 0usize);
    let mut i = 0;
    while i < tokens.len() {
        // Longest known phrase first: "no signal" is a concept, not a negation.
        let mut matched = None;
        for k in (1..=v.longest.min(tokens.len() - i)).rev() {
            if k == 1 && find(STOP, &tokens[i]) {
                break;
            }
            if let Some(ci) = v.phrases.get(&stems[i..i + k]) {
                matched = Some((k, *ci, None));
                break;
            }
        }
        let t = tokens[i].as_str();
        let modifier = find(NEGATE, t) || find(LESS, t) || find(MORE, t) || find(STRONGER, t) || find(WEAKER, t);
        if matched.is_none() && !modifier && !find(STOP, t) && t.len() >= 5 && !t.bytes().all(|b| b.is_ascii_digit()) {
            // A typing mistake? Allow one edit (two for long words). A slip of the keys keeps a
            // word about as long as it was: "sticker" is not "sick".
            let max = if t.len() >= 8 { 2 } else { 1 };
            let best = v
                .words
                .iter()
                .map(|(raw, st, ci)| (edit_distance(t, raw).min(edit_distance(&stems[i], st)), raw, *ci))
                .filter(|(d, raw, _)| *d <= max && raw.len() >= 4 && raw.len().abs_diff(t.len()) <= max)
                .min_by_key(|(d, raw, _)| (*d, raw.len()));
            if let Some((_, raw, ci)) = best {
                matched = Some((1, ci, Some(raw.clone())));
            }
        }
        if let Some((k, ci, corrected)) = matched {
            let c = &LEXICON[ci];
            let words = tokens[i..i + k].join(" ");
            content += k;
            understood += k;
            // The same concept named twice ("vhs tape") counts once, at its strongest.
            if let Some(h) = hits.iter_mut().find(|h: &&mut Hit| h.concept.key == c.key && h.forbid == forbid && h.sign == sign) {
                h.weight = h.weight.max(mult);
                h.words = format!("{} {words}", h.words);
            } else {
                hits.push(Hit { concept: c, weight: mult, sign, forbid, words, corrected });
            }
            // Words asked against ("no grain", "less contrast") do not search the library.
            // Small words inside a phrase ("black and white") say nothing about a node.
            for (s, _) in stems[i..i + k].iter().zip(&tokens[i..i + k]).filter(|(_, t)| !find(STOP, t)) {
                *terms.entry(s.clone()).or_default() += if forbid || sign < 0.0 { 0.0 } else { 1.0 };
            }
            i += k;
            // "no grain or blur": a negation carries across a list.
            let carry = tokens.get(i).is_some_and(|n| matches!(n.as_str(), "or" | "nor" | "and"));
            if !(forbid && carry) {
                forbid = false;
            }
            mult = 1.0;
            sign = 1.0;
            scope = if forbid { 2 } else { 0 };
            continue;
        }
        if find(NEGATE, t) {
            forbid = true;
            scope = 4;
        } else if find(LESS, t) {
            sign = -1.0;
            mult *= 0.7;
            scope = 3;
        } else if find(MORE, t) {
            mult *= 1.3;
            scope = 3;
        } else if find(STRONGER, t) {
            mult *= 1.6;
            scope = 3;
        } else if find(WEAKER, t) {
            mult *= 0.5;
            scope = 3;
        } else if find(STOP, t) || t.bytes().all(|b| b.is_ascii_digit()) {
            // Carries no meaning; modifiers keep waiting for their concept.
        } else {
            content += 1;
            unknown.push(t.to_owned());
            *terms.entry(stems[i].clone()).or_default() += 1.0;
            scope = scope.saturating_sub(1);
            if scope == 0 {
                mult = 1.0;
                sign = 1.0;
                forbid = false;
            }
        }
        i += 1;
    }
    let mut forbidden_terms = Vec::new();
    for h in &hits {
        let w = 0.5 * h.weight.min(1.5);
        if h.sign < 0.0 && !h.forbid {
            continue;
        }
        for t in h.concept.tags {
            let s = stem(t);
            if h.forbid {
                forbidden_terms.push(s);
            } else {
                let e = terms.entry(s).or_default();
                *e = e.max(w);
            }
        }
    }
    forbidden_terms.sort();
    forbidden_terms.dedup();
    terms.retain(|t, w| *w > 0.0 && !forbidden_terms.contains(t));
    Intent {
        prompt: prompt.trim().to_owned(),
        hits,
        terms: terms.into_iter().collect(),
        forbidden_terms,
        unknown,
        coverage: if content == 0 { 0.0 } else { understood as f32 / content as f32 },
    }
}

/// Vocabulary words close to `word`, for "did you mean" hints.
pub fn suggestions(word: &str, n: usize) -> Vec<&'static str> {
    let mut all: Vec<(usize, &'static str)> =
        LEXICON.iter().flat_map(|c| c.forms.iter()).filter(|f| !f.contains(' ')).map(|f| (edit_distance(word, f), *f)).collect();
    all.sort();
    all.into_iter().filter(|(d, _)| *d <= 3).take(n).map(|(_, f)| f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(i: &Intent) -> Vec<&'static str> {
        i.hits.iter().filter(|h| !h.forbid).map(|h| h.concept.key).collect()
    }

    #[test]
    fn stemming_meets_word_forms() {
        for (a, b) in [
            ("faded", "fade"),
            ("fading", "fade"),
            ("grainy", "grain"),
            ("glitches", "glitch"),
            ("warmer", "warm"),
            ("blurry", "blur"),
            ("colors", "color"),
        ] {
            assert_eq!(stem(a), stem(b), "{a} / {b}");
        }
    }

    #[test]
    fn phrases_win_over_their_words() {
        let i = parse("Teal and orange blockbuster, with no signal static");
        assert!(keys(&i).contains(&"teal_orange"));
        assert!(keys(&i).contains(&"static"), "'no signal' is a phrase, not a negation: {:?}", keys(&i));
    }

    #[test]
    fn modifiers_scale_turn_and_forbid() {
        let i = parse("very warm, slightly faded, less contrast and no grain or blur");
        let get = |k: &str| i.hits.iter().find(|h| h.concept.key == k).cloned();
        let warm = get("warm").expect("warm");
        let faded = get("faded").expect("faded");
        assert!(warm.weight > 1.0 && faded.weight < 1.0);
        assert!(get("contrast").expect("contrast").sign < 0.0);
        assert!(get("grain").expect("grain").forbid && get("blur").expect("blur").forbid, "negation carries across 'or'");
        assert!(!warm.forbid);
    }

    #[test]
    fn small_typos_are_understood() {
        let i = parse("vaporwve dreamey");
        assert!(keys(&i).contains(&"vaporwave"), "{:?}", keys(&i));
        assert!(i.hits.iter().any(|h| h.corrected.is_some()));
    }

    #[test]
    fn unknown_words_are_kept_for_library_search() {
        let i = parse("zorblax warm");
        assert_eq!(i.unknown, vec!["zorblax".to_owned()]);
        assert!(i.coverage > 0.4 && i.coverage < 0.6);
        assert!(i.terms.iter().any(|(t, _)| t == "zorblax"));
    }
}
