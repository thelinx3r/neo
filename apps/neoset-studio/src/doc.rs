//! The open document: the NeoDAG, where it is saved, and its history.
//!
//! The graph changes only through [`neodag::Command`]s run by [`Document::run`] (or a group of
//! them by [`Document::run_group`]), so everything done by hand is also something a script, the
//! command line or NeoAgent can do. Undo keeps whole snapshots of the graph: commands need no
//! inverse, and a snapshot of the stock library is a few hundred kilobytes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use neodag::{Command, Graph, Outcome};

/// Steps kept for undo.
const HISTORY: usize = 200;
/// Repeated changes to the same setting within this time merge into one undo step (a slider
/// drag is one step, not sixty).
const MERGE_WINDOW: Duration = Duration::from_millis(900);

#[derive(Clone, Debug)]
struct Step {
    graph: Arc<Graph>,
    label: String,
}

/// The open NeoDAG.
#[derive(Debug)]
pub struct Document {
    graph: Arc<Graph>,
    pub path: Option<PathBuf>,
    /// Bumped by every change that can change a picture.
    content_rev: u64,
    /// Bumped by every change, layout included.
    rev: u64,
    saved_rev: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    merge: Option<(String, Instant)>,
}

impl Document {
    pub fn new(graph: Graph, path: Option<PathBuf>) -> Self {
        Self { graph: Arc::new(graph), path, content_rev: 1, rev: 1, saved_rev: 1, undo: Vec::new(), redo: Vec::new(), merge: None }
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// A shared handle to the current graph (for background work).
    pub fn shared(&self) -> Arc<Graph> {
        Arc::clone(&self.graph)
    }

    pub fn content_rev(&self) -> u64 {
        self.content_rev
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn is_dirty(&self) -> bool {
        self.rev != self.saved_rev
    }

    pub fn mark_saved(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.saved_rev = self.rev;
    }

    /// The file name shown in the title bar.
    pub fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| crate::i18n::tr("Stock NeoDAG").to_owned(), |n| n.to_string_lossy().into_owned())
    }

    /// Runs one command. Commands with the same `merge` key in quick succession share one undo
    /// step.
    pub fn run(&mut self, cmd: &Command, merge: Option<&str>) -> Result<Outcome, neodag::Error> {
        let mut next = (*self.graph).clone();
        let outcome = cmd.apply(&mut next)?;
        let now = Instant::now();
        let merging = match (&self.merge, merge) {
            (Some((last, at)), Some(key)) => last == key && now.duration_since(*at) < MERGE_WINDOW,
            _ => false,
        };
        if !merging {
            self.push_undo(outcome.message.clone());
        }
        self.merge = merge.map(|k| (k.to_owned(), now));
        self.commit(next, !cmd.is_layout_only());
        Ok(outcome)
    }

    /// Runs commands as one undo step; nothing changes unless all of them succeed.
    pub fn run_group(&mut self, label: &str, cmds: &[Command]) -> Result<Vec<Outcome>, neodag::Error> {
        let mut next = (*self.graph).clone();
        let mut outcomes = Vec::with_capacity(cmds.len());
        for cmd in cmds {
            outcomes.push(cmd.apply(&mut next)?);
        }
        self.push_undo(label.to_owned());
        self.merge = None;
        self.commit(next, cmds.iter().any(|c| !c.is_layout_only()));
        Ok(outcomes)
    }

    /// Replaces the whole graph (opening a file) and forgets the history.
    pub fn replace(&mut self, graph: Graph, path: Option<PathBuf>) {
        *self = Self::new(graph, path);
        // A new document is a new picture even if the numbers repeat.
        self.content_rev = next_epoch();
        self.rev = self.content_rev;
        self.saved_rev = self.rev;
    }

    fn push_undo(&mut self, label: String) {
        self.undo.push(Step { graph: Arc::clone(&self.graph), label });
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn commit(&mut self, next: Graph, content: bool) {
        self.graph = Arc::new(next);
        self.rev += 1;
        if content {
            self.content_rev = self.rev;
        }
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }

    /// Steps back; returns what was undone.
    pub fn undo(&mut self) -> Option<String> {
        let step = self.undo.pop()?;
        let current = std::mem::replace(&mut self.graph, step.graph);
        self.redo.push(Step { graph: current, label: step.label.clone() });
        self.after_jump();
        Some(step.label)
    }

    /// Steps forward again; returns what was redone.
    pub fn redo(&mut self) -> Option<String> {
        let step = self.redo.pop()?;
        let current = std::mem::replace(&mut self.graph, step.graph);
        self.undo.push(Step { graph: current, label: step.label.clone() });
        self.after_jump();
        Some(step.label)
    }

    fn after_jump(&mut self) {
        self.merge = None;
        self.rev += 1;
        self.content_rev = self.rev;
    }
}

/// Revision numbers that never repeat across documents of one run.
fn next_epoch() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static EPOCH: AtomicU64 = AtomicU64::new(1);
    EPOCH.fetch_add(1, Ordering::Relaxed) << 32
}

#[cfg(test)]
mod tests {
    use super::*;
    use neodag::{Binding, Mode};

    fn doc() -> Document {
        let g = Graph::new();
        let id = g.fresh_node_id("u", "test");
        let cmd = Command::NodeCreate {
            id: Some(id),
            name: "Test".into(),
            mode: Mode::Chain,
            family: String::new(),
            tags: vec![],
            description: String::new(),
        };
        let mut d = Document::new(g, None);
        assert!(d.run(&cmd, None).is_ok());
        d
    }

    fn first_composite(d: &Document) -> String {
        d.graph().nodes().find(|n| !n.is_genesis()).map(|n| n.id.clone()).unwrap_or_default()
    }

    #[test]
    fn undo_and_redo_walk_the_history() {
        let mut d = doc();
        let id = first_composite(&d);
        let before = d.graph().clone();
        let r = d.run(
            &Command::PathConnect {
                parent: id,
                source: "g.exposure".into(),
                index: None,
                values: Default::default(),
                opacity: None,
                blend: None,
            },
            None,
        );
        assert!(r.is_ok());
        assert_ne!(d.graph(), &before);
        assert!(d.undo().is_some());
        assert_eq!(d.graph(), &before);
        assert!(d.redo().is_some());
        assert_ne!(d.graph(), &before);
    }

    #[test]
    fn a_slider_drag_is_one_undo_step() {
        let mut d = doc();
        let id = first_composite(&d);
        let edge = d
            .run(
                &Command::PathConnect {
                    parent: id.clone(),
                    source: "g.exposure".into(),
                    index: None,
                    values: Default::default(),
                    opacity: None,
                    blend: None,
                },
                None,
            )
            .ok()
            .and_then(|o| o.edge)
            .unwrap_or_default();
        let connected = d.graph().clone();
        for i in 0..10 {
            let cmd = Command::PathSet {
                parent: id.clone(),
                edge,
                opacity: Some(Binding::num(i as f64 / 10.0)),
                blend: None,
                mask: None,
                enabled: None,
                label: None,
            };
            assert!(d.run(&cmd, Some("opacity")).is_ok());
        }
        assert!(d.undo().is_some());
        assert_eq!(d.graph(), &connected);
    }

    #[test]
    fn a_failed_group_changes_nothing() {
        let mut d = doc();
        let id = first_composite(&d);
        let before = d.graph().clone();
        let rev = d.content_rev();
        let cmds = [
            Command::PathConnect {
                parent: id,
                source: "g.exposure".into(),
                index: None,
                values: Default::default(),
                opacity: None,
                blend: None,
            },
            Command::NodeDelete { id: "no.such.node".into() },
        ];
        assert!(d.run_group("Both", &cmds).is_err());
        assert_eq!(d.graph(), &before);
        assert_eq!(d.content_rev(), rev);
    }

    #[test]
    fn moving_a_node_does_not_change_the_picture() {
        let mut d = doc();
        let id = first_composite(&d);
        let rev = d.content_rev();
        assert!(d.run(&Command::NodeMove { id, pos: [10.0, 20.0] }, None).is_ok());
        assert_eq!(d.content_rev(), rev);
        assert!(d.is_dirty());
    }
}
