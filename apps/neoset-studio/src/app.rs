//! NeoSet Studio: the window, its panels, and everything they ask for.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, TextureOptions};
use neodag::{Command, EdgeId, Graph, NodeId};
use neofx::Image;

use crate::actions::Action;
use crate::doc::Document;
use crate::i18n::{tr, trf};
use crate::jobs::{AgentAsk, AgentWorker, PreviewJob, Previewer, Task, ThumbJob, Thumbnailer};
use crate::panels::agent::{AgentState, Reference};
use crate::panels::graph::GraphState;
use crate::panels::inspector::InspectorState;
use crate::panels::library::LibraryState;
use crate::panels::preview::{PreviewState, Quality, Showing};
use crate::panels::stack::StackState;
use crate::panels::{self, Facts, Intent, Thumbs, View};
use crate::theme::{self, tokens};
use crate::widgets;

/// The PhotoCraft plug-in every exported filter is made from (built by `scripts/build-plugin.sh`).
pub const PLUGIN_TEMPLATE: &[u8] = include_bytes!("../../../plugins/photocraft-neoset/dist/neoset.wasm");

/// Size of the built-in pictures.
const SAMPLE: [usize; 2] = [1800, 1125];
/// Long side of library thumbnails, in pixels.
const THUMB_SIDE: usize = 120;
/// Long side of the picture NeoAgent looks at.
const AGENT_SIDE: usize = 320;
/// Long side of the pictures of NeoAgent's proposals.
const PROPOSAL_SIDE: usize = 240;

/// The proposal a thumbnail key (`proposal:<ask>:<index>`) is for, if it answers ask `key`.
fn proposal_thumb_index(id: &str, key: u64) -> Option<usize> {
    let rest = id.strip_prefix("proposal:")?;
    let (ask, i) = rest.split_once(':')?;
    (ask.parse::<u64>().ok()? == key).then(|| i.parse().ok()).flatten()
}

/// The left-hand panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideTab {
    Library,
    Agent,
}

/// The lower panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomTab {
    Graph,
    Stack,
}

/// How the studio starts (from the command line).
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub file: Option<PathBuf>,
    pub picture: Option<PathBuf>,
    pub select: Option<String>,
    pub pin: Option<String>,
    pub side: Option<SideTab>,
    pub bottom: Option<BottomTab>,
    pub prompt: Option<String>,
    pub compare: bool,
    pub whole_graph: bool,
    /// Saves a picture of the window once everything has rendered, then quits.
    pub screenshot: Option<PathBuf>,
    /// The interface brightness for this run (otherwise the saved one).
    pub brightness: Option<theme::Brightness>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Info,
    Done,
    Problem,
}

#[derive(Debug)]
struct Notice {
    text: String,
    kind: Kind,
    at: Instant,
}

#[derive(Debug, Default)]
struct Palette {
    query: String,
    index: usize,
}

/// A NeoAgent proposal being previewed: a copy of the graph with it added.
#[derive(Debug)]
struct ProposalPreview {
    graph: Arc<Graph>,
    facts: Facts,
    node: NodeId,
    name: String,
}

#[derive(Debug, PartialEq)]
struct Wanted {
    content_rev: u64,
    proposal: Option<NodeId>,
    node: NodeId,
    picture: u64,
    quality: Quality,
}

/// What the panels read, borrowed field by field so a panel's own state can be borrowed
/// mutably beside it.
macro_rules! view {
    ($s:expr) => {
        View {
            graph: $s.doc.graph(),
            facts: &$s.facts,
            selected: $s.selected.as_deref(),
            selected_path: $s.selected_path,
            marked: &$s.marked,
            pinned: $s.pinned.as_deref(),
            thumbs: &$s.thumbs,
        }
    };
}

/// The studio.
pub struct Studio {
    doc: Document,
    facts: Facts,
    facts_rev: u64,
    selected: Option<NodeId>,
    selected_path: Option<EdgeId>,
    marked: BTreeSet<NodeId>,
    pinned: Option<NodeId>,

    picture: Arc<Image>,
    picture_name: String,
    preview_picture: Option<(u64, Quality, Arc<Image>)>,
    previewer: Previewer,
    preview_key: u64,
    shown_key: u64,
    wanted: Option<Wanted>,

    thumbnailer: Thumbnailer,
    thumbs: Thumbs,
    thumb_hash: HashMap<NodeId, u64>,
    thumb_pending: HashMap<NodeId, u64>,
    thumb_picture: Arc<Image>,

    agent: AgentWorker,
    agent_key: u64,
    agent_graph: Option<Arc<Graph>>,
    proposal_preview: Option<ProposalPreview>,

    side: SideTab,
    bottom: BottomTab,
    library: LibraryState,
    inspector: InspectorState,
    graph_view: GraphState,
    stack_view: StackState,
    preview: PreviewState,
    agent_ui: AgentState,

    palette: Option<Palette>,
    confirm_discard: Option<Action>,
    /// A NeoDAG file dropped on the window, opened by the next Open.
    pending_open: Option<PathBuf>,
    /// Where the left panel is (a picture dropped there goes to NeoAgent when it shows).
    side_rect: egui::Rect,
    about: bool,
    notices: Vec<Notice>,
    tasks: Vec<Task>,
    title: String,
    started: Instant,
    screenshot: Option<PathBuf>,
    screenshot_requested: bool,
    screenshot_done: Arc<std::sync::atomic::AtomicBool>,
    awaiting_agent: bool,
}

impl std::fmt::Debug for Studio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Studio").field("document", &self.doc.title()).field("selected", &self.selected).finish_non_exhaustive()
    }
}

impl Studio {
    pub fn new(ctx: &egui::Context, opts: Options) -> Self {
        theme::install_fonts(ctx);
        theme::apply(ctx, opts.brightness.unwrap_or_else(|| crate::prefs::Prefs::load().brightness()));
        let mut notices = Vec::new();
        let (graph, path) = match &opts.file {
            Some(p) => match read_graph(p) {
                Ok(g) => (g, Some(p.clone())),
                Err(e) => {
                    notices.push(Notice { text: e, kind: Kind::Problem, at: Instant::now() });
                    (stock(), None)
                }
            },
            None => (stock(), None),
        };
        let (picture, picture_name) = match &opts.picture {
            Some(p) => match read_picture(p) {
                Ok(img) => (Arc::new(img), file_name(p)),
                Err(e) => {
                    notices.push(Notice { text: e, kind: Kind::Problem, at: Instant::now() });
                    (Arc::new(neofx::sample::scene(SAMPLE[0], SAMPLE[1])), tr("Sample scene").to_owned())
                }
            },
            None => (Arc::new(neofx::sample::scene(SAMPLE[0], SAMPLE[1])), tr("Sample scene").to_owned()),
        };
        let doc = Document::new(graph, path);
        let agent = AgentWorker::new(ctx, doc.shared());
        let selected = opts
            .select
            .clone()
            .filter(|id| doc.graph().node(id).is_some())
            .or_else(|| Some("s.linxen_signature".to_owned()).filter(|id| doc.graph().node(id).is_some()));
        let mut s = Self {
            facts: Facts::of(doc.graph()),
            facts_rev: doc.content_rev(),
            doc,
            selected,
            selected_path: None,
            marked: BTreeSet::new(),
            pinned: opts.pin.clone(),
            thumb_picture: Arc::new(picture.downscale(THUMB_SIDE)),
            picture,
            picture_name,
            preview_picture: None,
            previewer: Previewer::new(ctx),
            preview_key: 0,
            shown_key: 0,
            wanted: None,
            thumbnailer: Thumbnailer::new(ctx),
            thumbs: Thumbs::new(),
            thumb_hash: HashMap::new(),
            thumb_pending: HashMap::new(),
            agent,
            agent_key: 0,
            agent_graph: None,
            proposal_preview: None,
            side: opts.side.unwrap_or(SideTab::Library),
            bottom: opts.bottom.unwrap_or(BottomTab::Stack),
            library: LibraryState::default(),
            inspector: InspectorState::default(),
            graph_view: GraphState::with_focus(!opts.whole_graph),
            stack_view: StackState::default(),
            preview: PreviewState { compare: opts.compare, ..PreviewState::default() },
            agent_ui: AgentState::default(),
            palette: None,
            confirm_discard: None,
            pending_open: None,
            side_rect: egui::Rect::NOTHING,
            about: false,
            notices,
            tasks: Vec::new(),
            title: String::new(),
            started: Instant::now(),
            screenshot: opts.screenshot.clone(),
            screenshot_requested: false,
            screenshot_done: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            awaiting_agent: false,
        };
        s.preview.picture = s.picture_name.clone();
        s.library.reveal = true;
        if let Some(p) = opts.prompt {
            s.agent_ui.prompt = p.clone();
            s.ask_agent(AgentAsk::Prompt(p));
            s.awaiting_agent = true;
        }
        s
    }

    /// The NeoDAG being edited.
    pub fn graph(&self) -> &Graph {
        self.doc.graph()
    }

    /// The selected node.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The node the preview shows (pinned, else selected).
    pub fn previewed(&self) -> Option<&str> {
        self.preview_node().map(String::as_str)
    }

    /// Whether there is a change to undo.
    pub fn can_undo(&self) -> bool {
        self.doc.undo_label().is_some()
    }

    fn notify(&mut self, kind: Kind, text: impl Into<String>) {
        self.notices.push(Notice { text: text.into(), kind, at: Instant::now() });
        if self.notices.len() > 6 {
            self.notices.remove(0);
        }
    }

    /// The node being previewed: the pinned one, else the selection.
    fn preview_node(&self) -> Option<&NodeId> {
        self.pinned.as_ref().or(self.selected.as_ref())
    }

    // ----------------------------------------------------------------------------------------
    // Applying what people do

    fn run(&mut self, cmd: &Command, merge: Option<&str>) {
        match self.doc.run(cmd, merge) {
            Ok(outcome) => {
                let creates = matches!(
                    cmd,
                    Command::NodeCreate { .. } | Command::NodeInsert { .. } | Command::NodeDuplicate { .. } | Command::NodeBlend { .. }
                );
                if creates && let Some(id) = outcome.node {
                    self.select(Some(id), None);
                }
                if let (Command::PathConnect { parent, .. }, Some(edge)) = (cmd, outcome.edge) {
                    self.select(Some(parent.clone()), Some(edge));
                }
                self.after_change();
            }
            Err(e) => self.notify(Kind::Problem, e.to_string()),
        }
    }

    fn run_group(&mut self, label: &str, cmds: &[Command]) {
        match self.doc.run_group(label, cmds) {
            Ok(outcomes) => {
                if let Some(id) = outcomes.iter().rev().find_map(|o| o.node.clone()) {
                    self.select(Some(id), None);
                }
                self.after_change();
            }
            Err(e) => self.notify(Kind::Problem, e.to_string()),
        }
    }

    fn select(&mut self, id: Option<NodeId>, path: Option<EdgeId>) {
        if self.selected != id {
            self.library.reveal = true;
        }
        self.selected = id;
        self.selected_path = path;
    }

    /// Drops references to nodes that no longer exist.
    fn after_change(&mut self) {
        let g = self.doc.graph();
        if self.selected.as_ref().is_some_and(|id| g.node(id).is_none()) {
            self.selected = None;
            self.selected_path = None;
        }
        if let (Some(s), Some(e)) = (&self.selected, self.selected_path)
            && g.edge(s, e).is_none()
        {
            self.selected_path = None;
        }
        if self.pinned.as_ref().is_some_and(|id| g.node(id).is_none()) {
            self.pinned = None;
        }
        self.marked.retain(|id| g.node(id).is_some());
    }

    fn apply(&mut self, ctx: &egui::Context, intent: Intent) {
        match intent {
            Intent::Run { cmd, merge } => self.run(&cmd, merge.as_deref()),
            Intent::Group { label, cmds } => self.run_group(&label, &cmds),
            Intent::Select(id) => self.select(Some(id), None),
            Intent::SelectPath(id, e) => self.select(Some(id), Some(e)),
            Intent::Mark(id) => {
                if !self.marked.remove(&id) {
                    self.marked.insert(id);
                }
            }
            Intent::Pin(id) => self.pinned = id,
            Intent::Act(a) => self.act(ctx, a),
            Intent::WantThumb(id) => self.want_thumb(&id),
            Intent::AgentAsk(ask) => self.ask_agent(ask),
            Intent::AgentPickReference => self.pick_reference(ctx),
            Intent::AgentClearReference => self.agent_ui.reference = None,
            Intent::AgentPreview(i) => self.preview_proposal(i),
            Intent::AgentAccept(i) => self.accept_proposal(i),
            Intent::Explain(text) => self.notify(Kind::Info, text),
        }
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::NewDocument | Action::Open if self.doc.is_dirty() && self.confirm_discard.is_none() => {
                self.confirm_discard = Some(action);
            }
            Action::NewDocument => {
                self.doc.replace(stock(), None);
                self.reset_document();
            }
            Action::Open => {
                let picked = self.pending_open.take().or_else(|| rfd::FileDialog::new().add_filter(tr("NeoDAG"), &["json"]).pick_file());
                if let Some(p) = picked {
                    match read_graph(&p) {
                        Ok(g) => {
                            self.doc.replace(g, Some(p.clone()));
                            self.reset_document();
                            self.notify(Kind::Done, trf("Opened {name}", &[("name", &file_name(&p))]));
                        }
                        Err(e) => self.notify(Kind::Problem, e),
                    }
                }
            }
            Action::Save => match self.doc.path.clone() {
                Some(p) => self.save_to(&p),
                None => self.act(ctx, Action::SaveAs),
            },
            Action::SaveAs => {
                if let Some(p) =
                    rfd::FileDialog::new().add_filter(tr("NeoDAG"), &["json"]).set_file_name("my-looks.neodag.json").save_file()
                {
                    self.save_to(&p);
                }
            }
            Action::OpenImage => {
                if let Some(p) = rfd::FileDialog::new().add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "webp"]).pick_file() {
                    match read_picture(&p) {
                        Ok(img) => self.set_picture(img, file_name(&p)),
                        Err(e) => self.notify(Kind::Problem, e),
                    }
                }
            }
            Action::SampleScene => self.set_picture(neofx::sample::scene(SAMPLE[0], SAMPLE[1]), tr("Sample scene").to_owned()),
            Action::SampleChart => self.set_picture(neofx::sample::chart(SAMPLE[0], SAMPLE[1]), tr("Test chart").to_owned()),
            Action::ExportPng => self.export_picture(ctx),
            Action::ExportBundle => self.export_bundle(),
            Action::ExportPlugin => self.export_plugin(ctx),
            Action::ExportPluginPack => self.export_plugin_pack(ctx),
            Action::Undo => match self.doc.undo() {
                Some(l) => {
                    self.after_change();
                    self.notify(Kind::Info, trf("Undid: {what}", &[("what", &l)]));
                }
                None => self.notify(Kind::Info, tr("Nothing to undo")),
            },
            Action::Redo => match self.doc.redo() {
                Some(l) => {
                    self.after_change();
                    self.notify(Kind::Info, trf("Redid: {what}", &[("what", &l)]));
                }
                None => self.notify(Kind::Info, tr("Nothing to redo")),
            },
            Action::NewNode => {
                let cmd = Command::NodeCreate {
                    id: None,
                    name: tr("New Look").to_owned(),
                    mode: neodag::Mode::Chain,
                    family: String::new(),
                    tags: Vec::new(),
                    description: String::new(),
                };
                self.run(&cmd, None);
            }
            Action::DuplicateNode => {
                if let Some(id) = self.selected.clone().filter(|id| self.doc.graph().node(id).is_some_and(|n| !n.is_genesis())) {
                    self.run(&Command::NodeDuplicate { id, new_id: None }, None);
                } else {
                    self.notify(
                        Kind::Info,
                        tr("Select a node you made or a stock node to duplicate (genesis nodes are used through paths)"),
                    );
                }
            }
            Action::DeleteNode => {
                if let Some(id) = self.selected.clone() {
                    self.run(&Command::NodeDelete { id }, None);
                }
            }
            Action::BlendMarked => {
                if self.marked.len() < 2 {
                    self.notify(Kind::Info, tr("Mark two or more nodes first (Ctrl-click in the library or the graph)"));
                } else {
                    let ids: Vec<NodeId> = self.marked.iter().cloned().collect();
                    self.run(&Command::NodeBlend { ids, name: None }, None);
                    self.marked.clear();
                }
            }
            Action::ClearMarks => self.marked.clear(),
            Action::PinPreview => {
                self.pinned = if self.pinned.is_some() { None } else { self.selected.clone() };
            }
            Action::ToggleCompare => self.preview.compare = !self.preview.compare,
            Action::ShowGraph => self.bottom = BottomTab::Graph,
            Action::ShowStack => self.bottom = BottomTab::Stack,
            Action::ShowLibrary => self.side = SideTab::Library,
            Action::ShowAgent => {
                self.side = SideTab::Agent;
                self.agent_ui.focus_prompt = true;
            }
            Action::FocusSearch => {
                self.side = SideTab::Library;
                self.library.focus_search = true;
            }
            Action::FitView => {
                self.graph_view.fit = true;
                self.stack_view.fit = true;
                self.preview.fit();
            }
            Action::SwitchBrightness => {
                let next = match theme::brightness() {
                    theme::Brightness::MediumGray => theme::Brightness::Dark,
                    theme::Brightness::Dark => theme::Brightness::MediumGray,
                };
                self.set_brightness(ctx, next);
            }
            Action::CommandPalette => self.palette = Some(Palette::default()),
            Action::About => self.about = true,
        }
    }

    /// Changes the interface brightness and keeps it for the next run.
    fn set_brightness(&mut self, ctx: &egui::Context, b: theme::Brightness) {
        theme::apply(ctx, b);
        let prefs = crate::prefs::Prefs { brightness: b.key().to_owned() };
        if let Err(e) = prefs.save() {
            self.notify(Kind::Info, trf("The brightness applies now but could not be kept for next time: {error}", &[("error", &e)]));
        }
    }

    fn reset_document(&mut self) {
        self.selected = None;
        self.selected_path = None;
        self.pinned = None;
        self.marked.clear();
        self.proposal_preview = None;
        self.agent_ui.proposals.clear();
        self.agent_ui.previewing = None;
        self.graph_view.fit = true;
    }

    fn save_to(&mut self, p: &Path) {
        let text = neodag::io::to_json(self.doc.graph(), None);
        match std::fs::write(p, text) {
            Ok(()) => {
                self.doc.mark_saved(p.to_path_buf());
                self.notify(Kind::Done, trf("Saved {name}", &[("name", &file_name(p))]));
            }
            Err(e) => {
                self.notify(Kind::Problem, trf("Could not save {name}: {error}", &[("name", &file_name(p)), ("error", &e.to_string())]))
            }
        }
    }

    fn set_picture(&mut self, img: Image, name: String) {
        self.thumb_picture = Arc::new(img.downscale(THUMB_SIDE));
        self.picture = Arc::new(img);
        self.preview.picture = name.clone();
        self.picture_name = name;
        self.preview_picture = None;
        self.thumb_hash.clear();
        self.thumb_pending.clear();
    }

    /// What the export actions work on: a previewed proposal, else the previewed node.
    fn export_target(&self) -> Option<(Arc<Graph>, NodeId)> {
        if let Some(p) = &self.proposal_preview {
            return Some((Arc::clone(&p.graph), p.node.clone()));
        }
        self.preview_node().map(|id| (self.doc.shared(), id.clone()))
    }

    fn export_picture(&mut self, ctx: &egui::Context) {
        let Some((graph, node)) = self.export_target() else {
            self.notify(Kind::Info, tr("Select a node to export the picture through"));
            return;
        };
        let stem = graph.node(&node).map_or("picture".to_owned(), |n| n.id.replace('.', "-"));
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG (16-bit)", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .set_file_name(format!("{stem}.png"))
            .save_file()
        else {
            return;
        };
        let picture = Arc::clone(&self.picture);
        let label = trf("Rendering {name}", &[("name", &file_name(&path))]);
        self.tasks.push(Task::spawn(ctx, label, move || {
            let mut r = neofx::Renderer::new(1 << 30);
            let out =
                r.render(&graph, &node, &neodag::Params::default(), &picture, &neofx::Ctx::look(&picture)).map_err(|e| e.to_string())?;
            write_picture(&out, &path)?;
            Ok(trf("Saved {name}", &[("name", &file_name(&path))]))
        }));
    }

    fn export_bundle(&mut self) {
        let Some((graph, node)) = self.export_target() else {
            self.notify(Kind::Info, tr("Select a node to share"));
            return;
        };
        let stem = node.replace('.', "-");
        let Some(path) =
            rfd::FileDialog::new().add_filter(tr("NeoDAG"), &["json"]).set_file_name(format!("{stem}.neodag.json")).save_file()
        else {
            return;
        };
        let text = neodag::io::bundle(&graph, &node)
            .map_err(|e| e.to_string())
            .and_then(|f| serde_json::to_string_pretty(&f).map_err(|e| e.to_string()));
        match text.and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string())) {
            Ok(()) => {
                self.notify(Kind::Done, trf("Saved {name}: open it in NeoSet, or add it to another NeoDAG", &[("name", &file_name(&path))]))
            }
            Err(e) => self.notify(Kind::Problem, e),
        }
    }

    fn export_plugin(&mut self, ctx: &egui::Context) {
        let Some((graph, node)) = self.export_target() else {
            self.notify(Kind::Info, tr("Select a node to make a plug-in of"));
            return;
        };
        let Some(meta) = graph.node(&node).map(photocraft_neoset::PluginMeta::for_node) else { return };
        let Some(path) =
            rfd::FileDialog::new().add_filter(tr("PhotoCraft plug-in"), &["wasm"]).set_file_name(format!("{}.wasm", meta.id)).save_file()
        else {
            return;
        };
        let label = trf("Making and testing {name}", &[("name", &meta.name)]);
        self.tasks.push(Task::spawn(ctx, label, move || {
            let name = meta.name.clone();
            let out = photocraft_neoset::export_checked(PLUGIN_TEMPLATE, &graph, &node, meta).map_err(|e| e.to_string())?;
            std::fs::write(&path, &out.module).map_err(|e| e.to_string())?;
            let mut text = trf(
                "Saved {file}: install it in PhotoCraft (Filter › Plug-ins) to get “{name}”.",
                &[("file", &file_name(&path)), ("name", &name)],
            );
            if let Some(c) = out.cost {
                text += " ";
                text += &trf("It uses {pct}% of PhotoCraft's speed budget.", &[("pct", &format!("{:.0}", c.budget_share() * 100.0))]);
            }
            for w in out.warnings {
                text += "\n• ";
                text += &w;
            }
            Ok(text)
        }));
    }

    /// Every finished look and signature of the NeoDAG as PhotoCraft filters, in a folder that
    /// PhotoCraft's Additional Plug-ins Folder preference installs in one go.
    fn export_plugin_pack(&mut self, ctx: &egui::Context) {
        let graph = self.doc.shared();
        let nodes = photocraft_neoset::pack::ready_made(&graph);
        if nodes.is_empty() {
            self.notify(Kind::Info, tr("There are no looks or signatures to make plug-ins of"));
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title(tr("Choose a folder for the plug-in pack")).pick_folder() else { return };
        let label = trf("Making {count} PhotoCraft plug-ins and testing each", &[("count", &nodes.len().to_string())]);
        self.tasks.push(Task::spawn(ctx, label, move || {
            let items = photocraft_neoset::pack::pack(PLUGIN_TEMPLATE, &graph, &nodes);
            let mut made = 0usize;
            for item in &items {
                if let Ok(e) = &item.result {
                    let path = dir.join(&item.file);
                    std::fs::write(&path, &e.module).map_err(|err| format!("{}: {err}", path.display()))?;
                    made += 1;
                }
            }
            let readme = dir.join("READ ME.txt");
            std::fs::write(&readme, photocraft_neoset::pack::read_me(&items)).map_err(|err| format!("{}: {err}", readme.display()))?;
            let mut text = trf(
                "Saved {count} PhotoCraft plug-ins in {folder}. To install them all, choose this folder in PhotoCraft under Edit › \
                 Preferences › Plug-ins › Use Additional Plug-ins Folder.",
                &[("count", &made.to_string()), ("folder", &file_name(&dir))],
            );
            if made < items.len() {
                text += " ";
                text += &trf(
                    "{count} looks stay in NeoSet: they need the whole frame at once or more than PhotoCraft allows a plug-in (the \
                     folder's READ ME says which and why).",
                    &[("count", &(items.len() - made).to_string())],
                );
            }
            Ok(text)
        }));
    }

    // ----------------------------------------------------------------------------------------
    // NeoAgent

    fn ask_agent(&mut self, ask: AgentAsk) {
        self.agent_key += 1;
        self.agent_ui.asked = match &ask {
            AgentAsk::Prompt(p) => p.clone(),
            AgentAsk::Reference(_) => self.agent_ui.reference.as_ref().map_or_else(|| tr("the reference").to_owned(), |r| r.name.clone()),
        };
        self.agent_ui.error = None;
        self.agent_ui.previewing = None;
        self.proposal_preview = None;
        let picture = Arc::new(self.picture.downscale(AGENT_SIDE));
        self.agent.ask(self.doc.shared(), ask, Some(picture), self.agent_key);
        self.side = SideTab::Agent;
    }

    fn pick_reference(&mut self, ctx: &egui::Context) {
        let Some(p) = rfd::FileDialog::new().add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "webp"]).pick_file() else { return };
        self.set_reference(ctx, &p);
    }

    fn set_reference(&mut self, ctx: &egui::Context, p: &Path) {
        match read_picture(p) {
            Ok(img) => {
                let small = img.downscale(512);
                let texture = ctx.load_texture("agent-reference", color_image(&small.downscale(160)), TextureOptions::LINEAR);
                let image = Arc::new(small);
                self.agent_ui.reference = Some(Reference { image: Arc::clone(&image), texture, name: file_name(p) });
                self.ask_agent(AgentAsk::Reference(image));
            }
            Err(e) => self.notify(Kind::Problem, e),
        }
    }

    fn preview_proposal(&mut self, i: Option<usize>) {
        self.agent_ui.previewing = None;
        self.proposal_preview = None;
        let (Some(i), Some(base)) = (i, &self.agent_graph) else { return };
        let Some(p) = self.agent_ui.proposals.get(i) else { return };
        let mut g = (**base).clone();
        match p.apply(&mut g) {
            Ok(node) => {
                let facts = Facts::of(&g);
                self.proposal_preview = Some(ProposalPreview { graph: Arc::new(g), facts, node, name: p.name.clone() });
                self.agent_ui.previewing = Some(i);
            }
            Err(e) => self.notify(Kind::Problem, e.to_string()),
        }
    }

    fn accept_proposal(&mut self, i: usize) {
        let Some(p) = self.agent_ui.proposals.get(i) else { return };
        let cmds = p.commands(self.doc.graph());
        let label = trf("Add {name}", &[("name", &p.name)]);
        let name = p.name.clone();
        let before = self.selected.clone();
        self.run_group(&label, &cmds);
        if let Some(id) = self.selected.clone().filter(|id| Some(id) != before.as_ref()) {
            self.agent_ui.added.insert(i, id);
        }
        self.proposal_preview = None;
        self.agent_ui.previewing = None;
        self.bottom = BottomTab::Stack;
        self.notify(Kind::Done, trf("Added {name} to your NeoDAG: edit it like any other node", &[("name", &name)]));
    }

    // ----------------------------------------------------------------------------------------
    // Background results

    fn want_thumb(&mut self, id: &NodeId) {
        let Some(h) = self.facts.hashes.get(id) else { return };
        let hash = h ^ self.thumb_picture.fp.rotate_left(17);
        if self.thumb_hash.get(id) == Some(&hash) || self.thumb_pending.get(id) == Some(&hash) {
            return;
        }
        self.thumb_pending.insert(id.clone(), hash);
        // Lengths follow the picture's size, so a thumbnail shows the look in proportion.
        let scale =
            self.thumb_picture.width as f32 / self.picture.width.max(1) as f32 * neofx::look_scale(self.picture.width, self.picture.height);
        self.thumbnailer.request(ThumbJob {
            graph: self.doc.shared(),
            node: id.clone(),
            key: id.clone(),
            source: Arc::clone(&self.thumb_picture),
            scale,
            hash,
        });
    }

    /// Renders a small picture of every proposal, so they can be compared at a glance.
    fn request_proposal_thumbs(&mut self) {
        let Some(base) = &self.agent_graph else { return };
        let source = Arc::new(self.picture.downscale(PROPOSAL_SIDE));
        let scale = source.width as f32 / self.picture.width.max(1) as f32 * neofx::look_scale(self.picture.width, self.picture.height);
        // Requested last-first: the thumbnailer starts with the newest request.
        for (i, p) in self.agent_ui.proposals.iter().enumerate().rev() {
            let mut g = (**base).clone();
            let Ok(node) = p.apply(&mut g) else { continue };
            self.thumbnailer.request(ThumbJob {
                graph: Arc::new(g),
                node,
                key: format!("proposal:{}:{i}", self.agent_key),
                source: Arc::clone(&source),
                scale,
                hash: self.agent_key,
            });
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if self.facts_rev != self.doc.content_rev() {
            self.facts = Facts::of(self.doc.graph());
            self.facts_rev = self.doc.content_rev();
        }
        // NeoAgent.
        if let Some(a) = self.agent.take()
            && a.key == self.agent_key
        {
            self.agent_ui.took = Some(a.took);
            self.agent_graph = Some(a.graph);
            match a.proposals {
                Ok(p) => {
                    self.agent_ui.proposals = p;
                    self.agent_ui.thumbs.clear();
                    self.agent_ui.added.clear();
                    self.request_proposal_thumbs();
                    if self.awaiting_agent && !self.agent_ui.proposals.is_empty() {
                        self.preview_proposal(Some(0));
                    }
                }
                Err(e) => {
                    self.agent_ui.proposals.clear();
                    self.agent_ui.error = Some(e);
                }
            }
            self.awaiting_agent = false;
        }
        // Preview: request what should be on screen, take what finished.
        let quality = self.preview.render_quality();
        let fp = self.picture.fp;
        if self.preview_picture.as_ref().is_none_or(|(f, q, _)| *f != fp || *q != quality) {
            let small = match quality.max_side() {
                Some(side) => Arc::new(self.picture.downscale(side)),
                None => Arc::clone(&self.picture),
            };
            let tex = color_image(&small);
            match &mut self.preview.original {
                Some(t) => t.set(tex, TextureOptions::LINEAR),
                None => self.preview.original = Some(ctx.load_texture("preview-original", tex, TextureOptions::LINEAR)),
            }
            self.preview.size = [self.picture.width, self.picture.height];
            self.preview_picture = Some((fp, quality, small));
        }
        let target = match &self.proposal_preview {
            Some(p) => Some((Arc::clone(&p.graph), p.node.clone(), Some(p.node.clone()))),
            None => self.preview_node().filter(|id| self.doc.graph().node(id).is_some()).map(|id| (self.doc.shared(), id.clone(), None)),
        };
        match target {
            Some((graph, node, proposal)) => {
                let want = Wanted { content_rev: self.doc.content_rev(), proposal, node: node.clone(), picture: fp, quality };
                if self.wanted.as_ref() != Some(&want)
                    && let Some((_, _, small)) = &self.preview_picture
                {
                    self.preview_key += 1;
                    let scale =
                        small.width as f32 / self.picture.width.max(1) as f32 * neofx::look_scale(self.picture.width, self.picture.height);
                    self.previewer.request(PreviewJob { graph, node, source: Arc::clone(small), scale, key: self.preview_key });
                    self.wanted = Some(want);
                }
            }
            None => {
                self.wanted = None;
                self.preview.rendered = None;
                self.preview.took = None;
                self.preview.error = None;
            }
        }
        if let Some(r) = self.previewer.take()
            && r.key > self.shown_key
            && self.wanted.is_some()
        {
            self.shown_key = r.key;
            self.preview.took = Some(r.took);
            match r.image {
                Ok(img) => {
                    self.preview.error = None;
                    let tex = color_image(&img);
                    match &mut self.preview.rendered {
                        Some(t) => t.set(tex, TextureOptions::LINEAR),
                        None => self.preview.rendered = Some(ctx.load_texture("preview", tex, TextureOptions::LINEAR)),
                    }
                }
                Err(e) => self.preview.error = Some(e),
            }
        }
        // Thumbnails.
        for (id, hash, img) in self.thumbnailer.take() {
            if let Some(i) = proposal_thumb_index(&id, self.agent_key) {
                let tex = ctx.load_texture(id, color_image(&img), TextureOptions::LINEAR);
                self.agent_ui.thumbs.insert(i, tex);
                continue;
            }
            self.thumb_pending.remove(&id);
            let current = self.facts.hashes.get(&id).map(|h| h ^ self.thumb_picture.fp.rotate_left(17));
            if current != Some(hash) {
                continue;
            }
            let tex = color_image(&img);
            match self.thumbs.get_mut(&id) {
                Some(t) => t.set(tex, TextureOptions::LINEAR),
                None => {
                    let t = ctx.load_texture(format!("thumb-{id}"), tex, TextureOptions::LINEAR);
                    self.thumbs.insert(id.clone(), t);
                }
            }
            self.thumb_hash.insert(id, hash);
        }
        // Exports.
        let mut finished = Vec::new();
        self.tasks.retain(|t| match t.poll() {
            Some(r) => {
                finished.push(r);
                false
            }
            None => true,
        });
        for r in finished {
            match r {
                Ok(text) => self.notify(Kind::Done, text),
                Err(e) => self.notify(Kind::Problem, e),
            }
        }
    }

    // ----------------------------------------------------------------------------------------
    // Drawing

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let mut fired = Vec::new();
        // egui matches a shortcut without Shift to a press with Shift too, so the longer
        // combinations (Ctrl+Shift+S) must be tried before the shorter ones (Ctrl+S).
        let mut order = Action::ALL;
        order.sort_by_key(|a| std::cmp::Reverse(a.info().shortcut.map_or(0, |s| u8::from(s.modifiers.shift) + u8::from(s.modifiers.alt))));
        ctx.input_mut(|i| {
            for a in order {
                // While typing, undo and redo belong to the text field.
                if typing && matches!(a, Action::Undo | Action::Redo | Action::DuplicateNode) {
                    continue;
                }
                if let Some(s) = a.info().shortcut
                    && i.consume_shortcut(&s)
                {
                    fired.push(a);
                }
            }
            if !typing && i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Y)) {
                fired.push(Action::Redo);
            }
            if !typing && i.key_pressed(egui::Key::Delete) {
                fired.push(Action::DeleteNode);
            }
        });
        for a in fired {
            self.act(ctx, a);
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, out: &mut Vec<Intent>) {
        let t = tokens();
        let bar = ui.max_rect();
        egui::MenuBar::new().ui(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            brand_mark(ui.painter(), r);
            ui.add_space(2.0);
            ui.menu_button(tr("File"), |ui| {
                for a in [Action::NewDocument, Action::Open, Action::Save, Action::SaveAs] {
                    menu_item(ui, a, true, out);
                }
                ui.separator();
                for a in [Action::OpenImage, Action::SampleScene, Action::SampleChart] {
                    menu_item(ui, a, true, out);
                }
                ui.separator();
                let some = self.preview_node().is_some() || self.proposal_preview.is_some();
                for a in [Action::ExportPng, Action::ExportBundle, Action::ExportPlugin] {
                    menu_item(ui, a, some, out);
                }
                menu_item(ui, Action::ExportPluginPack, true, out);
            });
            ui.menu_button(tr("Edit"), |ui| {
                let undo = self.doc.undo_label().map_or_else(|| tr("Undo").to_owned(), |l| trf("Undo {what}", &[("what", l)]));
                let redo = self.doc.redo_label().map_or_else(|| tr("Redo").to_owned(), |l| trf("Redo {what}", &[("what", l)]));
                labelled_item(ui, Action::Undo, &undo, self.doc.undo_label().is_some(), out);
                labelled_item(ui, Action::Redo, &redo, self.doc.redo_label().is_some(), out);
                ui.separator();
                menu_item(ui, Action::CommandPalette, true, out);
                menu_item(ui, Action::FocusSearch, true, out);
            });
            ui.menu_button(tr("Node"), |ui| {
                let sel = self.selected.as_ref().and_then(|id| self.doc.graph().node(id));
                let composite = sel.is_some_and(|n| !n.is_genesis());
                menu_item(ui, Action::NewNode, true, out);
                menu_item(ui, Action::DuplicateNode, composite, out);
                menu_item(ui, Action::DeleteNode, composite, out);
                ui.separator();
                menu_item(ui, Action::BlendMarked, self.marked.len() >= 2, out);
                menu_item(ui, Action::ClearMarks, !self.marked.is_empty(), out);
                menu_item(ui, Action::PinPreview, sel.is_some() || self.pinned.is_some(), out);
            });
            ui.menu_button(tr("View"), |ui| {
                for a in
                    [Action::ToggleCompare, Action::ShowLibrary, Action::ShowAgent, Action::ShowGraph, Action::ShowStack, Action::FitView]
                {
                    menu_item(ui, a, true, out);
                }
                ui.separator();
                ui.menu_button(tr("Interface Brightness"), |ui| {
                    let now = theme::brightness();
                    for b in theme::Brightness::ALL {
                        if ui.radio(now == b, tr(b.label())).clicked() && now != b {
                            out.push(Intent::Act(Action::SwitchBrightness));
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button(tr("Help"), |ui| menu_item(ui, Action::About, true, out));
            // The document's name in the middle of the bar, as PhotoCraft shows its open file.
            let title = format!("{}{}", self.doc.title(), if self.doc.is_dirty() { " •" } else { "" });
            ui.painter().text(bar.center(), egui::Align2::CENTER_CENTER, title, egui::FontId::proportional(12.5), t.text);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let k = Action::CommandPalette.info().shortcut.map(|s| ui.ctx().format_shortcut(&s)).unwrap_or_default();
                let search = egui::Button::new(RichText::new(format!("🔍  {}", tr("Search"))).color(t.text_dim))
                    .shortcut_text(RichText::new(k).color(t.text_faint))
                    .min_size(egui::vec2(180.0, 22.0));
                if ui.add(search).on_hover_text(tr("Run any action or jump to any node")).clicked() {
                    out.push(Intent::Act(Action::CommandPalette));
                }
                let sun = if theme::brightness() == theme::Brightness::Dark { "☀" } else { "🌙" };
                if widgets::icon_button(ui, sun, tr("Switch Interface Brightness")).clicked() {
                    out.push(Intent::Act(Action::SwitchBrightness));
                }
                ui.add_space(6.0);
                if ui
                    .add_enabled(self.doc.redo_label().is_some(), egui::Button::new("↷").frame_when_inactive(false))
                    .on_hover_text(tr("Redo"))
                    .clicked()
                {
                    out.push(Intent::Act(Action::Redo));
                }
                if ui
                    .add_enabled(self.doc.undo_label().is_some(), egui::Button::new("↶").frame_when_inactive(false))
                    .on_hover_text(tr("Undo"))
                    .clicked()
                {
                    out.push(Intent::Act(Action::Undo));
                }
            });
        });
    }

    /// The options bar under the menus: what is previewed and how, as PhotoCraft's options bar
    /// carries the current tool's settings.
    fn options_bar(&mut self, ui: &mut egui::Ui, out: &mut Vec<Intent>) {
        let t = tokens();
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            let sel = self.selected.as_ref().and_then(|id| self.doc.graph().node(id));
            match (&self.proposal_preview, sel) {
                (Some(p), _) => {
                    widgets::dot(ui, t.agent);
                    ui.label(
                        RichText::new(trf("NeoAgent proposal: {name}", &[("name", &p.name)])).font(theme::semibold(12.5)).color(t.agent),
                    );
                }
                (None, Some(n)) => {
                    widgets::dot(ui, self.facts.color(&n.id));
                    ui.label(RichText::new(&n.name).font(theme::semibold(12.5)));
                    ui.label(RichText::new(theme::level_name(self.facts.level(&n.id))).color(t.text_dim));
                }
                (None, None) => {
                    ui.label(RichText::new(tr("Nothing selected")).color(t.text_dim));
                }
            }
            widgets::bar_divider(ui);
            ui.label(RichText::new(tr("Picture:")).color(t.text_dim));
            ui.menu_button(format!("🖼 {}", self.picture_name), |ui| {
                for a in [Action::OpenImage, Action::SampleScene, Action::SampleChart] {
                    menu_item(ui, a, true, out);
                }
            })
            .response
            .on_hover_text(tr("The picture the preview, the thumbnails and NeoAgent use (you can also drop a picture on the window)"));
            widgets::bar_divider(ui);
            ui.checkbox(&mut self.preview.compare, tr("Before / After")).on_hover_text(tr(Action::ToggleCompare.info().help));
            widgets::bar_divider(ui);
            ui.label(RichText::new(tr("Preview:")).color(t.text_dim));
            egui::ComboBox::from_id_salt("preview-quality").width(96.0).selected_text(tr(self.preview.quality.label())).show_ui(ui, |ui| {
                for q in [Quality::Draft, Quality::Fine, Quality::Full] {
                    ui.selectable_value(&mut self.preview.quality, q, tr(q.label()));
                }
            });
            widgets::bar_divider(ui);
            let mut pinned = self.pinned.is_some();
            let pin_tip = match self.pinned.as_ref().and_then(|id| self.doc.graph().node(id)) {
                Some(n) => trf("Previewing {name} while you edit other nodes; untick to preview the selected node", &[("name", &n.name)]),
                None => tr(Action::PinPreview.info().help).to_owned(),
            };
            if ui.add_enabled(pinned || sel.is_some(), egui::Checkbox::new(&mut pinned, tr("Pin Preview"))).on_hover_text(pin_tip).changed()
            {
                out.push(Intent::Pin(if pinned { self.selected.clone() } else { None }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can = self.preview_node().is_some() || self.proposal_preview.is_some();
                if ui
                    .add_enabled_ui(can, |ui| widgets::pill(ui, tr("Export Plug-in…")))
                    .inner
                    .on_hover_text(tr(Action::ExportPlugin.info().help))
                    .clicked()
                {
                    out.push(Intent::Act(Action::ExportPlugin));
                }
                if ui
                    .add_enabled_ui(can, |ui| widgets::pill(ui, tr("Export Picture…")))
                    .inner
                    .on_hover_text(tr(Action::ExportPng.info().help))
                    .clicked()
                {
                    out.push(Intent::Act(Action::ExportPng));
                }
            });
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        let t = tokens();
        ui.horizontal(|ui| {
            ui.set_min_height(20.0);
            let small = |s: String| RichText::new(s).small().color(t.text_dim);
            egui::Frame::new().fill(t.field).corner_radius(t.radius_sm).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
                ui.label(RichText::new(format!("{:.0} %", self.preview.zoom * 100.0)).monospace().small());
            });
            widgets::bar_divider(ui);
            ui.label(small(format!("{} × {} px", self.picture.width, self.picture.height)));
            widgets::bar_divider(ui);
            let mut quality = if self.preview.detail {
                tr("Full size while zoomed in").to_owned()
            } else {
                trf("{q} preview", &[("q", tr(self.preview.quality.label()))])
            };
            if let Some(took) = self.preview.took {
                quality = format!("{quality} · {}", trf("{ms} ms", &[("ms", &format!("{:.0}", took.as_secs_f64() * 1000.0))]));
            }
            ui.label(small(quality));
            widgets::bar_divider(ui);
            let g = self.doc.graph();
            let composites = g.nodes().filter(|n| !n.is_genesis()).count();
            let genesis = g.len() - composites;
            ui.label(small(trf("{a} nodes · {b} genesis", &[("a", &composites.to_string()), ("b", &genesis.to_string())])));
            let s = self.agent.status();
            if s.total > 0 && s.measured < s.total {
                widgets::bar_divider(ui);
                ui.label(small(trf("NeoAgent learning {a}/{b}", &[("a", &s.measured.to_string()), ("b", &s.total.to_string())])));
            }
            for task in &self.tasks {
                widgets::bar_divider(ui);
                ui.spinner();
                ui.label(RichText::new(&task.label).small());
            }
            if let Some(n) = self.notices.last() {
                widgets::bar_divider(ui);
                ui.label(small(n.text.clone()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(trf("LINXEN · NeoSet {v}", &[("v", env!("CARGO_PKG_VERSION"))])).small().color(t.text_faint));
            });
        });
    }

    fn palette(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let Some(p) = &mut self.palette else { return };
        let mut close = false;
        let q = p.query.to_lowercase();
        let mut items: Vec<(String, String, Intent)> = Action::ALL
            .iter()
            .filter(|a| **a != Action::CommandPalette)
            .filter(|a| q.is_empty() || tr(a.info().label).to_lowercase().contains(&q) || a.info().help.to_lowercase().contains(&q))
            .map(|a| {
                (tr(a.info().label).to_owned(), a.info().shortcut.map(|s| ctx.format_shortcut(&s)).unwrap_or_default(), Intent::Act(*a))
            })
            .collect();
        if !q.is_empty() {
            let mut nodes: Vec<&neodag::Node> = self.doc.graph().nodes().filter(|n| panels::library::matches(n, &q)).collect();
            nodes.sort_by_key(|n| {
                (n.name.to_lowercase().find(&q).unwrap_or(99), std::cmp::Reverse(self.facts.level(&n.id)), n.name.clone())
            });
            items.extend(
                nodes
                    .into_iter()
                    .take(30)
                    .map(|n| (n.name.clone(), theme::level_name(self.facts.level(&n.id)), Intent::Select(n.id.clone()))),
            );
        }
        let modal = egui::Modal::new(egui::Id::unique("command-palette")).show(ctx, |ui| {
            ui.set_width(520.0);
            let edit = ui
                .add(egui::TextEdit::singleline(&mut p.query).hint_text(tr("Type an action or a node name…")).desired_width(f32::INFINITY));
            edit.request_focus();
            let (down, up, enter, esc) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if edit.changed() {
                p.index = 0;
            }
            if down {
                p.index = (p.index + 1).min(items.len().saturating_sub(1));
            }
            if up {
                p.index = p.index.saturating_sub(1);
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for (i, (label, hint, intent)) in items.iter().enumerate() {
                    let chosen = i == p.index;
                    let r = ui.add(
                        egui::Button::new(label)
                            .selected(chosen)
                            .right_text(RichText::new(hint).color(tokens().text_dim))
                            .min_size(egui::vec2(ui.available_width(), 24.0)),
                    );
                    if chosen && (down || up) {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() || (chosen && enter) {
                        out.push(intent.clone());
                        close = true;
                    }
                }
                if items.is_empty() {
                    ui.label(RichText::new(tr("Nothing matches")).color(tokens().text_dim));
                }
            });
            if esc {
                close = true;
            }
        });
        if close || modal.should_close() {
            self.palette = None;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        if let Some(action) = self.confirm_discard {
            let mut decided = None;
            egui::Modal::new(egui::Id::unique("confirm-discard")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(tr("Discard your changes?"));
                ui.label(tr("The NeoDAG has changes that are not saved."));
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::pill_primary(ui, tr("Save First")).clicked() {
                        decided = Some(Some(Action::Save));
                    }
                    if widgets::pill(ui, RichText::new(tr("Discard")).color(tokens().danger).text()).clicked() {
                        decided = Some(Some(action));
                    }
                    if widgets::pill(ui, tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        decided = Some(None);
                    }
                });
            });
            if let Some(d) = decided {
                if let Some(a) = d {
                    if a == Action::Save {
                        self.confirm_discard = None;
                        out.push(Intent::Act(Action::Save));
                        return;
                    }
                    // Mark as decided so the action runs without asking again.
                    self.doc.mark_saved(self.doc.path.clone().unwrap_or_default());
                    out.push(Intent::Act(a));
                }
                self.confirm_discard = None;
            }
        }
        if self.about {
            let mut open = true;
            egui::Window::new(tr("About NeoSet")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                    brand_mark(ui.painter(), r);
                    ui.vertical(|ui| {
                        ui.heading(format!("NeoSet {}", env!("CARGO_PKG_VERSION")));
                        ui.label(RichText::new(tr("LINXENCraft plug-in set · #1")).color(tokens().text_dim));
                    });
                });
                ui.label(tr("Agentic looks for PhotoCraft, built on NeoDAG: a hierarchy of tiny genesis operations, micro settings, components, looks and signatures, every one editable, blendable and reusable."));
                ui.label(tr("NeoAgent runs entirely on your computer: no downloads, no account, no cloud."));
                ui.label(RichText::new(tr("By LINXEN. Dual-licensed MIT or Apache-2.0.")).small().color(tokens().text_dim));
            });
            self.about = open;
        }
    }

    /// Files dropped on the window: a picture to preview on (or, over NeoAgent, to match), a
    /// NeoDAG to open.
    fn file_drops(&mut self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let over_agent = self.side == SideTab::Agent && ctx.pointer_hover_pos().is_some_and(|p| self.side_rect.contains(p));
            let text = if over_agent {
                tr("Drop a picture for NeoAgent to match")
            } else {
                tr("Drop a picture to preview on it, or a NeoDAG (.json) to open it")
            };
            let screen = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("file-drop")));
            p.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(140));
            p.rect_stroke(screen.shrink(8.0), 8.0, egui::Stroke::new(2.0, tokens().accent), egui::StrokeKind::Inside);
            p.text(screen.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(18.0), egui::Color32::WHITE);
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let path = f.path().to_path_buf();
            if !path.is_absolute() {
                self.notify(Kind::Problem, tr("Only files from your computer can be dropped here"));
                continue;
            }
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "json" => {
                    self.pending_open = Some(path);
                    self.act(ctx, Action::Open);
                }
                "png" | "jpg" | "jpeg" | "webp" => {
                    let over_agent = self.side == SideTab::Agent && ctx.pointer_hover_pos().is_some_and(|p| self.side_rect.contains(p));
                    if over_agent {
                        self.set_reference(ctx, &path);
                    } else {
                        match read_picture(&path) {
                            Ok(img) => self.set_picture(img, file_name(&path)),
                            Err(e) => self.notify(Kind::Problem, e),
                        }
                    }
                }
                _ => self.notify(
                    Kind::Problem,
                    trf("NeoSet opens pictures (PNG, JPEG, WebP) and NeoDAG files (.json), not {name}", &[("name", &file_name(&path))]),
                ),
            }
        }
    }

    /// The name of what is being dragged, beside the pointer.
    fn drag_ghost(&self, ctx: &egui::Context) {
        let text = if let Some(d) = egui::DragAndDrop::payload::<panels::DragNode>(ctx) {
            format!("+ {}", self.doc.graph().node(&d.0).map_or(d.0.as_str(), |n| n.name.as_str()))
        } else if let Some(d) = egui::DragAndDrop::payload::<panels::DragPath>(ctx) {
            let name =
                self.doc.graph().edge(&d.parent, d.edge).and_then(|e| self.doc.graph().node(&e.source)).map_or("", |n| n.name.as_str());
            format!("↕ {name}")
        } else {
            return;
        };
        let Some(pos) = ctx.pointer_hover_pos() else { return };
        egui::Area::new(egui::Id::unique("drag-ghost"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos + egui::vec2(16.0, 12.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(RichText::new(text).font(theme::semibold(12.5)));
                });
            });
    }

    fn notices(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.notices
            .retain(|n| now.duration_since(n.at) < if n.kind == Kind::Problem { Duration::from_secs(14) } else { Duration::from_secs(7) });
        if self.notices.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        egui::Area::new(egui::Id::unique("notices")).anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-14.0, -36.0)).show(ctx, |ui| {
            ui.set_max_width(420.0);
            for n in &self.notices {
                let color = match n.kind {
                    Kind::Info => tokens().text_dim,
                    Kind::Done => tokens().ok,
                    Kind::Problem => tokens().danger,
                };
                egui::Frame::new()
                    .fill(tokens().chrome)
                    .shadow(egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: egui::Color32::from_black_alpha(120) })
                    .stroke(egui::Stroke::new(1.0, theme::fade(color, 0.7)))
                    .corner_radius(tokens().radius)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(&n.text).color(tokens().text));
                    });
                ui.add_space(4.0);
            }
        });
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = format!("{}{} — NeoSet Studio", self.doc.title(), if self.doc.is_dirty() { " •" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// For `--screenshot`: once the preview, thumbnails and agent have settled, saves the window.
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        if self.screenshot_done.load(std::sync::atomic::Ordering::Acquire) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let settled = !self.previewer.is_busy()
            && (self.wanted.is_none() || (self.preview.rendered.is_some() && self.shown_key == self.preview_key))
            && !self.awaiting_agent
            && self.thumb_pending.is_empty()
            && self.started.elapsed() > Duration::from_secs(2);
        let timeout = self.started.elapsed() > Duration::from_secs(120);
        if (settled || timeout) && !self.screenshot_requested {
            self.screenshot_requested = true;
            let done = Arc::clone(&self.screenshot_done);
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size;
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                match image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    Some(buf) => {
                        if let Err(e) = buf.save(&path) {
                            eprintln!("neoset: could not save the screenshot: {e}");
                        }
                    }
                    None => eprintln!("neoset: the screenshot has the wrong size"),
                }
                done.store(true, std::sync::atomic::Ordering::Release);
                ctx2.request_repaint();
            });
        }
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        self.shortcuts(&ctx);
        let mut out: Vec<Intent> = Vec::new();

        let t = tokens();
        egui::Panel::top("menu").frame(egui::Frame::new().fill(t.chrome).inner_margin(egui::Margin::symmetric(8, 3))).show(ui, |ui| {
            self.menu_bar(ui, &mut out);
        });
        egui::Panel::top("options").frame(egui::Frame::new().fill(t.chrome).inner_margin(egui::Margin::symmetric(10, 3))).show(ui, |ui| {
            self.options_bar(ui, &mut out);
        });
        egui::Panel::bottom("status").frame(egui::Frame::new().fill(t.chrome).inner_margin(egui::Margin::symmetric(8, 2))).show(ui, |ui| {
            self.status_bar(ui);
        });
        let dock = egui::Frame::new().fill(t.chrome);
        let side = egui::Panel::left("side").frame(dock).resizable(true).default_size(320.0).size_range(260.0..=560.0).show(ui, |ui| {
            let tabs = [(SideTab::Library, tr("Library")), (SideTab::Agent, tr("NeoAgent"))];
            let library = &mut self.library;
            let mut menu = |ui: &mut egui::Ui| {
                ui.checkbox(&mut library.thumbnails, tr("Show Thumbnails"));
                if ui.button(tr(Action::FocusSearch.info().label)).clicked() {
                    library.focus_search = true;
                    ui.close();
                }
            };
            if widgets::tab_strip(ui, &tabs, &mut self.side, Some(&mut menu)) && self.side == SideTab::Agent {
                self.agent_ui.focus_prompt = true;
            }
            let status = self.agent.status();
            let view = view!(self);
            widgets::panel_body(ui, |ui| match self.side {
                SideTab::Library => panels::library::show(ui, &mut self.library, &view, &mut out),
                SideTab::Agent => panels::agent::show(ui, &mut self.agent_ui, &status, &view, &mut out),
            });
        });
        self.side_rect = side.response.rect;
        egui::Panel::right("inspector").frame(dock).resizable(true).default_size(380.0).size_range(300.0..=640.0).show(ui, |ui| {
            let mut tab = 0;
            let mut menu = |ui: &mut egui::Ui| {
                for a in [Action::DuplicateNode, Action::PinPreview, Action::ExportPlugin, Action::ExportBundle, Action::DeleteNode] {
                    menu_item(ui, a, true, &mut out);
                }
            };
            widgets::tab_strip(ui, &[(0, tr("Properties"))], &mut tab, Some(&mut menu));
            // While a proposal is on the picture, say so above the node these properties are of.
            if let (Some(p), Some(i)) = (&self.proposal_preview, self.agent_ui.previewing) {
                let t = theme::tokens();
                egui::Frame::new()
                    .fill(theme::fade(t.agent, 0.12))
                    .stroke(egui::Stroke::new(1.0, theme::fade(t.agent, 0.5)))
                    .corner_radius(t.radius)
                    .inner_margin(8.0)
                    .outer_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 0 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            egui::RichText::new(trf(
                                "The picture shows NeoAgent's proposal “{name}”. Add it to your NeoDAG to edit it here.",
                                &[("name", &p.name)],
                            ))
                            .color(t.text),
                        );
                        ui.horizontal(|ui| {
                            if !self.agent_ui.added.contains_key(&i)
                                && widgets::pill_primary(ui, format!("+ {}", tr("Add to NeoDAG"))).clicked()
                            {
                                out.push(Intent::AgentAccept(i));
                            }
                            if widgets::pill(ui, tr("Stop Preview")).clicked() {
                                out.push(Intent::AgentPreview(None));
                            }
                        });
                    });
            }
            let view = view!(self);
            let rev = self.doc.rev();
            widgets::panel_body(ui, |ui| panels::inspector::show(ui, &mut self.inspector, &view, rev, &mut out));
        });
        egui::Panel::bottom("structure").frame(dock).resizable(true).default_size(360.0).size_range(160.0..=900.0).show(ui, |ui| {
            let tabs = [(BottomTab::Stack, tr("Stack")), (BottomTab::Graph, tr("Graph"))];
            let mut fit = false;
            let mut menu = |ui: &mut egui::Ui| {
                if ui.button(tr(Action::FitView.info().label)).clicked() {
                    fit = true;
                    ui.close();
                }
            };
            widgets::tab_strip(ui, &tabs, &mut self.bottom, Some(&mut menu));
            if fit {
                out.push(Intent::Act(Action::FitView));
            }
            let view = view!(self);
            let rev = self.doc.rev();
            widgets::panel_body(ui, |ui| match (self.bottom, &self.proposal_preview) {
                (BottomTab::Graph, _) => panels::graph::show(ui, &mut self.graph_view, &view, rev, &mut out),
                (BottomTab::Stack, None) => panels::stack::show(ui, &mut self.stack_view, &view, None, &mut out),
                (BottomTab::Stack, Some(p)) => {
                    // A previewed proposal shows its own stack, from the copy of the graph it is in.
                    let proposal = View { graph: &p.graph, facts: &p.facts, ..view };
                    panels::stack::show(ui, &mut self.stack_view, &proposal, Some(&p.node), &mut out);
                }
            });
        });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let name = match &self.proposal_preview {
                Some(_) => None,
                None => self.preview_node().and_then(|id| self.doc.graph().node(id)).map(|n| n.name.as_str()),
            };
            let showing = Showing {
                name,
                pinned: self.pinned.is_some(),
                proposal: self.proposal_preview.as_ref().map(|p| p.name.as_str()),
                busy: self.previewer.is_busy(),
            };
            panels::preview::show(ui, &mut self.preview, showing, &mut out);
        });

        self.drag_ghost(&ctx);
        self.file_drops(&ctx);
        self.palette(&ctx, &mut out);
        self.dialogs(&ctx, &mut out);
        for intent in out {
            self.apply(&ctx, intent);
        }
        self.notices(&ctx);
        self.update_title(&ctx);
        self.screenshot(&ctx);
    }
}

fn menu_item(ui: &mut egui::Ui, a: Action, enabled: bool, out: &mut Vec<Intent>) {
    labelled_item(ui, a, tr(a.info().label), enabled, out);
}

fn labelled_item(ui: &mut egui::Ui, a: Action, label: &str, enabled: bool, out: &mut Vec<Intent>) {
    let info = a.info();
    let mut b = egui::Button::new(label);
    if let Some(s) = info.shortcut {
        b = b.shortcut_text(ui.ctx().format_shortcut(&s));
    }
    if ui.add_enabled(enabled, b).on_hover_text(tr(info.help)).clicked() {
        out.push(Intent::Act(a));
        ui.close();
    }
}

/// The LINXEN mark: two offset rounded squares in cyan and magenta.
fn brand_mark(p: &egui::Painter, r: egui::Rect) {
    let s = r.width() * 0.62;
    let a = egui::Rect::from_min_size(r.min, egui::vec2(s, s));
    let b = egui::Rect::from_min_size(r.max - egui::vec2(s, s), egui::vec2(s, s));
    p.rect_filled(a, 3.0, theme::fade(tokens().accent, 0.9));
    p.rect_filled(b, 3.0, theme::fade(tokens().agent, 0.85));
    p.rect_filled(a.intersect(b), 1.0, Color32::WHITE);
}

fn stock() -> Graph {
    neodag::stock::graph().unwrap_or_else(|e| {
        eprintln!("neoset: the stock NeoDAG did not load ({e}); starting with genesis nodes only");
        Graph::new()
    })
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn read_graph(p: &Path) -> Result<Graph, String> {
    let text = std::fs::read_to_string(p)
        .map_err(|e| trf("Could not read {name}: {error}", &[("name", &file_name(p)), ("error", &e.to_string())]))?;
    neodag::io::from_json(&text)
        .map_err(|e| trf("{name} is not a NeoDAG this version can open: {error}", &[("name", &file_name(p)), ("error", &e.to_string())]))
}

/// Reads a picture at full precision (16-bit files keep their precision).
pub fn read_picture(p: &Path) -> Result<Image, String> {
    neofx::files::read(p).map_err(|e| trf("Could not open {name}: {error}", &[("name", &file_name(p)), ("error", &e)]))
}

/// Writes a picture: 16-bit PNG, or JPEG.
pub fn write_picture(img: &Image, p: &Path) -> Result<(), String> {
    neofx::files::write(img, p).map_err(|e| trf("Could not save {name}: {error}", &[("name", &file_name(p)), ("error", &e)]))
}

fn color_image(img: &Image) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.to_rgba8())
}
