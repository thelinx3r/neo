//! NeoSet Studio: the window, its views, and everything they ask for.

mod agent;
mod bars;
mod dialogs;
mod files;
mod pick;
mod render;
mod subject;
mod tour;

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, vec2};
use neodag::project::{self, LOOK};
use neodag::{Command, EdgeId, Graph, Mode, NodeId, Outcome, ParamSpec, Value, controls};
use neofx::Image;

use crate::actions::Action;
use crate::agent::{self as neo, AgentState};
use crate::doc::Document;
use crate::i18n::{tr, trf};
use crate::jobs::Task;
use crate::panels::blend::BlendState;
use crate::panels::blocks::BlocksState;
use crate::panels::controls::ControlsState;
use crate::panels::explore::ExploreState;
use crate::panels::library::LibraryState;
use crate::panels::map::MapState;
use crate::panels::nodes::NodesState;
use crate::panels::picture::PictureState;
use crate::panels::steps::StepsState;
use crate::panels::timeline::TimelineState;
use crate::panels::watch::WatchState;
use crate::panels::{self, Against, Ask, Facts, Intent, Path, Peek, Selection, Stage, Thumbs, View};
use crate::prefs::{Home, Prefs};
use crate::samples::{self, Sample};
use crate::theme::{self, tokens};
use crate::widgets;
use crate::workspace::{self, Layout, Pane, Workspace};

pub use files::{read_picture, write_picture};
pub use pick::FileQuestion;
pub(crate) use render::color_image;

/// The PhotoCraft plug-in every exported filter is made from (built by `scripts/build-plugin.sh`).
pub const PLUGIN_TEMPLATE: &[u8] = include_bytes!("../../../../plugins/photocraft-neoset/dist/neoset.wasm");

/// How the studio starts (from the command line).
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// A project, a picture, or a file of presets.
    pub file: Option<PathBuf>,
    pub picture: Option<PathBuf>,
    /// Opens this library item as the look.
    pub open: Option<String>,
    /// A preset to mix with the opened one, in the Blend view.
    pub blend: Option<String>,
    /// Selects the first block of the look with this name.
    pub select: Option<String>,
    pub workspace: Option<Workspace>,
    /// Brings these views to the front.
    pub show: Vec<Pane>,
    pub compare: bool,
    /// Starts with the subject shown and the brush for it at hand.
    pub subject: bool,
    /// Shows the start screen (otherwise only when nothing else was asked for).
    pub welcome: Option<bool>,
    /// Saves a picture of the window once everything has rendered, then quits.
    pub screenshot: Option<PathBuf>,
    /// The interface brightness for this run (otherwise the saved one).
    pub brightness: Option<theme::Brightness>,
    /// Where the person's settings, library and last look are.
    pub home: Home,
}

/// What a notice is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Info,
    Done,
    Problem,
}

#[derive(Debug)]
struct Notice {
    text: String,
    tone: Tone,
    at: Instant,
    /// Offers to take the change back.
    undo: bool,
}

/// The views' own state.
#[derive(Debug, Default)]
struct Panels {
    library: LibraryState,
    picture: PictureState,
    controls: ControlsState,
    steps: StepsState,
    blocks: BlocksState,
    nodes: NodesState,
    timeline: TimelineState,
    map: MapState,
    agent: AgentState,
    explore: ExploreState,
    blend: BlendState,
    watch: WatchState,
}

impl Panels {
    /// Whether a view is still making pictures of its own.
    fn is_busy(&self) -> bool {
        self.explore.is_busy() || self.blend.is_busy() || self.watch.is_busy()
    }
}

/// The studio.
pub struct Studio {
    doc: Document,
    library_facts: (u64, Facts),
    look_facts: (u64, Facts),
    /// The controls as the look's preset has them, and what they were worked out for.
    originals: (Option<(u64, NodeId)>, Vec<ParamSpec>),

    sel: Selection,
    /// The blocks the control pointed at moves.
    pointed: BTreeSet<Path>,
    pointed_key: Option<(u64, String)>,
    lit: Option<Path>,
    stage: Stage,
    /// The Inspector came to the front because a block was selected; the Controls come back when
    /// it is let go.
    came_for_block: bool,

    prefs: Prefs,
    prefs_changed: bool,
    home: Home,
    favourites: BTreeSet<String>,
    workspace: Workspace,
    layout: Layout,

    picture: Arc<Image>,
    /// Where the picture came from, for the project file.
    picture_file: Option<PathBuf>,
    /// What is known about the picture's subject, and what works on knowing more.
    subject: panels::subject::Subject,
    finder: subject::Finder,
    render: render::Render,
    thumbs: Thumbs,
    samples: samples::Previews,
    impact: HashMap<Path, f32>,
    peek: Option<Peek>,
    /// The library item just used: pointing at it shows the look, until the pointer moves on.
    spent: Option<NodeId>,

    panels: Panels,
    /// The version of the look NeoAgent's cards were last checked against, and since when.
    agent_rev: u64,
    agent_quiet: Instant,
    dialogs: dialogs::Dialogs,
    tour: Option<tour::Tour>,
    spots: tour::Spots,
    /// Views with something wider than they are, whose end is out of sight: there must be none.
    spilled: BTreeSet<Pane>,
    /// How wide the right end of the top bar is at the least, from the last frame.
    right_needs: f32,
    notices: Vec<Notice>,
    tasks: Vec<Task>,
    saver: files::Saver,
    /// The question for a file that waits for its answer.
    picking: Option<pick::Picking>,
    asker: pick::Asker,
    title: String,
    started: Instant,
    screenshot: Option<PathBuf>,
    screenshot_requested: bool,
    screenshot_done: Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for Studio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Studio").field("look", &self.doc.look_name()).field("selected", &self.sel).finish_non_exhaustive()
    }
}

/// What the views read, borrowed field by field so a view's own state can be borrowed mutably
/// beside it.
macro_rules! view {
    ($s:expr) => {
        crate::panels::View {
            doc: &$s.doc,
            photo: &$s.picture,
            subject: &$s.subject,
            library: &$s.library_facts.1,
            look: &$s.look_facts.1,
            sel: &$s.sel,
            thumbs: &$s.thumbs,
            impact: &$s.impact,
            favourites: &$s.favourites,
            pointed: &$s.pointed,
            originals: &$s.originals.1,
            lit: $s.lit.as_deref(),
            stage: $s.stage,
        }
    };
}
use view;

impl Studio {
    pub fn new(ctx: &egui::Context, opts: Options) -> Self {
        theme::install_fonts(ctx);
        let prefs = Prefs::load(&opts.home);
        theme::apply(ctx, opts.brightness.unwrap_or_else(|| prefs.brightness()));
        let mut library = panels::stock().clone();
        let mut problems = Vec::new();
        if let Err(e) = files::load_own(&mut library, &opts.home) {
            problems.push(e);
        }
        let doc = Document::new(library);
        let workspace = opts.workspace.unwrap_or(prefs.workspace);
        let layout = prefs
            .layouts
            .get(&workspace)
            .filter(|l| opts.workspace.is_none() && workspace::is_sound(l))
            .cloned()
            .unwrap_or_else(|| workspace.layout());
        let agent = AgentState::new(&opts.home);
        let picture = Arc::new(Image::filled(4, 4, [0.0, 0.0, 0.0, 1.0]));
        let mut s = Self {
            library_facts: (doc.library_rev(), Facts::of(doc.library())),
            look_facts: (doc.look_rev(), Facts::of(doc.look())),
            originals: (None, Vec::new()),
            saver: files::Saver::new(&doc),
            doc,
            sel: Selection::default(),
            pointed: BTreeSet::new(),
            pointed_key: None,
            lit: None,
            stage: Stage::default(),
            came_for_block: false,
            favourites: prefs.favourites.iter().cloned().collect(),
            prefs,
            prefs_changed: false,
            home: opts.home,
            workspace,
            layout,
            subject: panels::subject::Subject::default(),
            finder: subject::Finder::new(),
            render: render::Render::new(ctx),
            picture,
            picture_file: None,
            thumbs: Thumbs::new(),
            samples: samples::Previews::default(),
            impact: HashMap::new(),
            peek: None,
            panels: Panels { agent, ..Panels::default() },
            agent_rev: 0,
            agent_quiet: Instant::now(),
            spent: None,
            dialogs: dialogs::Dialogs::default(),
            tour: None,
            spots: tour::Spots::new(),
            spilled: BTreeSet::new(),
            right_needs: 0.0,
            notices: Vec::new(),
            tasks: Vec::new(),
            picking: None,
            asker: Arc::new(pick::system),
            title: String::new(),
            started: Instant::now(),
            screenshot: opts.screenshot.clone(),
            screenshot_requested: false,
            screenshot_done: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        s.subject.settled = s.prefs.subject_finder.settled();
        s.open_sample(Sample::Hornbill);
        for p in problems {
            s.notify(Tone::Problem, p);
        }
        let asked = opts.file.is_some() || opts.picture.is_some() || opts.open.is_some() || opts.screenshot.is_some();
        if let Some(p) = &opts.picture {
            s.open_picture(p);
        }
        if let Some(p) = &opts.file {
            s.open_file(p);
        }
        if let Some(id) = &opts.open {
            s.open_preset(id);
        }
        if let Some(id) = opts.blend {
            s.panels.blend.mix_with(id);
        }
        if let Some(name) = &opts.select {
            let all = project::places(s.doc.graph(), LOOK);
            let found = all.into_iter().find(|p| project::locate(s.doc.graph(), p).is_some_and(|x| x.name() == name));
            match found {
                Some(p) => s.select(p),
                None => s.notify(Tone::Problem, trf("The look has no block called {name}", &[("name", name)])),
            }
        }
        for p in opts.show {
            workspace::show(&mut s.layout, p);
        }
        s.panels.picture.compare = opts.compare;
        if opts.subject {
            s.subject_do(ctx, panels::subject::Do::Edit(true));
        }
        s.dialogs.welcome = opts.welcome.unwrap_or(s.prefs.welcome && !asked);
        s
    }

    /// The library and the look.
    pub fn graph(&self) -> &Graph {
        self.doc.graph()
    }

    /// Whether every picture is drawn and nothing moves.
    pub fn is_settled(&self) -> bool {
        self.render.is_settled()
            && self.is_subject_settled()
            && self.panels.agent.is_settled()
            && !self.panels.is_busy()
            && !self.dialogs.is_moving()
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The path of the selected block (empty for none).
    pub fn selected(&self) -> &[EdgeId] {
        &self.sel.path
    }

    /// Every selected block.
    pub fn selection(&self) -> &Selection {
        &self.sel
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Brings a view to the front, as its line in the Window menu does.
    pub fn bring_forward(&mut self, pane: Pane) {
        workspace::show(&mut self.layout, pane);
    }

    /// Selects the first block of the look.
    pub fn select_first(&mut self) {
        self.sel.path = self.doc.look().node(LOOK).and_then(|n| n.inputs().first()).map(|e| vec![e.id]).unwrap_or_default();
    }

    /// Views that drew something wider than themselves in the last frame, so that its end cannot be
    /// seen or clicked. For tests: there must be none, at any size of the window.
    pub fn spilled(&self) -> &BTreeSet<Pane> {
        &self.spilled
    }

    /// What is pointed at and shown on the picture for now.
    pub fn peek(&self) -> Option<&Peek> {
        self.peek.as_ref()
    }

    /// The Map view.
    pub fn map(&self) -> &MapState {
        &self.panels.map
    }

    /// Shows on the Map what a library item is made of and where it is used.
    pub fn show_on_map(&mut self, id: &str) {
        self.panels.map = MapState::around(id.to_owned());
        self.sel.item = Some(id.to_owned());
        self.sel.item_edge = None;
        workspace::show(&mut self.layout, Pane::Map);
    }

    /// The grids of the Explore view.
    pub fn explore(&self) -> &panels::explore::ExploreState {
        &self.panels.explore
    }

    /// What is known about the subject of the picture.
    pub fn subject(&self) -> &panels::subject::Subject {
        &self.subject
    }

    /// The picture being worked on, with its subject.
    pub fn picture(&self) -> &Image {
        &self.picture
    }

    /// The film of the Watch view.
    pub fn watch(&self) -> &panels::watch::WatchState {
        &self.panels.watch
    }

    /// How much of the picture each block changes, as far as it is measured.
    pub fn impact(&self) -> &HashMap<Path, f32> {
        &self.impact
    }

    fn notify(&mut self, tone: Tone, text: impl Into<String>) {
        self.note(tone, text, false);
    }

    fn note(&mut self, tone: Tone, text: impl Into<String>, undo: bool) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        // Only the newest change can be taken back from its notice.
        if undo {
            self.notices.retain(|n| !n.undo);
        }
        self.notices.push(Notice { text, tone, at: Instant::now(), undo });
        if self.notices.len() > 4 {
            self.notices.remove(0);
        }
    }

    // ----------------------------------------------------------------------------------------
    // Applying what people do

    fn run(&mut self, cmd: &Command, merge: Option<&str>) -> Option<Outcome> {
        let before = self.doc.look().node(LOOK).map(|n| n.settings().len());
        match self.doc.run(cmd, merge) {
            Ok(o) => {
                self.follow(cmd, &o, before.unwrap_or(0));
                self.after_change();
                Some(o)
            }
            Err(e) => {
                self.notify(Tone::Problem, sentence(&e.to_string()));
                None
            }
        }
    }

    /// Selects what a command made, and says what it did when that is not plain to see.
    fn follow(&mut self, cmd: &Command, o: &Outcome, controls_before: usize) {
        let g = self.doc.graph();
        let place = |parent: &str| o.edge.and_then(|e| project::place_of_edge(g, parent, e));
        let made = match cmd {
            Command::BlockAdd { parent, .. }
            | Command::BlockDuplicate { parent, .. }
            | Command::BlockGroup { parent, .. }
            | Command::BlockUngroup { parent, .. }
            | Command::BlockReplace { parent, .. }
            | Command::BlockUnlink { parent, .. } => place(parent),
            Command::BlockMove { to, .. } | Command::BlockLink { to, .. } => place(to),
            _ => None,
        };
        if let Some(p) = made {
            self.select(p);
        }
        match cmd {
            Command::LookOpen { .. } | Command::LookNew { .. } | Command::LookReset {} => self.fresh_look(),
            Command::ControlAdd { .. } => {
                let look = self.doc.look().node(LOOK).map_or(&[][..], neodag::Node::settings);
                if look.len() > controls_before {
                    self.panels.controls.reveal = look.last().map(|m| m.key.clone());
                }
                self.note(Tone::Done, o.message.clone(), true);
            }
            Command::BlockRemove { .. } | Command::BlockReset { .. } | Command::ControlRemove { .. } | Command::ControlAttach { .. } => {
                self.note(Tone::Info, o.message.clone(), true);
            }
            Command::NodeDelete { .. } | Command::NodeRestore { .. } => self.note(Tone::Info, o.message.clone(), true),
            _ => {}
        }
    }

    fn run_group(&mut self, label: &str, cmds: &[Command], merge: Option<&str>) -> bool {
        match self.doc.run_group(label, cmds, merge) {
            Ok(_) => {
                self.after_change();
                true
            }
            Err(e) => {
                self.notify(Tone::Problem, sentence(&e.to_string()));
                false
            }
        }
    }

    /// A new look was opened: everything about the old one is let go.
    fn fresh_look(&mut self) {
        self.sel = Selection::default();
        self.lit = None;
        self.stage = Stage::Whole;
        self.panels.blocks.fit = true;
        self.panels.nodes.fit = true;
        self.panels.controls.open = None;
        if self.came_for_block {
            self.came_for_block = false;
            workspace::show(&mut self.layout, Pane::Controls);
        }
    }

    /// Lets go of blocks and items that are no longer there.
    fn after_change(&mut self) {
        let g = self.doc.graph();
        let there = |p: &Path| project::locate(g, p).is_some();
        while !self.sel.path.is_empty() && !there(&self.sel.path) {
            self.sel.path.pop();
        }
        self.sel.more.retain(there);
        if self.sel.item.as_ref().is_some_and(|id| g.node(id).is_none()) {
            self.sel.item = None;
            self.sel.item_edge = None;
        }
        if self.lit.as_ref().is_some_and(|p| !there(p)) {
            self.lit = None;
        }
        if let Against::Version(v) = self.panels.picture.against
            && self.doc.history.get(v).is_none()
        {
            self.panels.picture.against = Against::Original;
        }
        self.impact.retain(|p, _| there(p));
    }

    fn select(&mut self, path: Path) {
        self.sel.item = None;
        self.sel.item_edge = None;
        self.sel.more.clear();
        let some = !path.is_empty();
        if some && path != self.sel.path {
            self.panels.steps.reveal = true;
        }
        self.sel.path = path;
        if self.lit.as_ref().is_some_and(|l| *l != self.sel.path) {
            self.lit = None;
        }
        // The Inspector is where a selected block is worked on; without one, the look's controls.
        let inspector = workspace::is_shown(&self.layout, Pane::Inspector);
        if some && inspector && !workspace::is_in_front(&self.layout, Pane::Inspector) {
            self.came_for_block = workspace::is_in_front(&self.layout, Pane::Controls);
            workspace::show(&mut self.layout, Pane::Inspector);
        } else if !some {
            self.stage = Stage::Whole;
            if std::mem::take(&mut self.came_for_block) && workspace::is_shown(&self.layout, Pane::Controls) {
                workspace::show(&mut self.layout, Pane::Controls);
            }
        }
    }

    fn select_more(&mut self, path: Path) {
        if self.sel.path.is_empty() {
            return self.select(path);
        }
        if self.sel.path == path {
            self.sel.path = self.sel.more.pop_last().unwrap_or_default();
        } else if !self.sel.more.remove(&path) {
            self.sel.more.insert(path);
        }
    }

    fn apply(&mut self, ctx: &egui::Context, intent: Intent) {
        match intent {
            Intent::Run { cmd, merge } => {
                self.run(&cmd, merge.as_deref());
            }
            Intent::Group { label, cmds, merge } => {
                self.run_group(&label, &cmds, merge.as_deref());
            }
            Intent::Select(p) => self.select(p),
            Intent::SelectMore(p) => self.select_more(p),
            Intent::Item(id, edge) => {
                self.sel.item = Some(id);
                self.sel.item_edge = edge;
                workspace::show(&mut self.layout, Pane::Inspector);
            }
            Intent::CloseItem => {
                self.sel.item = None;
                self.sel.item_edge = None;
            }
            Intent::Act(a) => self.act(ctx, a),
            Intent::WantThumb(k) => self.want_thumb(ctx, &k),
            Intent::WantPicture { key, graph, node } => self.want_picture(key, graph, node),
            Intent::Peek(p) => self.peek = Some(p),
            Intent::PointAt(key) => self.point_at(key),
            Intent::KeepLit(p) => {
                self.lit = if self.lit.as_ref() == Some(&p) { None } else { Some(p) };
            }
            Intent::Stage(s) => self.stage = s,
            Intent::Against(a) => {
                self.panels.picture.against = a;
                self.panels.picture.compare = true;
                self.panels.picture.version = None;
            }
            Intent::Go(v) => match self.doc.go(v) {
                Ok(()) => self.after_change(),
                Err(e) => self.notify(Tone::Problem, sentence(&e.to_string())),
            },
            Intent::Star(v) => {
                if let Some(v) = self.doc.history.get_mut(v) {
                    v.starred = !v.starred;
                }
                self.saver.touch_session();
            }
            Intent::ForgetVersion(v) => {
                if !self.doc.history.remove(v) {
                    self.notify(Tone::Info, tr("The version you are working on grew from that one, so it stays"));
                }
                self.after_change();
                self.saver.touch_session();
            }
            Intent::ShowPane(p) => workspace::show(&mut self.layout, p),
            Intent::DockPane(p, at) => workspace::dock(&mut self.layout, p, at),
            Intent::HidePane(p) => {
                workspace::hide(&mut self.layout, p);
                if self.layout.main_surface().is_empty() {
                    workspace::show(&mut self.layout, Pane::Picture);
                }
            }
            Intent::Adopt { nodes, title, why } => match self.doc.adopt(nodes, &title, &why) {
                Ok(()) => {
                    self.fresh_look();
                    self.after_change();
                }
                Err(e) => self.notify(Tone::Problem, sentence(&e.to_string())),
            },
            Intent::Open(id) => {
                self.spent = Some(id.clone());
                self.open_preset(&id);
            }
            Intent::Use(id) => {
                self.spent = Some(id.clone());
                self.use_item(&id);
            }
            Intent::Blend(id) => {
                self.panels.blend.mix_with(id);
                workspace::show(&mut self.layout, Pane::Blend);
            }
            Intent::Favourite(id) => {
                if !self.favourites.remove(&id) {
                    self.favourites.insert(id);
                }
                self.prefs.favourites = self.favourites.iter().cloned().collect();
                self.prefs_changed = true;
            }
            Intent::ShowOnMap(id) => {
                self.show_on_map(&id);
            }
            Intent::ShowControl(key) => {
                self.panels.controls.open = Some(key.clone());
                self.panels.controls.reveal = Some(key);
                self.came_for_block = false;
                workspace::show(&mut self.layout, Pane::Controls);
            }
            Intent::Ask(a) => self.ask(a),
            Intent::Agent(a) => self.agent(ctx, a),
            Intent::Subject(what) => self.subject_do(ctx, what),
            Intent::Explain(text) => self.notify(Tone::Info, text),
        }
    }

    /// Opens a library item as the look. The look before it stays on the timeline.
    fn open_preset(&mut self, id: &str) {
        if self.run(&Command::LookOpen { id: id.to_owned() }, None).is_some() {
            self.panels.picture.wipe();
        }
    }

    /// Adds a library item after the selected block, or at the end of the look.
    fn use_item(&mut self, id: &str) {
        self.run(&self.add_command(id), None);
    }

    /// Adding a library item: after the selected block, or at the end.
    fn add_command(&self, id: &str) -> Command {
        let g = self.doc.graph();
        let (parent, index) = match project::locate(g, &self.sel.path).filter(|_| self.sel.more.is_empty()) {
            Some(p) => {
                let at = p.parent.inputs().iter().position(|e| e.id == p.edge.id);
                (p.parent.id.clone(), at.map(|i| i + 1))
            }
            None => (LOOK.to_owned(), None),
        };
        Command::BlockAdd { source: id.to_owned(), parent, index, pos: None }
    }

    fn point_at(&mut self, key: String) {
        let now = (self.doc.look_rev(), key);
        if self.pointed_key.as_ref() == Some(&now) {
            return;
        }
        self.pointed = controls::targets(self.doc.graph(), &now.1)
            .into_iter()
            // The groups on the way are marked too: one may be closed.
            .flat_map(|t| (1..=t.path.len()).map(|n| t.path[..n].to_vec()).collect::<Vec<_>>())
            .collect();
        self.pointed_key = Some(now);
    }

    /// The parent and the edges of the selected blocks, when they stand in one group.
    fn siblings(&self) -> Option<(NodeId, Vec<EdgeId>)> {
        let g = self.doc.graph();
        let all: Vec<(NodeId, EdgeId)> = self.sel.all().iter().filter_map(|p| project::edge_at(g, p)).collect();
        let parent = all.first()?.0.clone();
        if all.iter().any(|(p, _)| *p != parent) {
            return None;
        }
        // In the order they run.
        let order: Vec<EdgeId> = g.node(&parent)?.inputs().iter().map(|e| e.id).filter(|id| all.iter().any(|(_, e)| e == id)).collect();
        Some((parent, order))
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        let need_block = tr("Click a block first");
        match action {
            Action::NewLook => {
                self.run(&Command::LookNew { name: Some(tr("New look").to_owned()) }, None);
            }
            Action::Open => self.pick_file(),
            Action::SaveProject => self.save_project(false),
            Action::SaveProjectAs => self.save_project(true),
            Action::SavePreset => self.ask(Ask::Save(Path::new())),
            Action::UpdatePreset => self.update_preset(),
            Action::OpenImage => self.pick_picture(),
            Action::Sample(s) => self.open_sample(s),
            Action::ExportPng => self.export_picture(),
            Action::ExportBundle => self.export_bundle(),
            Action::ExportPlugin => self.export_plugin(),
            Action::ExportPluginPack => self.export_plugin_pack(),
            Action::ImportPresets => self.import_presets(),
            Action::ExportPresets => self.export_presets(),
            Action::ResetLibrary => self.reset_library(),
            Action::Undo if self.is_brush_undo() => self.undo_stroke(),
            Action::Redo if self.is_brush_redo() => self.redo_stroke(),
            Action::Undo => match self.doc.undo() {
                Some(l) => {
                    self.after_change();
                    self.notices.retain(|n| !n.undo);
                    self.notify(Tone::Info, trf("Undid: {what}", &[("what", &l)]));
                }
                None => self.notify(Tone::Info, tr("Nothing to undo")),
            },
            Action::Redo => match self.doc.redo() {
                Some(l) => {
                    self.after_change();
                    self.notify(Tone::Info, trf("Redid: {what}", &[("what", &l)]));
                }
                None => self.notify(Tone::Info, tr("Nothing to redo")),
            },
            Action::AddBlock => {
                let g = self.doc.graph();
                let (parent, index) = match project::locate(g, &self.sel.path) {
                    Some(p) => (p.parent.id.clone(), p.parent.inputs().iter().position(|e| e.id == p.edge.id).map(|i| i + 1)),
                    None => (LOOK.to_owned(), None),
                };
                self.ask(Ask::Add { parent, index, pos: None });
            }
            Action::ToggleBlock => {
                let all = self.sel.all();
                let on = all.iter().any(|p| project::locate(self.doc.graph(), p).is_some_and(|x| x.edge.enabled));
                let cmds: Vec<Command> = all
                    .iter()
                    .map(|p| Command::BlockSet { path: p.clone(), name: None, blend: None, mask: None, enabled: Some(!on), mode: None })
                    .collect();
                match cmds.as_slice() {
                    [] => self.notify(Tone::Info, need_block),
                    [one] => {
                        self.run(one, None);
                    }
                    many => {
                        self.run_group(tr(if on { "Switched blocks off" } else { "Switched blocks on" }), many, None);
                    }
                }
            }
            Action::Duplicate => {
                let cmds: Vec<Command> = self
                    .sel
                    .all()
                    .iter()
                    .filter_map(|p| project::edge_at(self.doc.graph(), p))
                    .map(|(parent, edge)| Command::BlockDuplicate { parent, edge })
                    .collect();
                match cmds.as_slice() {
                    [] => self.notify(Tone::Info, need_block),
                    [one] => {
                        self.run(one, None);
                    }
                    many => {
                        self.run_group(tr("Duplicated blocks"), many, None);
                    }
                }
            }
            Action::Delete => self.delete(),
            Action::Group | Action::GroupParallel => {
                let mode = if action == Action::Group { Mode::Chain } else { Mode::Mix };
                match self.siblings() {
                    Some((parent, edges)) => {
                        self.run(&Command::BlockGroup { parent, edges, name: Some(tr("Group").to_owned()), mode }, None);
                    }
                    None if self.sel.path.is_empty() => {
                        self.notify(Tone::Info, tr("Click the blocks to group first (hold Ctrl to choose more than one)"));
                    }
                    None => {
                        self.notify(Tone::Info, tr("Blocks from different groups cannot be grouped: move them next to each other first"))
                    }
                }
            }
            Action::Ungroup => {
                let single = project::locate(self.doc.graph(), &self.sel.path).is_none_or(|p| project::is_single(self.doc.graph(), p.node));
                match project::edge_at(self.doc.graph(), &self.sel.path) {
                    Some((parent, edge)) if !single => {
                        self.run(&Command::BlockUngroup { parent, edge }, None);
                    }
                    _ => self.notify(Tone::Info, tr("Click a group first")),
                }
            }
            Action::ResetBlock => {
                if self.sel.path.is_empty() {
                    self.notify(Tone::Info, need_block);
                } else {
                    self.run(&Command::BlockReset { path: self.sel.path.clone() }, None);
                }
            }
            Action::ResetLook => match self.doc.origin() {
                Some(o) => {
                    let name = o.name.clone();
                    self.run(&Command::LookReset {}, None);
                    self.note(Tone::Info, trf("Everything is back as in {name}", &[("name", tr(&name))]), true);
                }
                None => self.notify(Tone::Info, tr("This look was started from scratch: go back on the timeline instead")),
            },
            Action::NewControl if self.doc.is_blank() => {
                self.notify(Tone::Info, tr("A control needs something to move: open a preset or add a block first"));
            }
            Action::NewControl => self.ask(Ask::Control),
            Action::Vary => self.vary(),
            Action::Deselect if self.subject.editing => self.subject.editing = false,
            Action::Deselect => {
                let back = workspace::is_in_front(&self.layout, Pane::Map) && self.panels.map.back();
                if let Some(id) = self.panels.map.focus().filter(|_| back).map(str::to_owned) {
                    // One step back on the map is another item, not none.
                    self.apply(ctx, Intent::Item(id, None));
                } else if back || self.sel.item.is_some() {
                    self.apply(ctx, Intent::CloseItem);
                } else {
                    self.lit = None;
                    self.select(Path::new());
                }
            }
            Action::ToggleCompare => self.panels.picture.compare = !self.panels.picture.compare,
            Action::FitView => {
                self.panels.picture.fit();
                self.panels.blocks.fit = true;
                self.panels.nodes.fit = true;
                self.panels.map.fit = true;
            }
            Action::ActualSize => self.panels.picture.view_zoom = Some(1.0 / ctx.pixels_per_point()),
            Action::EditSubject => {
                let on = !self.subject.editing;
                self.subject_do(ctx, panels::subject::Do::Edit(on));
            }
            Action::FindSubject => {
                let on = !self.prefs.find_subject;
                self.subject_do(ctx, panels::subject::Do::Auto(on));
            }
            Action::Finders => self.ask(Ask::Subject),
            Action::KeepLit => {
                if self.sel.path.is_empty() {
                    self.notify(Tone::Info, need_block);
                } else {
                    self.apply(ctx, Intent::KeepLit(self.sel.path.clone()));
                }
            }
            Action::TidyNodes => {
                let cmds = panels::nodes::tidy(&view!(self));
                if !cmds.is_empty() {
                    self.run_group(tr("Tidied up the nodes"), &cmds, None);
                }
                self.panels.nodes.fit = true;
            }
            Action::Show(p) => {
                self.came_for_block = false;
                workspace::show(&mut self.layout, p);
            }
            Action::Switch(w) => self.switch(w),
            Action::ResetWorkspace => {
                self.layout = self.workspace.layout();
                self.prefs.layouts.remove(&self.workspace);
                self.prefs_changed = true;
                self.panels.blocks.fit = true;
                self.panels.nodes.fit = true;
                self.panels.map.fit = true;
            }
            Action::SwitchBrightness => {
                let next = match theme::brightness() {
                    theme::Brightness::MediumGray => theme::Brightness::Dark,
                    theme::Brightness::Dark => theme::Brightness::MediumGray,
                };
                theme::apply(ctx, next);
                next.key().clone_into(&mut self.prefs.brightness);
                self.prefs_changed = true;
            }
            Action::LiveHover => {
                self.prefs.live_hover = !self.prefs.live_hover;
                self.prefs_changed = true;
            }
            Action::FocusSearch => {
                workspace::show(&mut self.layout, Pane::Library);
                self.panels.library.focus_search = true;
            }
            Action::AskAgent => {
                self.came_for_block = false;
                workspace::show(&mut self.layout, Pane::Agent);
                self.panels.agent.focus = true;
            }
            Action::ThreeDirections => self.agent(ctx, neo::Act::Ask(neo::Want::directions(""))),
            Action::CommandPalette => self.dialogs.palette = Some(dialogs::Palette::default()),
            Action::StartScreen => self.dialogs.welcome = true,
            Action::Tour => self.show_around(),
            Action::Shortcuts => self.dialogs.shortcuts = true,
            Action::About => self.dialogs.about = true,
        }
    }

    /// Takes the selected blocks out, and selects what stands in their place.
    fn delete(&mut self) {
        if self.sel.item.is_some() {
            if let Some(id) = self.sel.item.clone().filter(|id| panels::stock().node(id).is_none()) {
                self.ask(Ask::Delete(id));
            }
            return;
        }
        let g = self.doc.graph();
        // A block inside another chosen one goes with it.
        let all = self.sel.all();
        let outer: Vec<&Path> = all.iter().filter(|p| !all.iter().any(|q| q.len() < p.len() && p.starts_with(q))).collect();
        let cmds: Vec<Command> =
            outer.iter().filter_map(|p| project::edge_at(g, p)).map(|(parent, edge)| Command::BlockRemove { parent, edge }).collect();
        let next = project::locate(g, &self.sel.path).filter(|_| cmds.len() == 1).and_then(|p| {
            let i = p.parent.inputs().iter().position(|e| e.id == p.edge.id)?;
            let near = p.parent.inputs().get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| p.parent.inputs().get(j)))?;
            Some([&self.sel.path[..self.sel.path.len() - 1], &[near.id]].concat())
        });
        match cmds.as_slice() {
            [] => self.notify(Tone::Info, tr("Click a block first")),
            [one] => {
                if self.run(one, None).is_some() {
                    self.select(next.unwrap_or_default());
                }
            }
            many => {
                let label = trf("Removed {n} blocks", &[("n", &many.len().to_string())]);
                if self.run_group(&label, many, None) {
                    self.note(Tone::Info, label, true);
                }
            }
        }
    }

    /// Nudges the controls at random, more for those made for playing with than for detail.
    fn vary(&mut self) {
        let Some(look) = self.doc.look().node(LOOK) else { return };
        let mut seed = self.started.elapsed().as_nanos() as u64 ^ self.doc.look_rev().wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        let cmds: Vec<Command> = look
            .settings()
            .iter()
            .filter_map(|m| {
                let x = m.default_value().as_f64().filter(|_| m.is_linkable())?;
                let reach = if m.group == controls::DETAIL { 0.14 } else { 0.26 };
                // Half of them move, so each fresh take has a character of its own.
                let k = next();
                if k.abs() < 0.5 {
                    return None;
                }
                let to = (m.to_unit(x)? + next() * reach).clamp(0.0, 1.0);
                Some(Command::BlockValue { path: Path::new(), setting: Some(m.key.clone()), value: Some(Value::Num(m.from_unit(to)?)) })
            })
            .collect();
        if cmds.is_empty() {
            self.notify(Tone::Info, tr("There is nothing to vary yet: open a preset or add blocks"));
        } else if self.run_group(tr("A fresh take"), &cmds, None) {
            self.note(Tone::Info, trf("Moved {n} controls for a fresh take", &[("n", &cmds.len().to_string())]), true);
        }
    }

    fn switch(&mut self, w: Workspace) {
        self.keep_layout();
        self.workspace = w;
        self.prefs.workspace = w;
        self.layout = self.prefs.layouts.get(&w).filter(|l| workspace::is_sound(l)).cloned().unwrap_or_else(|| w.layout());
        self.prefs_changed = true;
        self.panels.blocks.fit = true;
        self.panels.nodes.fit = true;
        self.panels.map.fit = true;
        self.came_for_block = false;
    }

    /// Remembers how the person arranged this workspace.
    fn keep_layout(&mut self) {
        if workspace::is_sound(&self.layout) {
            self.prefs.layouts.insert(self.workspace, self.layout.clone());
        }
    }

    /// Facts and controls follow the document.
    fn refresh(&mut self) {
        if self.library_facts.0 != self.doc.library_rev() {
            self.library_facts = (self.doc.library_rev(), Facts::of(self.doc.library()));
        }
        if self.look_facts.0 != self.doc.look_rev() {
            self.look_facts = (self.doc.look_rev(), Facts::of(self.doc.look()));
        }
        let key = self.doc.origin().map(|o| (self.doc.library_rev(), o.id.clone()));
        if self.originals.0 != key {
            let specs = if key.is_some() { controls::original_controls(self.doc.graph()).unwrap_or_default() } else { Vec::new() };
            self.originals = (key, specs);
        }
    }

    // ----------------------------------------------------------------------------------------
    // Drawing

    fn shortcuts(&mut self, ctx: &egui::Context) {
        // The older keys for paste and copy, which egui itself knows on Windows only. The event says
        // what was held at the press: a quick one is over, Shift and all, before this frame.
        if cfg!(not(target_os = "windows")) && ctx.text_edit_focused() {
            let held = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key: egui::Key::Insert, pressed: true, modifiers, .. } => Some(*modifiers),
                    _ => None,
                })
            });
            if held.is_some_and(|m| m.shift_only()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            } else if held.is_some_and(|m| m.command_only()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestCopy);
            }
        }
        if self.dialogs.is_open() {
            return;
        }
        // Only a text field takes the keys: undo must work right after moving a slider.
        let typing = ctx.text_edit_focused();
        // Escape closes a menu or what NeoAgent shows first, and lets go of the block after that.
        let over = egui::Popup::is_any_open(ctx) || self.panels.agent.takes_escape();
        let mut fired = Vec::new();
        // egui matches a shortcut without Shift to a press with Shift too, so the longer
        // combinations (Ctrl+Shift+S) must be tried before the shorter ones (Ctrl+S).
        let mut order = Action::ALL;
        order.sort_by_key(|a| std::cmp::Reverse(a.info().shortcut.map_or(0, |s| u8::from(s.modifiers.shift) + u8::from(s.modifiers.alt))));
        ctx.input_mut(|i| {
            for a in order {
                // While typing, some keys belong to the text field.
                if typing && a.yields_to_typing() || over && a == Action::Deselect {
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
            if !typing && i.key_pressed(egui::Key::Backspace) {
                fired.push(Action::Delete);
            }
        });
        for a in fired {
            self.act(ctx, a);
        }
    }

    fn dock(&mut self, ui: &mut egui::Ui, out: &mut Vec<Intent>) {
        let style = dock_style(ui);
        let busy = self.render.is_busy();
        let view = view!(self);
        let touring = self.tour.is_some();
        self.spilled.clear();
        let (live, spots, spilled) = (self.prefs.live_hover, &mut self.spots, &mut self.spilled);
        let mut tabs = Tabs { view, panels: &mut self.panels, busy, live, touring, spots, spilled, out };
        tabs.spots.retain(|s, _| !matches!(s, tour::Spot::Pane(_)));
        // The dock adds this line to a tab's menu by itself, as "Eject".
        tr("Float Over the Other Views").clone_into(&mut self.layout.translations.tab_context_menu.eject_button);
        egui_dock::DockArea::new(&mut self.layout)
            .style(style)
            .show_close_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_leaf_collapse_buttons(false)
            .show_add_buttons(true)
            .show_add_popup(true)
            .show_inside(ui, &mut tabs);
        name_dividers(ui, &self.layout);
    }
}

/// Names the dividers between views for screen readers, which the dock leaves out.
fn name_dividers(ui: &egui::Ui, layout: &Layout) {
    let middle = |n: &egui_dock::Node<Pane>| match n {
        egui_dock::Node::Horizontal(s) => Some(egui::pos2(s.rect.left() + s.rect.width() * s.fraction, s.rect.center().y)),
        egui_dock::Node::Vertical(s) => Some(egui::pos2(s.rect.center().x, s.rect.top() + s.rect.height() * s.fraction)),
        _ => None,
    };
    let middles: Vec<egui::Pos2> = layout.main_surface().iter().filter_map(middle).collect();
    let ids: Vec<egui::Id> = ui.ctx().viewport(|v| {
        let of_layer = v.this_pass.widgets.get_layer(ui.layer_id());
        let is_divider =
            |w: &&egui::WidgetRect| w.rect.width().min(w.rect.height()) < 10.0 && middles.iter().any(|m| m.distance(w.rect.center()) < 2.0);
        of_layer.filter(is_divider).map(|w| w.id).collect()
    });
    for id in ids {
        ui.ctx().accesskit_node_builder(id, |n| n.set_label(tr("Drag to make a view larger or smaller")));
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.refresh();
        self.poll_subject(&ctx);
        self.poll(&ctx);
        self.poll_agent(&ctx);
        let mut out: Vec<Intent> = Vec::new();
        let t = tokens();
        let bar = |m| egui::Frame::new().fill(t.chrome).inner_margin(m);
        egui::Panel::top("menu").frame(bar(egui::Margin::symmetric(8, 4))).show(ui, |ui| self.top_bar(ui, &mut out));
        egui::Panel::bottom("status").frame(bar(egui::Margin::symmetric(8, 2))).show(ui, |ui| self.status_bar(ui, &mut out));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.dock)).show(ui, |ui| self.dock(ui, &mut out));
        self.agent_windows(&ctx, &mut out);
        self.show_dialogs(&ctx, &mut out);
        self.tour(&ctx);
        self.file_drops(&ctx);

        // What is pointed at lasts only as long as it is pointed at.
        self.peek = None;
        let mut pointing = false;
        for i in out {
            pointing |= matches!(i, Intent::PointAt(_));
            self.apply(&ctx, i);
        }
        self.poll_picking(&ctx, frame);
        if self.spent.is_some() {
            match &self.peek {
                Some(Peek::Item(id) | Peek::Adding(id)) if self.spent.as_ref() == Some(id) => self.peek = None,
                _ => self.spent = None,
            }
        }
        if !pointing {
            self.pointed.clear();
            self.pointed_key = None;
        }
        self.notices(&ctx);
        self.autosave(&ctx, false);
        self.update_title(&ctx);
        self.screenshot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.autosave_now();
    }
}

/// A sentence for people from a message in lower case.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Draws the views for the dock.
struct Tabs<'a, 'b> {
    view: View<'a>,
    panels: &'a mut Panels,
    busy: bool,
    live: bool,
    /// The tour is on: its card is the one thing that explains.
    touring: bool,
    /// Where each view is drawn, for the tour.
    spots: &'a mut tour::Spots,
    /// Views with something wider than they are.
    spilled: &'a mut BTreeSet<Pane>,
    out: &'b mut Vec<Intent>,
}

impl egui_dock::TabViewer for Tabs<'_, '_> {
    type Tab = Pane;

    fn title(&mut self, tab: &mut Pane) -> egui::WidgetText {
        tr(tab.label()).into()
    }

    fn id(&mut self, tab: &mut Pane) -> egui::Id {
        egui::Id::unique(("pane", *tab))
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Pane) {
        let t = tokens();
        let margin = match tab {
            Pane::Picture | Pane::Watch => 0,
            _ => 8,
        };
        let mut place = ui.max_rect();
        place.min.y -= TAB_BAR;
        self.spots.insert(tour::Spot::Pane(*tab), place);
        let out = &mut *self.out;
        let drawn = egui::Frame::new().inner_margin(egui::Margin::same(margin)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            ui.visuals_mut().override_text_color = Some(t.text);
            let view = &self.view;
            let from = out.len();
            match tab {
                Pane::Library => panels::library::show(ui, &mut self.panels.library, view, out),
                Pane::Picture => {
                    self.panels.picture.covered = self.touring || self.panels.agent.covers();
                    panels::picture::show(ui, &mut self.panels.picture, view, self.busy, out);
                    if let Some((area, img)) = self.panels.picture.shown {
                        neo::stage::show(ui, &mut self.panels.agent, area, img, out);
                    }
                }
                Pane::Agent => neo::pane::show(ui, &mut self.panels.agent, view, out),
                Pane::Controls => panels::controls::show(ui, &mut self.panels.controls, view, out),
                Pane::Inspector => panels::inspector::show(ui, view, out),
                Pane::Steps => panels::steps::show(ui, &mut self.panels.steps, view, out),
                Pane::Blocks => panels::blocks::show(ui, &mut self.panels.blocks, view, out),
                Pane::Nodes => panels::nodes::show(ui, &mut self.panels.nodes, view, out),
                Pane::Timeline => panels::timeline::show(ui, &mut self.panels.timeline, view, out),
                Pane::Map => panels::map::show(ui, &mut self.panels.map, view, out),
                Pane::Explore => panels::explore::show(ui, &mut self.panels.explore, view, out),
                Pane::Blend => panels::blend::show(ui, &mut self.panels.blend, view, out),
                Pane::Watch => panels::watch::show(ui, &mut self.panels.watch, view, out),
            }
            if !self.live {
                let mut i = from;
                while i < out.len() {
                    let try_on = matches!(out[i], Intent::Peek(Peek::Item(_) | Peek::Adding(_) | Peek::Look(_)));
                    if try_on { drop(out.remove(i)) } else { i += 1 }
                }
            }
        });
        if drawn.response.rect.right() > place.right() + 1.0 {
            self.spilled.insert(*tab);
        }
    }

    fn on_tab_button(&mut self, tab: &mut Pane, response: &egui::Response) {
        response.clone().on_hover_text(tr(tab.explain()));
    }

    /// The plus at the end of a row of tabs: every view, to bring it here.
    fn add_popup(&mut self, ui: &mut egui::Ui, path: egui_dock::NodePath) {
        ui.set_min_width(230.0);
        widgets::menu_note(ui, tr("Bring a view here"));
        for p in Pane::ALL {
            if widgets::menu_line(ui, None, tr(p.label()), "", true).on_hover_text(tr(p.explain())).clicked() {
                self.out.push(Intent::DockPane(p, path));
                ui.close();
            }
        }
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, tab: &mut Pane, _path: egui_dock::NodePath) {
        widgets::menu_room(ui);
        widgets::menu_note(ui, tr("Drag a tab to move its view"));
        if ui.button(trf("Close {view}", &[("view", tr(tab.label()))])).clicked() {
            self.out.push(Intent::HidePane(*tab));
            ui.close();
        }
        if ui.button(tr(Action::ResetWorkspace.info().label)).clicked() {
            self.out.push(Intent::Act(Action::ResetWorkspace));
            ui.close();
        }
    }

    fn scroll_bars(&self, _tab: &Pane) -> [bool; 2] {
        [false, false]
    }
}

/// The height of a row of tabs.
const TAB_BAR: f32 = 28.0;

/// The dock in the studio's own look: flat panels, quiet tabs, a wide enough gap to grab.
fn dock_style(ui: &egui::Ui) -> egui_dock::Style {
    let t = tokens();
    let mut s = egui_dock::Style::from_egui(ui.style());
    let square = egui::CornerRadius::ZERO;
    s.dock_area_padding = None;
    s.main_surface_border_stroke = egui::Stroke::NONE;
    s.separator.width = 4.0;
    s.separator.color_idle = t.dock;
    s.separator.color_hovered = theme::fade(t.accent, 0.7);
    s.separator.color_dragged = t.accent;
    s.tab_bar.bg_fill = t.tab_strip;
    s.tab_bar.height = TAB_BAR;
    s.tab_bar.hline_color = t.tab_strip;
    s.tab_bar.corner_radius = square;
    s.tab.spacing = 0.0;
    s.tab.hline_below_active_tab_name = false;
    s.tab.minimum_width = Some(64.0);
    s.tab.tab_body.inner_margin = egui::Margin::ZERO;
    s.tab.tab_body.stroke = egui::Stroke::NONE;
    s.tab.tab_body.corner_radius = square;
    s.tab.tab_body.bg_fill = t.chrome;
    for (part, fill, ink) in [
        (&mut s.tab.active, t.chrome, t.text),
        (&mut s.tab.focused, t.chrome, t.text),
        (&mut s.tab.active_with_kb_focus, t.chrome, t.text),
        (&mut s.tab.inactive, t.tab_strip, t.text_dim),
        (&mut s.tab.inactive_with_kb_focus, t.tab_strip, t.text_dim),
        (&mut s.tab.hovered, t.hover, t.text),
    ] {
        part.bg_fill = fill;
        part.text_color = ink;
        part.outline_color = egui::Color32::TRANSPARENT;
        part.corner_radius = square;
    }
    s.buttons.close_tab_color = t.text_faint;
    s.buttons.close_tab_active_color = t.text;
    s.buttons.close_tab_bg_fill = t.hover;
    s.overlay.selection_color = theme::fade(t.accent, 0.35);
    s
}
