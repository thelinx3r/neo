//! The open document: the preset library, the look being worked on, and its timeline.
//!
//! The graph changes only through [`neodag::Command`]s, so everything done by hand is also
//! something a script or the command line can do. Two kinds of change are kept apart:
//!
//! - changes to **the look** (`neoset.look.*`, `neoset.block.*`, `neoset.control.*`) make a new
//!   version on the [`History`] timeline and never touch the library;
//! - changes to **the library** (editing a shared node, deleting a preset) are steps of their own.
//!
//! Undo takes back whichever came last.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use neodag::project::{self, LOOK, LOOSE};
use neodag::{BlendMode, Command, EdgeId, Graph, Mode, Node, NodeId, Origin, Outcome, ParamKind, ParamSpec, Value};
use serde::{Deserialize, Serialize};

use crate::history::{Change, History, HistoryFile, Kind, VersionId};
use crate::i18n::{tr, trf};

/// Library steps kept for undo.
const LIBRARY_STEPS: usize = 100;
/// Repeated changes to the same setting within this time are one step (a slider drag is one
/// version, not sixty).
const MERGE_WINDOW: Duration = Duration::from_millis(900);

/// A change to the library: the nodes it changed, before and after (`None`: not there).
#[derive(Clone, Debug)]
struct LibraryStep {
    nodes: Vec<(NodeId, Option<Node>, Option<Node>)>,
    label: String,
    seq: u64,
}

/// The library, the look and its history.
#[derive(Debug)]
pub struct Document {
    /// The library and the look together: what commands work on.
    graph: Arc<Graph>,
    library: Arc<Graph>,
    look: Arc<Graph>,
    pub history: History,
    library_undo: Vec<LibraryStep>,
    library_redo: Vec<LibraryStep>,
    clock: u64,
    library_rev: u64,
    look_rev: u64,
    /// Counts layout changes too.
    rev: u64,
    merge: Option<(String, Instant)>,
    /// The project file the look is kept in, if any.
    pub path: Option<PathBuf>,
    /// What was painted over the subject that was found in the picture.
    pub painted: Painted,
}

impl Document {
    /// A document with this library and an empty look.
    pub fn new(library: Graph) -> Self {
        let mut graph = library;
        if let Err(e) = project::start(&mut graph, tr("New look")) {
            eprintln!("neoset: could not start a look: {e}");
        }
        let mut d = Self {
            library: Arc::new(project::library(&graph)),
            look: Arc::new(project::extract(&graph)),
            graph: Arc::new(graph),
            history: History::default(),
            library_undo: Vec::new(),
            library_redo: Vec::new(),
            clock: 0,
            library_rev: 1,
            look_rev: 1,
            rev: 1,
            merge: None,
            path: None,
            painted: Painted::default(),
        };
        d.push_version(Change::new(Kind::Start, tr("New look")));
        d
    }

    /// The library and the look as they are now, to keep or hand on.
    pub fn snapshot(&self) -> Arc<Graph> {
        Arc::clone(&self.graph)
    }

    /// The library and the look together.
    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// The library alone (what the library's thumbnails are rendered from).
    pub fn library(&self) -> &Arc<Graph> {
        &self.library
    }

    /// The look alone, with the basic effects: small, and all that rendering it takes.
    pub fn look(&self) -> &Arc<Graph> {
        &self.look
    }

    /// Bumped by every change to the library that can change a picture.
    pub fn library_rev(&self) -> u64 {
        self.library_rev
    }

    /// Bumped by every change to the look that can change the picture.
    pub fn look_rev(&self) -> u64 {
        self.look_rev
    }

    /// Bumped by every change at all.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn look_name(&self) -> &str {
        self.graph.node(LOOK).map_or("", |n| n.name.as_str())
    }

    /// Whether the look has no blocks yet.
    pub fn is_blank(&self) -> bool {
        [LOOK, LOOSE].iter().all(|r| self.graph.node(r).is_none_or(|n| n.inputs().is_empty()))
    }

    /// The person's own preset that Save updates: the one this branch was last saved as, else the
    /// one it was opened from.
    pub fn preset(&self) -> Option<&Node> {
        for id in self.history.ancestry() {
            let v = self.history.get(id)?;
            if let Some(n) = v.saved_as.as_deref().and_then(|s| self.library.node(s)) {
                return Some(n);
            }
            if v.change.kind == Kind::Start {
                break;
            }
        }
        project::origin(&self.graph).filter(|n| n.origin != Origin::Stock && !n.is_genesis())
    }

    /// The preset the look was opened from.
    pub fn origin(&self) -> Option<&Node> {
        project::origin(&self.graph)
    }

    /// Whether the look differs from what was last opened or saved.
    pub fn is_changed(&self) -> bool {
        self.history.current().is_some_and(|v| v.saved_as.is_none() && v.change.kind != Kind::Start)
    }

    // ----------------------------------------------------------------------------------------
    // Changing it

    /// Runs one command. Commands with the same `merge` key in quick succession are one step.
    pub fn run(&mut self, cmd: &Command, merge: Option<&str>) -> Result<Outcome, neodag::Error> {
        let mut next = (*self.graph).clone();
        let outcome = cmd.apply(&mut next)?;
        if let Command::LookSave { path, .. } = cmd {
            self.saved(next, outcome.node.clone(), path.is_empty());
            return Ok(outcome);
        }
        if cmd.is_project() {
            let change = describe(cmd, &self.graph, &next, &outcome);
            self.commit_look(next, change, merge, cmd.is_layout_only());
        } else {
            self.commit_library(next, outcome.message.clone(), merge, cmd.is_layout_only());
        }
        Ok(outcome)
    }

    /// Runs commands as one step; nothing changes unless all of them succeed.
    pub fn run_group(&mut self, label: &str, cmds: &[Command], merge: Option<&str>) -> Result<Vec<Outcome>, neodag::Error> {
        let mut next = (*self.graph).clone();
        let mut outcomes = Vec::with_capacity(cmds.len());
        for cmd in cmds {
            outcomes.push(cmd.apply(&mut next)?);
        }
        let layout = cmds.iter().all(Command::is_layout_only);
        if cmds.iter().all(Command::is_project) {
            let kind = cmds.iter().map(kind_of).find(|k| *k != Kind::Value).unwrap_or_default();
            self.commit_look(next, Change::new(kind, label), merge, layout);
        } else {
            self.commit_library(next, label.to_owned(), merge, layout);
        }
        Ok(outcomes)
    }

    /// Makes `nodes` (a whole look: the nodes a version holds, see [`Self::look_nodes`]) the look,
    /// as one step called `title`. `why` says why in a sentence, or is empty. Nothing changes
    /// when the nodes do not make a sound look.
    pub fn adopt(&mut self, nodes: impl IntoIterator<Item = Node>, title: &str, why: &str) -> Result<(), neodag::Error> {
        let mut next = (*self.graph).clone();
        project::restore(&mut next, nodes)?;
        let change = Change { why: why.to_owned(), ..Change::new(Kind::Shape, title) };
        self.commit_look(next, change, None, false);
        Ok(())
    }

    /// The nodes the look is made of.
    pub fn look_nodes(&self) -> Vec<Node> {
        project::nodes(&self.graph).cloned().collect()
    }

    /// Says why the current version was made.
    pub fn explain(&mut self, why: &str) {
        if let Some(v) = self.history.current_mut() {
            why.clone_into(&mut v.change.why);
        }
    }

    fn commit_look(&mut self, next: Graph, change: Change, merge: Option<&str>, layout: bool) {
        let now = Instant::now();
        let merging = match (&self.merge, merge) {
            (Some((last, at)), Some(key)) => {
                last == key && now.duration_since(*at) < MERGE_WINDOW && (layout || self.history.is_open_ended())
            }
            _ => false,
        };
        self.merge = merge.map(|k| (k.to_owned(), now));
        self.graph = Arc::new(next);
        self.look = Arc::new(project::extract(&self.graph));
        self.rev += 1;
        if layout {
            // Where blocks sit on the canvas is kept, but is no version of the look.
            self.history.extend_layout(project::nodes(&self.graph).cloned());
            return;
        }
        self.look_rev = self.rev;
        if merging {
            self.history.extend(project::nodes(&self.graph).cloned(), change, unix_now());
        } else {
            self.push_version(change);
        }
    }

    fn push_version(&mut self, change: Change) {
        self.clock += 1;
        self.history.push(project::nodes(&self.graph).cloned(), change, unix_now(), self.clock);
    }

    fn commit_library(&mut self, next: Graph, label: String, merge: Option<&str>, layout: bool) {
        let now = Instant::now();
        let changed = difference(&self.graph, &next);
        let merging = match (&self.merge, merge) {
            (Some((last, at)), Some(key)) => last == key && now.duration_since(*at) < MERGE_WINDOW,
            _ => false,
        };
        self.merge = merge.map(|k| (k.to_owned(), now));
        match self.library_undo.last_mut().filter(|_| merging) {
            Some(step) => {
                for (id, before, after) in changed {
                    match step.nodes.iter_mut().find(|(i, _, _)| *i == id) {
                        Some(slot) => slot.2 = after,
                        None => step.nodes.push((id, before, after)),
                    }
                }
            }
            None => {
                self.clock += 1;
                self.library_undo.push(LibraryStep { nodes: changed, label, seq: self.clock });
                if self.library_undo.len() > LIBRARY_STEPS {
                    self.library_undo.remove(0);
                }
                self.library_redo.clear();
            }
        }
        self.set_library(next, layout);
    }

    fn set_library(&mut self, next: Graph, layout: bool) {
        self.library = Arc::new(project::library(&next));
        self.graph = Arc::new(next);
        self.rev += 1;
        if !layout {
            self.library_rev = self.rev;
        }
    }

    /// The library has a new or changed preset. When it is the whole look, the look goes on under
    /// that name and this version remembers that it was saved.
    fn saved(&mut self, next: Graph, id: Option<NodeId>, whole: bool) {
        self.set_library(next, false);
        self.merge = None;
        if !whole {
            return;
        }
        if let Some(name) = id.as_deref().and_then(|id| self.library.node(id)).map(|n| n.name.clone())
            && name != self.look_name()
        {
            let mut named = (*self.graph).clone();
            let rename = Command::NodeSet { id: LOOK.into(), name: Some(name), mode: None, family: None, tags: None, description: None };
            if rename.apply(&mut named).is_ok() {
                self.commit_look(named, Change::default(), None, true);
            }
        }
        if let Some(v) = self.history.current_mut() {
            v.saved_as = id;
        }
    }

    // ----------------------------------------------------------------------------------------
    // Going back and forth

    fn library_step_is_last(&self) -> bool {
        match (self.library_undo.last(), self.history.current()) {
            (Some(l), Some(v)) => l.seq > v.seq,
            (Some(_), None) => true,
            _ => false,
        }
    }

    pub fn undo_label(&self) -> Option<String> {
        if self.library_step_is_last() {
            return self.library_undo.last().map(|s| s.label.clone());
        }
        self.history.current().filter(|v| v.parent.is_some()).map(|v| v.change.text())
    }

    fn library_redo_is_next(&self) -> bool {
        match (self.library_redo.last(), self.history.redo_target().and_then(|id| self.history.get(id))) {
            (Some(l), Some(v)) => l.seq < v.seq,
            (Some(_), None) => true,
            _ => false,
        }
    }

    pub fn redo_label(&self) -> Option<String> {
        if self.library_redo_is_next() {
            return self.library_redo.last().map(|s| s.label.clone());
        }
        self.history.redo_target().and_then(|id| self.history.get(id)).map(|v| v.change.text())
    }

    /// Steps back; returns what was undone.
    pub fn undo(&mut self) -> Option<String> {
        let label = self.undo_label()?;
        if self.library_step_is_last() {
            let step = self.library_undo.pop()?;
            self.apply_library(step.nodes.iter().map(|(id, before, _)| (id.clone(), before.clone())));
            self.library_redo.push(step);
        } else {
            let parent = self.history.current()?.parent?;
            self.go(parent).ok()?;
        }
        Some(label)
    }

    /// Steps forward again; returns what was redone.
    pub fn redo(&mut self) -> Option<String> {
        let label = self.redo_label()?;
        if self.library_redo_is_next() {
            let step = self.library_redo.pop()?;
            self.apply_library(step.nodes.iter().map(|(id, _, after)| (id.clone(), after.clone())));
            self.library_undo.push(step);
        } else {
            let next = self.history.redo_target()?;
            self.go(next).ok()?;
        }
        Some(label)
    }

    fn apply_library(&mut self, nodes: impl Iterator<Item = (NodeId, Option<Node>)>) {
        let mut next = (*self.graph).clone();
        for (id, node) in nodes {
            // In any order that holds: a step's nodes were consistent before and after it.
            match node {
                Some(n) if next.node(&id).is_some() => drop(next.replace(n)),
                Some(n) => drop(next.insert(n)),
                None => drop(next.remove(&id)),
            }
        }
        self.merge = None;
        self.set_library(next, false);
    }

    /// Opens a version of the timeline.
    pub fn go(&mut self, id: VersionId) -> Result<(), neodag::Error> {
        let v = self.history.get(id).ok_or_else(|| neodag::Error::Invalid(tr("That version is gone").into()))?;
        let mut next = (*self.graph).clone();
        project::restore(&mut next, v.nodes.iter().map(|n| (**n).clone()))?;
        self.history.go(id);
        self.graph = Arc::new(next);
        self.look = Arc::new(project::extract(&self.graph));
        self.merge = None;
        self.rev += 1;
        self.look_rev = self.rev;
        Ok(())
    }

    /// A version as a graph of its own, to render it.
    pub fn version_graph(&self, id: VersionId) -> Option<Graph> {
        let mut g = Graph::new();
        project::restore(&mut g, self.history.get(id)?.nodes.iter().map(|n| (**n).clone())).ok()?;
        Some(g)
    }

    /// Replaces the library (importing or resetting it); the look stays.
    pub fn replace_library(&mut self, library: &Graph, label: &str) {
        let next = project::combine(library, &self.graph);
        self.commit_library(next, label.to_owned(), None, false);
    }

    // ----------------------------------------------------------------------------------------
    // Project files

    /// The look and its timeline as a project file.
    pub fn to_project(&self, picture: Option<&Path>) -> String {
        let file = ProjectFile {
            format: FORMAT.into(),
            version: VERSION,
            picture: picture.map(|p| p.to_string_lossy().into_owned()),
            subject: self.painted.clone(),
            history: self.history.to_file(),
        };
        serde_json::to_string(&file).unwrap_or_default()
    }

    /// Opens a project file's look and timeline; returns the picture it was made on.
    pub fn open_project(&mut self, text: &str) -> Result<Option<PathBuf>, String> {
        let file = ProjectFile::parse(text)?;
        let offset = self.graph.nodes().flat_map(|n| n.inputs()).map(|e| e.id).max().unwrap_or(0) + 1;
        let history = History::from_file(file.history, offset).ok_or_else(|| tr("The project file is damaged").to_owned())?;
        // Every version must open before any of them replaces what is there.
        let mut probe = Graph::new();
        for v in history.iter() {
            project::restore(&mut probe, v.nodes.iter().map(|n| (**n).clone())).map_err(|e| e.to_string())?;
        }
        let current = history.current().map(|v| v.id).ok_or_else(|| tr("The project file is damaged").to_owned())?;
        self.clock += history.len() as u64 + 1;
        self.history = history;
        self.go(current).map_err(|e| e.to_string())?;
        self.painted = file.subject;
        Ok(file.picture.map(PathBuf::from))
    }
}

/// Tells project files from others.
pub const FORMAT: &str = "neoset-project";
const VERSION: u32 = 1;
/// Largest project file read (64 MiB).
const MAX_PROJECT: usize = 64 << 20;

/// What a person painted to put the picture's subject right.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Painted {
    /// Only what is painted is the subject, not what was found.
    pub from_nothing: bool,
    pub strokes: Vec<neosubject::Stroke>,
}

impl Painted {
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && !self.from_nothing
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectFile {
    format: String,
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    picture: Option<String>,
    #[serde(default, skip_serializing_if = "Painted::is_empty")]
    subject: Painted,
    #[serde(flatten)]
    history: HistoryFile,
}

impl ProjectFile {
    fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_PROJECT {
            return Err(tr("The project file is too large").into());
        }
        let f: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if f.format != FORMAT {
            return Err(tr("That is not a NeoSet project").into());
        }
        if f.version == 0 || f.version > VERSION {
            return Err(tr("The project was made by a newer NeoSet").into());
        }
        Ok(f)
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The library nodes that differ between two graphs: before and after.
fn difference(a: &Graph, b: &Graph) -> Vec<(NodeId, Option<Node>, Option<Node>)> {
    let ids: BTreeSet<&str> = a.nodes().chain(b.nodes()).map(|n| n.id.as_str()).filter(|id| !project::is_project(id)).collect();
    ids.into_iter().filter(|id| a.node(id) != b.node(id)).map(|id| (id.to_owned(), a.node(id).cloned(), b.node(id).cloned())).collect()
}

// ------------------------------------------------------------------------------------------------
// What a change is called

/// Whether a number is a share, shown as a percentage: it runs from 0 to about 1 without a unit.
pub fn is_share(spec: &ParamSpec) -> bool {
    match &spec.kind {
        ParamKind::Number { min, max, unit, .. } => *min >= -1.0 && *min <= 0.0 && *max >= 0.5 && *max <= 2.0 && unit.suffix().is_empty(),
        _ => false,
    }
}

/// A value as people read it: "62%", "14 px", "On", "Soft light".
pub fn show_value(spec: &ParamSpec, v: &Value) -> String {
    match (&spec.kind, v) {
        (_, Value::Num(x)) if is_share(spec) => format!("{:.0}%", x * 100.0),
        (ParamKind::Number { min, max, unit, .. }, Value::Num(x)) => {
            let decimals = if max - min >= 50.0 { 0 } else { 2 };
            format!("{x:.decimals$}{}", unit.suffix())
        }
        (ParamKind::Int { unit, .. }, Value::Num(x)) => format!("{x:.0}{}", unit.suffix()),
        (_, Value::Bool(b)) => tr(if *b { "On" } else { "Off" }).to_owned(),
        (_, Value::Text(t)) => crate::panels::choice_label(t),
        (_, Value::Color(c)) => {
            let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!("#{:02x}{:02x}{:02x}", f(c[0]), f(c[1]), f(c[2]))
        }
        (_, Value::Num(x)) => format!("{x:.2}"),
    }
}

/// The name of the block at `path` (the look's own for an empty one).
pub fn block_title(g: &Graph, path: &[EdgeId]) -> String {
    if path.is_empty() {
        return g.node(LOOK).map(|n| n.name.clone()).unwrap_or_default();
    }
    // An effect wrapped in a block of its own goes by the block's name.
    if path.len() > 1
        && let Some(outer) = project::locate(g, &path[..path.len() - 1])
        && project::wrapped_effect(g, outer.node).is_some()
    {
        return tr(outer.name()).to_owned();
    }
    project::locate(g, path).map(|p| tr(p.name()).to_owned()).unwrap_or_default()
}

fn kind_of(cmd: &Command) -> Kind {
    match cmd {
        Command::LookOpen { .. } | Command::LookNew { .. } => Kind::Start,
        Command::ControlAdd { .. }
        | Command::ControlAttach { .. }
        | Command::ControlDetach { .. }
        | Command::ControlRange { .. }
        | Command::ControlSet { .. }
        | Command::ControlRemove { .. } => Kind::Control,
        Command::BlockValue { .. } => Kind::Value,
        Command::BlockSet { name: None, mode: None, .. } => Kind::Value,
        _ => Kind::Shape,
    }
}

fn describe(cmd: &Command, before: &Graph, after: &Graph, outcome: &Outcome) -> Change {
    let kind = kind_of(cmd);
    match cmd {
        Command::BlockValue { path, setting, .. } => {
            let spec = project::setting_spec(before, path, setting.as_deref());
            let show = |g: &Graph| match (&spec, project::value_at(g, path, setting.as_deref())) {
                (Some(s), Some(v)) => show_value(s, &v),
                _ => String::new(),
            };
            let what = match (path.is_empty(), &spec, setting) {
                (true, _, None) => tr("Overall strength").to_owned(),
                (true, Some(s), _) => tr(&s.name).to_owned(),
                (false, _, None) => trf("{block} strength", &[("block", &block_title(before, path))]),
                (false, Some(s), _) => format!("{} · {}", block_title(before, path), tr(&s.name)),
                _ => block_title(before, path),
            };
            Change { what, from: show(before), to: show(after), kind, ..Change::default() }
        }
        Command::BlockSet { path, name, blend, mask, mode, .. } => {
            let block = block_title(before, path);
            let was = project::edge_at(before, path).and_then(|(p, e)| before.edge(&p, e).cloned());
            if let Some(n) = name {
                return Change { what: tr("Renamed").into(), from: block, to: n.trim().to_owned(), kind, ..Change::default() };
            }
            if let Some(m) = mode {
                let to = tr(mode_label(*m)).to_lowercase();
                return Change { what: trf("{block} runs its blocks", &[("block", &block)]), to, kind, ..Change::default() };
            }
            if let Some(b) = blend {
                let from = was.as_ref().map_or(BlendMode::Normal, |e| e.blend);
                return Change {
                    what: trf("{block} blend", &[("block", &block)]),
                    from: tr(from.label()).into(),
                    to: tr(b.label()).into(),
                    kind,
                    ..Change::default()
                };
            }
            if let Some(m) = mask {
                let from = was.and_then(|e| e.mask);
                return Change {
                    what: trf("{block} applies to", &[("block", &block)]),
                    from: crate::masks::label(from.as_ref()),
                    to: crate::masks::label(m.as_ref()),
                    kind,
                    ..Change::default()
                };
            }
            Change::new(kind, outcome.message.clone())
        }
        Command::ControlRange { path, setting, .. } => {
            let s = project::setting_spec(before, path, setting.as_deref()).map(|s| tr(&s.name).to_owned()).unwrap_or_default();
            Change::new(kind, trf("Range of {block} · {setting}", &[("block", &block_title(before, path)), ("setting", &s)]))
        }
        _ => Change::new(kind, outcome.message.clone()),
    }
}

/// How a group runs its blocks, for people.
pub fn mode_label(m: Mode) -> &'static str {
    match m {
        Mode::Chain => "In sequence",
        Mode::Mix => "In parallel",
    }
}

/// What the person's own library adds to the stock one: their presets with their parts, and the
/// stock nodes they changed.
pub fn own_nodes(library: &Graph, stock: &Graph) -> BTreeSet<NodeId> {
    library
        .nodes()
        .filter(|n| !n.is_genesis() && !project::is_project(&n.id) && !same_node(stock.node(&n.id), n))
        .map(|n| n.id.clone())
        .collect()
}

/// Whether two nodes do and say the same (where they sit in the editor and their paths' ids
/// aside).
pub fn same_node(a: Option<&Node>, b: &Node) -> bool {
    let plain = |n: &Node| {
        let mut n = n.clone();
        n.ui = neodag::graph::NodeUi::default();
        for e in n.inputs_mut().into_iter().flatten() {
            (e.id, e.pos, e.home) = (0, None, None);
        }
        n
    };
    a.is_some_and(|a| plain(a) == plain(b))
}

/// Presets other nodes are private parts of, with how many parts each has.
pub fn part_counts(g: &Graph) -> BTreeMap<NodeId, usize> {
    let mut out = BTreeMap::new();
    for n in g.nodes() {
        if let Some(p) = &n.part_of {
            *out.entry(p.clone()).or_insert(0) += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Document {
        Document::new(neodag::stock::graph().expect("stock"))
    }

    fn open(d: &mut Document, id: &str) {
        d.run(&Command::LookOpen { id: id.into() }, None).expect("open");
    }

    fn first(d: &Document) -> EdgeId {
        d.graph().node(LOOK).expect("look").inputs()[0].id
    }

    fn strength(e: EdgeId, x: f64) -> Command {
        Command::BlockValue { path: vec![e], setting: None, value: Some(Value::Num(x)) }
    }

    #[test]
    fn opening_a_preset_is_a_step_that_can_be_undone() {
        let mut d = doc();
        assert!(d.is_blank());
        let library = d.library().clone();
        open(&mut d, "l.cyber_neon");
        assert_eq!(d.look_name(), "Cyber Neon");
        assert_eq!(**d.library(), *library, "the library is untouched");
        assert!(!d.is_changed());
        assert!(d.undo().is_some());
        assert!(d.is_blank());
        assert!(d.redo().is_some());
        assert_eq!(d.look_name(), "Cyber Neon");
    }

    #[test]
    fn a_slider_drag_is_one_version_that_says_from_what_to_what() {
        let mut d = doc();
        open(&mut d, "l.cyber_neon");
        let e = first(&d);
        let before = d.look().clone();
        for i in 1..=10 {
            d.run(&strength(e, f64::from(i) / 20.0), Some("strength")).expect("set");
        }
        let v = d.history.current().expect("version");
        assert_eq!(v.change.to, "50%");
        assert!(v.change.text().contains('→'));
        d.undo().expect("undo");
        assert_eq!(**d.look(), *before);
    }

    #[test]
    fn a_whole_look_can_be_taken_over_as_one_step() {
        let mut d = doc();
        open(&mut d, "l.cyber_neon");
        let before = Arc::clone(d.look());
        let mut other = doc();
        open(&mut other, "l.vapor_dream");
        let e = first(&other);
        other.run(&strength(e, 0.25), None).expect("set");
        let versions = d.history.len();
        d.adopt(other.look_nodes(), "Half and half", "Closer to dusk").expect("adopt");
        assert_eq!((d.look_name(), d.history.len()), ("Vapor Dream", versions + 1));
        assert_eq!(d.history.current().map(|v| v.change.why.as_str()), Some("Closer to dusk"));
        assert!(d.adopt(vec![], "Nothing", "").is_err(), "a look needs its root");
        d.undo().expect("one step");
        assert_eq!(**d.look(), *before);
    }

    #[test]
    fn a_failed_group_changes_nothing() {
        let mut d = doc();
        open(&mut d, "l.cyber_neon");
        let e = first(&d);
        let (rev, versions) = (d.rev(), d.history.len());
        assert!(d.run_group("Both", &[strength(e, 0.2), Command::BlockRemove { parent: LOOK.into(), edge: 999_999 }], None).is_err());
        assert_eq!((d.rev(), d.history.len()), (rev, versions));
    }

    #[test]
    fn undo_takes_back_library_changes_in_turn_and_keeps_saved_presets() {
        let mut d = doc();
        open(&mut d, "l.cyber_neon");
        let bloom = d.library().node("m.vivid").expect("vivid").clone();
        d.run(
            &Command::NodeSet { id: "m.vivid".into(), name: Some("Loud".into()), mode: None, family: None, tags: None, description: None },
            None,
        )
        .expect("rename");
        let e = first(&d);
        d.run(&strength(e, 0.25), None).expect("set");
        let id = d
            .run(
                &Command::LookSave {
                    name: "Mine".into(),
                    id: None,
                    path: vec![],
                    family: String::new(),
                    tags: vec![],
                    description: String::new(),
                },
                None,
            )
            .expect("save")
            .node
            .expect("id");
        assert!(!d.is_changed());
        assert_eq!(d.preset().map(|n| n.id.clone()), Some(id.clone()));
        assert_eq!(d.look_name(), "Mine", "the look goes on as what it was saved as");
        // The look's change first, then the library's.
        d.undo().expect("look");
        assert_eq!(d.library().node("m.vivid").map(|n| n.name.as_str()), Some("Loud"));
        d.undo().expect("library");
        assert_eq!(d.library().node("m.vivid"), Some(&bloom));
        assert!(d.library().node(&id).is_some(), "a saved preset is not undone");
        d.redo().expect("library");
        assert_eq!(d.library().node("m.vivid").map(|n| n.name.as_str()), Some("Loud"));
        d.redo().expect("look");
        assert!(project::value_at(d.graph(), &[e], None) == Some(Value::Num(0.25)));
    }

    #[test]
    fn a_project_file_brings_the_look_and_its_timeline_back() {
        let mut d = doc();
        open(&mut d, "l.vapor_dream");
        let e = first(&d);
        d.run(&strength(e, 0.25), None).expect("set");
        let text = d.to_project(Some(Path::new("/tmp/cat.png")));
        let mut other = doc();
        assert_eq!(other.open_project(&text), Ok(Some(PathBuf::from("/tmp/cat.png"))));
        assert_eq!(other.look_name(), "Vapor Dream");
        assert_eq!(other.history.len(), d.history.len());
        let e = first(&other);
        assert_eq!(project::value_at(other.graph(), &[e], None), Some(Value::Num(0.25)));
        other.undo().expect("its history works");
        assert!(other.open_project("{}").is_err());
    }

    #[test]
    fn placing_a_block_is_no_version() {
        let mut d = doc();
        open(&mut d, "l.cyber_neon");
        let (n, rev) = (d.history.len(), d.look_rev());
        let edge = first(&d);
        d.run(&Command::BlockPlace { parent: LOOK.into(), edge, pos: Some([10.0, 20.0]) }, None).expect("place");
        assert_eq!((d.history.len(), d.look_rev()), (n, rev));
        assert!(d.rev() > rev);
    }

    #[test]
    fn values_read_as_people_say_them() {
        let share = ParamSpec::number("a", "A", 0.0, 1.0, 0.5);
        assert_eq!(show_value(&share, &Value::Num(0.625)), "62%");
        assert_eq!(show_value(&ParamSpec::number("r", "R", 0.0, 100.0, 5.0), &Value::Num(14.2)), "14");
        assert_eq!(show_value(&ParamSpec::boolean("b", "B", true), &Value::Bool(false)), "Off");
    }
}
