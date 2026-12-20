//! Finding library nodes by what they are called: names, tags, ids and descriptions.
//!
//! A node's relevance to a prompt balances *recall* (how much of what the prompt says the node
//! covers, weighted by how rare each word is in the library) against *precision* (how much of what
//! the node is about the prompt mentions). So "warm" finds the Warm node before a whole summer look
//! that merely includes warmth, while "analog summer" finds that look.

use std::collections::{BTreeMap, BTreeSet};

use neodag::{Graph, NodeId};

use crate::lexicon::STOP;
use crate::text::{normalize, stem};

#[derive(Clone, Debug)]
struct Doc {
    id: NodeId,
    /// Stem → field weight (the best field the word appears in).
    words: BTreeMap<String, f32>,
    /// Stems of the node's tags and name: what it is *about*.
    about: BTreeSet<String>,
    /// Stems of its name.
    name: BTreeSet<String>,
}

/// A searchable view of a graph's composite nodes.
#[derive(Clone, Debug, Default)]
pub struct Index {
    docs: Vec<Doc>,
    idf: BTreeMap<String, f32>,
}

/// How well one node answers a prompt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Relevance {
    /// Balanced score, 0..1.
    pub score: f32,
    pub recall: f32,
    pub precision: f32,
    /// Prompt stems the node covers.
    pub matched: Vec<String>,
}

fn words_of(text: &str) -> Vec<String> {
    normalize(text).iter().map(|t| stem(t)).collect()
}

impl Index {
    pub fn build(g: &Graph) -> Self {
        let mut docs = Vec::new();
        for n in g.composites() {
            let mut words: BTreeMap<String, f32> = BTreeMap::new();
            let mut about = BTreeSet::new();
            let mut add = |ws: Vec<String>, w: f32, about_too: bool, about: &mut BTreeSet<String>| {
                for s in ws {
                    if about_too {
                        about.insert(s.clone());
                    }
                    let e = words.entry(s).or_default();
                    *e = e.max(w);
                }
            };
            for t in &n.tags {
                add(words_of(t), 1.0, true, &mut about);
            }
            add(words_of(&n.name), 1.0, true, &mut about);
            add(words_of(n.id.split_once('.').map_or(n.id.as_str(), |(_, rest)| rest)), 0.8, false, &mut about);
            add(words_of(&n.family), 0.3, false, &mut about);
            add(words_of(&n.description), 0.45, false, &mut about);
            // "Teal & Orange" is named by its teal and its orange, not by its "and".
            let name = words_of(&n.name).into_iter().filter(|w| w.len() > 1 && !STOP.contains(&w.as_str())).collect();
            docs.push(Doc { id: n.id.clone(), words, about, name });
        }
        let mut df: BTreeMap<String, usize> = BTreeMap::new();
        for d in &docs {
            for w in d.words.keys() {
                *df.entry(w.clone()).or_default() += 1;
            }
        }
        let n = docs.len().max(1) as f32;
        let idf = df.into_iter().map(|(w, c)| (w, (1.0 + n / c as f32).ln())).collect();
        Self { docs, idf }
    }

    fn idf(&self, w: &str) -> f32 {
        // A word no node uses is maximally specific.
        self.idf.get(w).copied().unwrap_or_else(|| (1.0 + self.docs.len().max(1) as f32).ln())
    }

    /// Scores every node against weighted prompt terms. Terms in `covered` (already answered by
    /// chosen nodes) count for a quarter; nodes tagged with a `forbidden` stem score zero.
    pub fn score(&self, terms: &[(String, f32)], covered: &BTreeSet<String>, forbidden: &[String]) -> BTreeMap<NodeId, Relevance> {
        let weight = |t: &str, w: f32| w * self.idf(t) * if covered.contains(t) { 0.25 } else { 1.0 };
        let total: f32 = terms.iter().map(|(t, w)| weight(t, *w)).sum();
        let mut out = BTreeMap::new();
        if total <= 0.0 {
            return out;
        }
        for d in &self.docs {
            if forbidden.iter().any(|f| d.about.contains(f)) {
                continue;
            }
            let mut got = 0.0;
            let mut matched = Vec::new();
            for (t, w) in terms {
                if let Some(fw) = d.words.get(t) {
                    got += weight(t, *w) * fw;
                    matched.push(t.clone());
                }
            }
            if matched.is_empty() {
                continue;
            }
            let recall = (got / total).min(1.0);
            let hits = d.about.iter().filter(|a| terms.iter().any(|(t, _)| t == *a)).count();
            let precision = if d.about.is_empty() { 0.0 } else { hits as f32 / d.about.len() as f32 };
            let mut score = if recall + precision > 0.0 { 2.0 * precision * recall / (precision + recall) } else { 0.0 };
            // Naming a node is the clearest way to ask for it.
            if !d.name.is_empty() && d.name.iter().all(|w| terms.iter().any(|(t, tw)| t == w && *tw >= 1.0)) {
                score = score.max(0.85 + 0.15 * recall);
            }
            out.insert(d.id.clone(), Relevance { score: score.min(1.0), recall, precision, matched });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::parse;

    fn best(index: &Index, prompt: &str) -> Vec<(NodeId, f32)> {
        let i = parse(prompt);
        let mut v: Vec<(NodeId, f32)> =
            index.score(&i.terms, &BTreeSet::new(), &i.forbidden_terms).into_iter().map(|(k, r)| (k, r.score)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }

    #[test]
    fn specific_words_find_specific_nodes_and_names_find_looks() {
        let g = neodag::stock::graph().expect("stock");
        let index = Index::build(&g);
        let warm = best(&index, "warm");
        assert!(warm[0].0.starts_with("m."), "a plain adjustment answers a plain word: {:?}", &warm[..3]);
        let vapor = best(&index, "vaporwave");
        assert!(vapor[..3].iter().any(|(id, _)| id.contains("vapor")), "{:?}", &vapor[..3]);
        let noir = best(&index, "neon noir");
        assert_eq!(noir[0].0, "s.neon_noir", "{:?}", &noir[..3]);
        let none = best(&index, "warm without grain");
        assert!(none.iter().all(|(id, _)| !g.node(id).is_some_and(|n| n.tags.iter().any(|t| t == "grain"))), "forbidden tags are left out");
    }
}
