//! The timeline: every version of the look being worked on, as a tree.
//!
//! Nothing is ever lost: going back to an earlier version and changing something there starts a
//! new branch beside the old one. A version is a list of project nodes; nodes a change did not
//! touch are shared with the version before, so hundreds of versions stay small.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use neodag::{Node, NodeId};
use serde::{Deserialize, Serialize};

/// Versions kept. Past this, the oldest that nobody named, starred or saved go first.
const KEEP: usize = 500;

pub type VersionId = u32;

/// What kind of step made a version (its mark on the timeline).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A preset was opened, or a new look started.
    Start,
    /// A value changed.
    #[default]
    Value,
    /// Blocks were added, removed or moved.
    Shape,
    /// The controls changed.
    Control,
}

/// What a step did, for people: *what* changed, and from what to what where that says more.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Change {
    pub what: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    /// Why it was done, in a sentence, where that helps (steps made for the person).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    pub kind: Kind,
}

impl Change {
    pub fn new(kind: Kind, what: impl Into<String>) -> Self {
        Self { what: what.into(), kind, ..Self::default() }
    }

    /// "Glow 40% → 62%".
    pub fn text(&self) -> String {
        match (self.from.is_empty(), self.to.is_empty()) {
            (true, true) => self.what.clone(),
            (true, false) => format!("{}: {}", self.what, self.to),
            (false, _) => format!("{}: {} → {}", self.what, self.from, self.to),
        }
    }
}

/// One version of the look.
#[derive(Clone, Debug)]
pub struct Version {
    pub id: VersionId,
    pub parent: Option<VersionId>,
    pub nodes: Vec<Arc<Node>>,
    pub change: Change,
    /// A name given by the person.
    pub name: Option<String>,
    pub starred: bool,
    /// The preset it was saved as.
    pub saved_as: Option<NodeId>,
    /// When it was made, in seconds since 1970.
    pub at: u64,
    /// Bumped when a continuing change (a slider drag) updates it.
    pub touched: u32,
    /// The branch Redo follows.
    pub next: Option<VersionId>,
    /// Order among all changes of this run (the library's too), so Undo takes back the latest.
    pub seq: u64,
}

impl Version {
    /// Whether the person marked it as worth keeping.
    pub fn is_milestone(&self) -> bool {
        self.starred || self.name.is_some() || self.saved_as.is_some() || self.change.kind == Kind::Start
    }

    /// Its name, else what it changed.
    pub fn title(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.change.text())
    }
}

/// The versions, and which one is open.
#[derive(Clone, Debug, Default)]
pub struct History {
    versions: BTreeMap<VersionId, Version>,
    current: VersionId,
    next_id: VersionId,
}

impl History {
    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }

    pub fn len(&self) -> usize {
        self.versions.len()
    }

    pub fn current(&self) -> Option<&Version> {
        self.versions.get(&self.current)
    }

    pub fn current_mut(&mut self) -> Option<&mut Version> {
        self.versions.get_mut(&self.current)
    }

    pub fn get(&self, id: VersionId) -> Option<&Version> {
        self.versions.get(&id)
    }

    pub fn get_mut(&mut self, id: VersionId) -> Option<&mut Version> {
        self.versions.get_mut(&id)
    }

    /// Every version, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Version> {
        self.versions.values()
    }

    pub fn children(&self, id: VersionId) -> Vec<VersionId> {
        self.versions.values().filter(|v| v.parent == Some(id)).map(|v| v.id).collect()
    }

    /// From the current version back to the first.
    pub fn ancestry(&self) -> Vec<VersionId> {
        let mut out = Vec::new();
        let mut at = self.current();
        while let Some(v) = at {
            out.push(v.id);
            at = v.parent.and_then(|p| self.versions.get(&p));
        }
        out
    }

    /// Adds a version after the current one and moves to it. `nodes` share whatever is unchanged
    /// with the version they come after.
    pub fn push(&mut self, nodes: impl IntoIterator<Item = Node>, change: Change, at: u64, seq: u64) -> VersionId {
        let parent = self.current().map(|v| v.id);
        let nodes = self.share(nodes);
        let id = self.next_id;
        self.next_id += 1;
        if let Some(p) = parent.and_then(|p| self.versions.get_mut(&p)) {
            p.next = Some(id);
        }
        self.versions
            .insert(id, Version { id, parent, nodes, change, name: None, starred: false, saved_as: None, at, touched: 0, next: None, seq });
        self.current = id;
        self.prune();
        id
    }

    /// Updates the current version in place: the same drag, a little further.
    pub fn extend(&mut self, nodes: impl IntoIterator<Item = Node>, change: Change, at: u64) {
        let nodes = self.share(nodes);
        if let Some(v) = self.current_mut() {
            v.nodes = nodes;
            v.change.to = change.to;
            v.at = at;
            v.touched += 1;
        }
    }

    /// Takes over where blocks sit on the canvas, which makes no version.
    pub fn extend_layout(&mut self, nodes: impl IntoIterator<Item = Node>) {
        let nodes = self.share(nodes);
        if let Some(v) = self.current_mut() {
            v.nodes = nodes;
        }
    }

    /// Whether the current version can still be updated in place.
    pub fn is_open_ended(&self) -> bool {
        self.current().is_some_and(|v| v.parent.is_some() && v.name.is_none() && v.saved_as.is_none() && !v.starred)
            && self.children(self.current).is_empty()
    }

    fn share(&self, nodes: impl IntoIterator<Item = Node>) -> Vec<Arc<Node>> {
        let old: BTreeMap<&str, &Arc<Node>> =
            self.current().map(|v| v.nodes.iter().map(|n| (n.id.as_str(), n)).collect()).unwrap_or_default();
        nodes
            .into_iter()
            .map(|n| match old.get(n.id.as_str()) {
                Some(o) if ***o == n => Arc::clone(o),
                _ => Arc::new(n),
            })
            .collect()
    }

    /// Moves to a version; Redo goes on along the branch it is on.
    pub fn go(&mut self, id: VersionId) -> bool {
        if !self.versions.contains_key(&id) {
            return false;
        }
        self.current = id;
        let mut at = id;
        while let Some(p) = self.versions.get(&at).and_then(|v| v.parent) {
            if let Some(v) = self.versions.get_mut(&p) {
                v.next = Some(at);
            }
            at = p;
        }
        true
    }

    /// The version Redo goes to.
    pub fn redo_target(&self) -> Option<VersionId> {
        let v = self.current()?;
        v.next.filter(|n| self.versions.contains_key(n)).or_else(|| self.children(v.id).last().copied())
    }

    /// Removes a version nothing was built on.
    pub fn remove(&mut self, id: VersionId) -> bool {
        if id == self.current || !self.children(id).is_empty() {
            return false;
        }
        self.versions.remove(&id).is_some()
    }

    /// Drops the oldest plain versions past [`KEEP`]; what came after them moves up to theirs.
    fn prune(&mut self) {
        while self.versions.len() > KEEP {
            let keep: BTreeSet<VersionId> = self.ancestry().into_iter().take(KEEP / 2).collect();
            let Some(gone) = self.versions.values().find(|v| !v.is_milestone() && !keep.contains(&v.id)).map(|v| (v.id, v.parent)) else {
                return;
            };
            for v in self.versions.values_mut().filter(|v| v.parent == Some(gone.0)) {
                v.parent = gone.1;
            }
            self.versions.remove(&gone.0);
        }
    }

    // --------------------------------------------------------------------------------------------
    // Files

    /// The history as plain data: a pool of distinct nodes, and versions that list them.
    pub fn to_file(&self) -> HistoryFile {
        let mut pool: Vec<Node> = Vec::new();
        let mut seen: BTreeMap<*const Node, usize> = BTreeMap::new();
        let versions = self
            .versions
            .values()
            .map(|v| VersionFile {
                id: v.id,
                parent: v.parent,
                nodes: v
                    .nodes
                    .iter()
                    .map(|n| {
                        *seen.entry(Arc::as_ptr(n)).or_insert_with(|| {
                            pool.push((**n).clone());
                            pool.len() - 1
                        })
                    })
                    .collect(),
                change: v.change.clone(),
                name: v.name.clone(),
                starred: v.starred,
                saved_as: v.saved_as.clone(),
                at: v.at,
            })
            .collect();
        HistoryFile { nodes: pool, versions, current: self.current }
    }

    /// Reads a history back, giving its path ids room above `offset`. `None` when its versions do
    /// not add up.
    pub fn from_file(file: HistoryFile, offset: u64) -> Option<Self> {
        let pool: Vec<Arc<Node>> = file
            .nodes
            .into_iter()
            .map(|mut n| {
                for e in n.inputs_mut().into_iter().flatten() {
                    e.id = e.id.checked_add(offset)?;
                }
                Some(Arc::new(n))
            })
            .collect::<Option<_>>()?;
        let mut versions = BTreeMap::new();
        for (i, v) in file.versions.into_iter().enumerate() {
            let nodes = v.nodes.iter().map(|n| pool.get(*n).cloned()).collect::<Option<Vec<_>>>()?;
            // A parent is always older, so there can be no loop.
            let parent = v.parent.filter(|p| versions.contains_key(p));
            versions.insert(
                v.id,
                Version {
                    id: v.id,
                    parent,
                    nodes,
                    change: v.change,
                    name: v.name,
                    starred: v.starred,
                    saved_as: v.saved_as,
                    at: v.at,
                    touched: 0,
                    next: None,
                    seq: i as u64,
                },
            );
        }
        let next_id = versions.keys().max()?.checked_add(1)?;
        versions.contains_key(&file.current).then_some(Self { versions, current: file.current, next_id })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HistoryFile {
    pub nodes: Vec<Node>,
    pub versions: Vec<VersionFile>,
    pub current: VersionId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionFile {
    pub id: VersionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<VersionId>,
    pub nodes: Vec<usize>,
    #[serde(default)]
    pub change: Change,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starred: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_as: Option<NodeId>,
    #[serde(default)]
    pub at: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::Mode;

    fn node(name: &str) -> Node {
        Node::composite("project.look", name, Mode::Chain)
    }

    fn push(h: &mut History, name: &str) -> VersionId {
        h.push([node(name), Node::composite("project.out", "Result", Mode::Chain)], Change::new(Kind::Value, name), 0, 0)
    }

    #[test]
    fn going_back_and_changing_something_keeps_both_branches() {
        let mut h = History::default();
        let a = push(&mut h, "a");
        let b = push(&mut h, "b");
        let c = push(&mut h, "c");
        assert!(h.go(a));
        assert_eq!(h.redo_target(), Some(b));
        let d = push(&mut h, "d");
        assert_eq!(h.children(a), [b, d]);
        assert_eq!(h.ancestry(), [d, a]);
        // Redo follows the branch visited last.
        assert!(h.go(c));
        assert!(h.go(a));
        assert_eq!(h.redo_target(), Some(b));
    }

    #[test]
    fn unchanged_nodes_are_shared_between_versions_and_files() {
        let mut h = History::default();
        let a = push(&mut h, "a");
        let b = push(&mut h, "b");
        let out = |id| h.get(id).map(|v| Arc::as_ptr(&v.nodes[1]));
        assert_eq!(out(a), out(b));
        let f = h.to_file();
        assert_eq!(f.nodes.len(), 3);
        let text = serde_json::to_string(&f).expect("write");
        let back = History::from_file(serde_json::from_str(&text).expect("read"), 100).expect("history");
        assert_eq!(back.ancestry(), h.ancestry());
        assert_eq!(back.len(), 2);
    }

    #[test]
    fn old_plain_versions_go_first_and_milestones_stay() {
        let mut h = History::default();
        let first = push(&mut h, "start");
        for v in h.versions.values_mut() {
            v.starred = true;
        }
        for i in 0..KEEP + 40 {
            push(&mut h, &i.to_string());
        }
        assert_eq!(h.len(), KEEP);
        assert!(h.get(first).is_some());
        assert_eq!(h.ancestry().last(), Some(&first));
    }
}
