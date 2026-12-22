//! The studio's views. Each one draws from a read-only [`View`] of the document and reports what
//! the person did as [`Intent`]s; the app carries them out after the frame is drawn. Views never
//! change the look or the library themselves: every change is a [`neodag::Command`].

pub mod blend;
pub mod blocks;
pub mod controls;
pub mod explore;
pub mod face;
pub mod inspector;
pub mod library;
pub mod map;
pub mod nodes;
pub mod picture;
pub mod placing;
pub mod steps;
pub mod subject;
pub mod timeline;
pub mod watch;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use eframe::egui::{self, Color32, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use neodag::project::{self, LOOK, LOOSE, Place};
use neodag::{Category, Command, EdgeId, Graph, Mode, Node, NodeId, ParamSpec};

use crate::actions::Action;
use crate::agent::{self, art};
use crate::doc::{Document, block_title, same_node};
use crate::history::VersionId;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::shelves::Sort;
use crate::theme;
use crate::widgets;
use crate::workspace::Pane;

/// The place of a block: the path ids from the look down to it.
pub type Path = Vec<EdgeId>;

/// The stock library, read once.
pub fn stock() -> &'static Graph {
    static STOCK: std::sync::OnceLock<Graph> = std::sync::OnceLock::new();
    STOCK.get_or_init(|| {
        neodag::stock::graph().unwrap_or_else(|e| {
            eprintln!("neoset: the stock NeoDAG did not load ({e}); starting with the basic effects only");
            Graph::new()
        })
    })
}

/// What is being dragged.
#[derive(Clone, Debug, PartialEq)]
pub enum Dragged {
    /// Something from the library.
    Item(NodeId),
    /// A block of the look.
    Block(Path),
}

/// What a small picture shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ThumbKey {
    /// A library item on the person's picture.
    Item(NodeId),
    /// The same, larger.
    Big(NodeId),
    /// The picture as a block leaves it.
    Block(Path),
    Version(VersionId),
    /// Any other graph, under a number that changes when it does (see [`want_picture`]).
    Own(u64),
}

pub type Thumbs = HashMap<ThumbKey, egui::TextureHandle>;

/// Something shown on the picture only while it is pointed at.
#[derive(Clone, Debug, PartialEq)]
pub enum Peek {
    /// The picture without any look.
    Original,
    /// A library item on its own.
    Item(NodeId),
    /// The look with a library item added to it, as a click would.
    Adding(NodeId),
    Version(VersionId),
    /// The look without this block.
    Without(Path),
    /// What this block changes, lit up.
    Lit(Path),
    /// A look of a view's own.
    Look(Sketch),
}

/// A look that is not (yet) the person's: one that Explore or Blend offers.
#[derive(Clone, Debug)]
pub struct Sketch {
    /// Tells it apart from others (see [`picture_key`]).
    pub key: u64,
    pub look: Arc<Graph>,
    pub name: String,
}

impl PartialEq for Sketch {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.name == other.name
    }
}

/// How much of the look the picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Whole,
    /// Up to and including the selected block.
    UpTo,
    /// The selected block alone.
    Only,
}

/// What the look is compared with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Against {
    /// The untouched picture.
    #[default]
    Original,
    Version(VersionId),
}

/// A dialog to open.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Save the look (empty path) or a block as a preset.
    Save(Path),
    /// Choose something to add to `parent` at `index`; `pos` places it on the canvas.
    Add { parent: NodeId, index: Option<usize>, pos: Option<[f32; 2]> },
    /// Choose something to put in a block's place.
    Replace(Path),
    /// Choose a setting to make a control of.
    Control,
    /// Name a version.
    Version(VersionId),
    /// Delete a preset of the person's own.
    Delete(NodeId),
    /// How the picture's subject is found.
    Subject,
}

/// What a person did, for the app to carry out.
#[derive(Clone, Debug)]
pub enum Intent {
    /// Run a command; commands with the same `merge` key in quick succession are one step.
    Run {
        cmd: Command,
        merge: Option<String>,
    },
    /// Run commands as one step.
    Group {
        label: String,
        cmds: Vec<Command>,
        merge: Option<String>,
    },
    /// Select one block (an empty path: the look itself).
    Select(Path),
    /// Add a block to the selection, or take it out.
    SelectMore(Path),
    /// Show a library item in the Inspector, or one of its parts.
    Item(NodeId, Option<EdgeId>),
    /// Back from the library item to the look.
    CloseItem,
    Act(Action),
    /// Something came into view that has no up-to-date picture.
    WantThumb(ThumbKey),
    /// The same for a graph that is neither in the library nor the look.
    WantPicture {
        key: u64,
        graph: Arc<Graph>,
        node: NodeId,
    },
    Peek(Peek),
    /// The pointer is on this control: mark what it moves.
    PointAt(String),
    /// Keep a block's changes lit up (or stop, when they are).
    KeepLit(Path),
    Stage(Stage),
    Against(Against),
    Go(VersionId),
    Star(VersionId),
    ForgetVersion(VersionId),
    ShowPane(Pane),
    HidePane(Pane),
    /// Bring a view into the tabs at this place.
    DockPane(Pane, egui_dock::NodePath),
    /// Make these nodes the look, as one step on the timeline.
    Adopt {
        nodes: Vec<Node>,
        title: String,
        why: String,
    },
    /// Open a library item as the look.
    Open(NodeId),
    /// Add a library item to the look, after the selected block.
    Use(NodeId),
    /// Mix the look with a preset, in the Blend view.
    Blend(NodeId),
    Favourite(NodeId),
    ShowOnMap(NodeId),
    /// Show a control of the look in the Controls view.
    ShowControl(String),
    Ask(Ask),
    /// Something for NeoAgent.
    Agent(agent::Act),
    /// Something about the picture's subject.
    Subject(subject::Do),
    /// Something could not be done; tell the person why.
    Explain(String),
}

/// Runs a value change of a block, merging a drag into one step.
pub fn set_value(path: &[EdgeId], setting: Option<&str>, value: Option<neodag::Value>) -> Intent {
    Intent::Run {
        merge: value.is_some().then(|| format!("value:{path:?}:{setting:?}")),
        cmd: Command::BlockValue { path: path.to_vec(), setting: setting.map(str::to_owned), value },
    }
}

/// Changes how a block is used: only the given parts.
pub fn set_block(path: &[EdgeId], edit: BlockEdit) -> Intent {
    let BlockEdit { name, blend, mask, enabled, mode } = edit;
    Intent::Run { cmd: Command::BlockSet { path: path.to_vec(), name, blend, mask, enabled, mode }, merge: None }
}

#[derive(Clone, Debug, Default)]
pub struct BlockEdit {
    pub name: Option<String>,
    pub blend: Option<neodag::BlendMode>,
    pub mask: Option<Option<neodag::Mask>>,
    pub enabled: Option<bool>,
    pub mode: Option<Mode>,
}

/// The family of effect a block says it belongs to: what it is for, not what it has most of.
fn family(n: &Node) -> Option<Category> {
    match n.family.as_str() {
        "Grade" => Some(Category::Color),
        "Signal" => Some(Category::Glitch),
        f => Category::ALL.into_iter().find(|c| !n.is_genesis() && c.label() == f),
    }
}

/// Facts about a graph that several views need, recomputed when it changes.
#[derive(Debug, Default)]
pub struct Facts {
    pub levels: BTreeMap<NodeId, u32>,
    pub category: BTreeMap<NodeId, Option<Category>>,
    /// Who uses each node, through which path.
    pub users: BTreeMap<NodeId, Vec<(NodeId, EdgeId)>>,
    /// Identity of what each node does (changes when it or anything below it changes).
    pub hashes: BTreeMap<String, u64>,
    /// The nodes that work on the picture's subject.
    pub subject: BTreeSet<NodeId>,
}

impl Facts {
    pub fn of(g: &Graph) -> Self {
        let mut category = BTreeMap::new();
        let mut users: BTreeMap<NodeId, Vec<(NodeId, EdgeId)>> = BTreeMap::new();
        for n in g.nodes() {
            category.insert(n.id.clone(), family(n).or_else(|| g.category_of(&n.id)));
            for e in n.inputs() {
                users.entry(e.source.clone()).or_default().push((n.id.clone(), e.id));
            }
        }
        let subject = g.nodes().filter(|n| g.needs_subject(&n.id)).map(|n| n.id.clone()).collect();
        Self { levels: g.levels(), category, users, hashes: neofx::render::structure_hashes(g), subject }
    }

    pub fn level(&self, id: &str) -> u32 {
        self.levels.get(id).copied().unwrap_or(0)
    }

    pub fn color(&self, id: &str) -> Color32 {
        theme::category_color(self.category.get(id).copied().flatten())
    }

    pub fn users_of(&self, id: &str) -> &[(NodeId, EdgeId)] {
        self.users.get(id).map_or(&[], Vec::as_slice)
    }
}

/// What is selected: one block (or several, to group them), and the library item in the
/// Inspector, if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// The selected block; empty for the look itself.
    pub path: Path,
    /// More blocks, chosen with Ctrl or Shift.
    pub more: BTreeSet<Path>,
    pub item: Option<NodeId>,
    /// One of the item's parts.
    pub item_edge: Option<EdgeId>,
}

impl Selection {
    pub fn has(&self, path: &[EdgeId]) -> bool {
        !path.is_empty() && (self.path == path || self.more.contains(path))
    }

    /// Every selected block.
    pub fn all(&self) -> Vec<Path> {
        let mut v: Vec<Path> = self.more.iter().cloned().collect();
        if !self.path.is_empty() && !v.contains(&self.path) {
            v.insert(0, self.path.clone());
        }
        v
    }
}

/// What the views read.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub doc: &'a Document,
    /// The person's picture, untouched.
    pub photo: &'a Arc<neofx::Image>,
    /// What is known about its subject.
    pub subject: &'a subject::Subject,
    pub library: &'a Facts,
    pub look: &'a Facts,
    pub sel: &'a Selection,
    pub thumbs: &'a Thumbs,
    /// How much of the look rests on each block (0 to 1), once measured.
    pub impact: &'a HashMap<Path, f32>,
    pub favourites: &'a BTreeSet<String>,
    /// The blocks the control being pointed at moves.
    pub pointed: &'a BTreeSet<Path>,
    /// The controls as they were when the look was opened.
    pub originals: &'a [ParamSpec],
    /// The block whose changes stay lit up.
    pub lit: Option<&'a [EdgeId]>,
    pub stage: Stage,
}

impl std::fmt::Debug for View<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("View").field("selection", &self.sel).finish_non_exhaustive()
    }
}

impl<'a> View<'a> {
    pub fn graph(&self) -> &'a Graph {
        self.doc.graph()
    }

    pub fn place(&self, path: &[EdgeId]) -> Option<Place<'a>> {
        project::locate(self.graph(), path)
    }

    pub fn node(&self, id: &str) -> Option<&'a Node> {
        self.graph().node(id)
    }

    /// The node at `path`: the look for an empty one.
    pub fn node_at(&self, path: &[EdgeId]) -> Option<&'a Node> {
        project::node_at(self.graph(), path)
    }

    pub fn title(&self, path: &[EdgeId]) -> String {
        block_title(self.graph(), path)
    }

    pub fn facts(&self, id: &str) -> &'a Facts {
        if project::is_project(id) { self.look } else { self.library }
    }

    pub fn color(&self, id: &str) -> Color32 {
        self.facts(id).color(id)
    }

    /// Whether a block shows as one thing with nothing inside to open.
    pub fn is_single(&self, n: &Node) -> bool {
        project::is_single(self.graph(), n)
    }

    /// The blocks shown inside a group (none for a single effect).
    pub fn inside(&self, n: &'a Node) -> &'a [neodag::Edge] {
        if self.is_single(n) { &[] } else { n.inputs() }
    }

    /// Whether the look works on the picture's subject.
    pub fn needs_subject(&self) -> bool {
        self.look.subject.contains(project::OUT)
    }

    /// The identity of the picture as the look sees it: another subject is another picture only to
    /// a look that works on it.
    pub fn photo_id(&self) -> u64 {
        if self.needs_subject() { self.photo.fp } else { self.photo.pixels() }
    }

    /// Whether the look works on a subject that is still being looked for: worth waiting for.
    pub fn awaits_subject(&self) -> bool {
        self.needs_subject() && self.subject.known == subject::Known::Looking
    }

    pub fn thumb(&self, key: &ThumbKey) -> Option<&'a egui::TextureHandle> {
        self.thumbs.get(key)
    }
}

/// What a library item is called, by its kind.
pub fn sort_of(view: &View<'_>, id: &str) -> Sort {
    view.node(id).map_or(Sort::Basic, |n| Sort::of(n, view.library.level(id)))
}

/// The word for a block of the look: "Group" or the kind of effect it is.
pub fn block_kind(view: &View<'_>, n: &Node) -> String {
    if view.is_single(n) {
        view.facts(&n.id).category.get(&n.id).copied().flatten().map_or_else(|| tr("Effect").to_owned(), |c| tr(c.label()).to_owned())
    } else {
        match n.inputs().len() {
            0 => tr("Empty group").to_owned(),
            1 => tr("Group of 1").to_owned(),
            k => trf("Group of {n}", &[("n", &k.to_string())]),
        }
    }
}

/// An option of a choice setting, for people ("soft_light" → "Soft light").
pub fn choice_label(o: &str) -> String {
    let words = o.replace(['_', '-'], " ");
    let mut c = words.chars();
    let label = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    tr(&label).to_owned()
}

/// Asks for a small picture and returns the one there is.
pub fn want_thumb<'a>(view: &View<'a>, key: ThumbKey, out: &mut Vec<Intent>) -> Option<&'a egui::TextureHandle> {
    let tex = view.thumb(&key);
    out.push(Intent::WantThumb(key));
    tex
}

/// The small picture of any graph: `node` of `graph`, on the person's picture. Ask for it in
/// every frame that shows it. `key` tells such pictures apart and must change when the graph
/// does; [`picture_key`] makes one.
pub fn want_picture<'a>(
    view: &View<'a>,
    key: u64,
    graph: &Arc<Graph>,
    node: &str,
    out: &mut Vec<Intent>,
) -> Option<&'a egui::TextureHandle> {
    out.push(Intent::WantPicture { key, graph: Arc::clone(graph), node: node.to_owned() });
    view.thumb(&ThumbKey::Own(key))
}

/// A number for what `node` of `graph` does to a picture.
pub fn picture_key(graph: &Graph, node: &str) -> u64 {
    neofx::render::structure_hashes_of(graph, node).get(node).copied().unwrap_or(0)
}

// ------------------------------------------------------------------------------------------------
// Drag and drop

/// Puts what was dropped into the group `parent`, before its block number `gap`.
pub fn drop_into(view: &View<'_>, what: &Dragged, parent: &str, gap: usize, pos: Option<[f32; 2]>) -> Option<Intent> {
    let g = view.graph();
    let gap = gap.min(g.node(parent)?.inputs().len());
    match what {
        Dragged::Item(id) => Some(Intent::Run {
            cmd: Command::BlockAdd { source: id.clone(), parent: parent.to_owned(), index: Some(gap), pos },
            merge: None,
        }),
        Dragged::Block(path) => {
            let (from, edge) = project::edge_at(g, path).filter(|_| !path.is_empty())?;
            let source = &g.edge(&from, edge)?.source;
            if source == parent || g.depends_on(source, parent) {
                return Some(Intent::Explain(tr("A block cannot go inside itself").to_owned()));
            }
            let mut index = gap;
            if from == parent {
                let at = g.node(parent)?.inputs().iter().position(|e| e.id == edge)?;
                // Taking it out first moves everything after it up by one.
                if gap > at {
                    index -= 1;
                }
                if index == at {
                    return None;
                }
            }
            let cmd = Command::BlockMove { parent: from, edge, to: parent.to_owned(), index: Some(index) };
            Some(Intent::Run { cmd, merge: None })
        }
    }
}

/// Whether something is being dragged that could become a block.
pub fn is_dragging(ui: &Ui) -> bool {
    egui::DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx())
}

// ------------------------------------------------------------------------------------------------
// The tools every block carries

/// The eye, the light and the strength bar of a block, at the right end of `rect`. Returns where
/// they start, so names can stop there.
///
/// Pointing at the eye hides the block from the picture; clicking it switches the block off and
/// on. Pointing at the light shows which parts of the picture the block changes; clicking it
/// keeps them lit. Both stay faint until the block is pointed at (`awake`), except the eye of a
/// block that is off.
pub fn block_tools(ui: &Ui, view: &View<'_>, path: &[EdgeId], rect: Rect, awake: bool, bar: f32, out: &mut Vec<Intent>) -> f32 {
    let Some(p) = view.place(path) else { return rect.right() };
    let id = ui.scope_id().with(("block-tools", path));
    let side = 20.0f32.min(rect.height());
    let mut x = rect.right() - side;
    let y = rect.center().y;
    let on = p.edge.enabled;
    let name = view.title(path);
    let eye = Rect::from_center_size(pos2(x + side / 2.0, y), Vec2::splat(side));
    let tip = if on {
        trf("Point: the picture without {name}. Click: switch it off", &[("name", &name)])
    } else {
        trf("{name} is off. Click: switch it on", &[("name", &name)])
    };
    let weight = |full: bool| if full { Weight::Normal } else { Weight::Faint };
    let r = icons::button_at(ui, id.with("eye"), if on { Icon::Eye } else { Icon::EyeOff }, eye, &tip, weight(awake || !on));
    // After a click the picture shows what the click did, until the pointer has left the eye:
    // hiding a block that was just switched on would look as if the click had failed.
    let done = id.with("eye-clicked");
    if r.clicked() {
        out.push(set_block(path, BlockEdit { enabled: Some(!on), ..BlockEdit::default() }));
        ui.data_mut(|d| d.insert_temp(done, true));
    } else if !r.hovered() {
        ui.data_mut(|d| d.remove::<bool>(done));
    } else if on && ui.data(|d| d.get_temp::<bool>(done)).is_none() {
        out.push(Intent::Peek(Peek::Without(path.to_vec())));
    }
    x -= side;
    let lit = view.lit == Some(path);
    let light = Rect::from_center_size(pos2(x + side / 2.0, y), Vec2::splat(side));
    let tip = trf("Point: light up what {name} changes. Click: keep it lit", &[("name", &name)]);
    let r = icons::button_at(ui, id.with("light"), Icon::Light, light, &tip, if lit { Weight::On } else { weight(awake) });
    if r.hovered() && on {
        out.push(Intent::Peek(Peek::Lit(path.to_vec())));
    }
    if r.clicked() {
        out.push(Intent::KeepLit(path.to_vec()));
    }
    if awake {
        // NeoAgent's star, while the block is pointed at or selected.
        x -= side;
        let spark = Rect::from_center_size(pos2(x + side / 2.0, y), Vec2::splat(side));
        let tip = trf("Ask NeoAgent about {name}: softer, bolder, three alternatives", &[("name", &name)]);
        let r = ui.interact(spark, id.with("agent"), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
        art::star(ui, spark.center(), if r.hovered() { side * 0.40 } else { side * 0.34 }, false);
        if r.on_hover_text(&tip).clicked() {
            out.push(Intent::Agent(agent::Act::Block(path.to_vec(), spark.right_top())));
        }
    }
    if bar > 0.0 {
        x -= bar + 6.0;
        let r = Rect::from_min_size(pos2(x, y - 2.0), vec2(bar, 4.0));
        strength_bar(ui, view, path, r, id.with("bar"));
    }
    x - 4.0
}

/// The strength bar: how much of the picture the block changes.
pub fn strength_bar(ui: &Ui, view: &View<'_>, path: &[EdgeId], r: Rect, id: egui::Id) {
    let on = view.place(path).is_some_and(|p| p.edge.enabled);
    let impact = view.impact.get(path).copied();
    widgets::impact_bar(ui, r, impact, on);
    let tip = match impact {
        _ if !on => tr("Switched off: it changes nothing").to_owned(),
        Some(k) => trf("How much this block matters: without it, {n}% of the look would change", &[("n", &format!("{:.0}", k * 100.0))]),
        None => tr("Measuring how much it changes the picture…").to_owned(),
    };
    ui.interact(r.expand2(vec2(2.0, 6.0)), id, Sense::hover()).on_hover_text(tip);
}

/// What a click on a block does, with Ctrl or Shift adding to the selection.
pub fn click_block(ui: &Ui, resp: &Response, path: &[EdgeId], out: &mut Vec<Intent>) {
    if resp.clicked() {
        let more = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        out.push(if more { Intent::SelectMore(path.to_vec()) } else { Intent::Select(path.to_vec()) });
    }
    if resp.secondary_clicked() {
        out.push(Intent::Select(path.to_vec()));
    }
}

/// Everything that can be done with a block, for its right-click and "more" menus.
pub fn block_menu(ui: &mut Ui, view: &View<'_>, path: &[EdgeId], out: &mut Vec<Intent>) {
    let Some(p) = view.place(path) else { return };
    let single = view.is_single(p.node);
    let act = |ui: &mut Ui, icon: Icon, a: Action, out: &mut Vec<Intent>| {
        let k = a.info().shortcut.map(|s| ui.ctx().format_shortcut(&s)).unwrap_or_default();
        if widgets::menu_line(ui, Some(icon), tr(a.info().label), &k, true).on_hover_text(tr(a.info().help)).clicked() {
            out.push(Intent::Act(a));
            ui.close();
        }
    };
    let at = ui.max_rect().left_top();
    if widgets::menu_line(ui, Some(Icon::Spark), tr("Ask NeoAgent…"), "", true)
        .on_hover_text(tr("Softer, bolder, three alternatives, or say it in your own words"))
        .clicked()
    {
        out.push(Intent::Agent(agent::Act::Block(path.to_vec(), at)));
        ui.close();
    }
    ui.separator();
    act(ui, if p.edge.enabled { Icon::EyeOff } else { Icon::Eye }, Action::ToggleBlock, out);
    act(ui, Icon::Copy, Action::Duplicate, out);
    if widgets::menu_line(ui, Some(Icon::Compare), tr("Swap for…"), "", true).on_hover_text(tr("Put something else in its place")).clicked()
    {
        out.push(Intent::Ask(Ask::Replace(path.to_vec())));
        ui.close();
    }
    ui.separator();
    act(ui, Icon::Parallel, Action::Group, out);
    if !single {
        act(ui, Icon::Sequence, Action::Ungroup, out);
    }
    let loose = project::root_of(view.graph(), path) == LOOSE;
    if path.len() == 1 && loose {
        if widgets::menu_line(ui, Some(Icon::Link), tr("Connect to the look"), "", true).clicked() {
            let gap = view.node(LOOK).map_or(0, |n| n.inputs().len());
            out.extend(drop_into(view, &Dragged::Block(path.to_vec()), LOOK, gap, None));
            ui.close();
        }
    } else if widgets::menu_line(ui, Some(Icon::Minus), tr("Put aside"), "", true)
        .on_hover_text(tr("Disconnect it, but keep it on the canvas"))
        .clicked()
    {
        out.extend(drop_into(view, &Dragged::Block(path.to_vec()), LOOSE, usize::MAX, None));
        ui.close();
    }
    let shared = !p.node.is_genesis() && view.look.users_of(&p.node.id).len() > 1;
    if shared
        && widgets::menu_line(ui, Some(Icon::Link), tr("Make this its own copy"), "", true)
            .on_hover_text(tr("It is used in several places: a change inside it shows in all of them"))
            .clicked()
    {
        out.push(Intent::Run { cmd: Command::BlockUnlink { parent: p.parent.id.clone(), edge: p.edge.id }, merge: None });
        ui.close();
    }
    ui.separator();
    if widgets::menu_line(ui, Some(Icon::Save), tr("Save as my own block…"), "", true)
        .on_hover_text(tr("Keep it in the library to use in other looks"))
        .clicked()
    {
        out.push(Intent::Ask(Ask::Save(path.to_vec())));
        ui.close();
    }
    act(ui, Icon::Reset, Action::ResetBlock, out);
    act(ui, Icon::Trash, Action::Delete, out);
}

/// Everything that can be done with a library item, for its right-click menu.
pub fn item_menu(ui: &mut Ui, view: &View<'_>, id: &str, out: &mut Vec<Intent>) {
    let Some(n) = view.node(id) else { return };
    let mut line = |ui: &mut Ui, icon: Icon, text: &str, tip: &str, intent: Intent| {
        let r = widgets::menu_line(ui, Some(icon), tr(text), "", true);
        let r = if tip.is_empty() { r } else { r.on_hover_text(tr(tip)) };
        if r.clicked() {
            out.push(intent);
            ui.close();
        }
    };
    line(ui, Icon::Picture, "Open as my look", "Start from this: you work on your own copy", Intent::Open(id.to_owned()));
    line(ui, Icon::Plus, "Add to my look", "Use it as a block of the look you are working on", Intent::Use(id.to_owned()));
    if sort_of(view, id) == crate::shelves::Sort::Preset && !view.doc.is_blank() {
        line(ui, Icon::Swap, "Blend with my look", "Mix the two, and drag to where they look best together", Intent::Blend(id.to_owned()));
    }
    ui.separator();
    let starred = view.favourites.contains(id);
    line(
        ui,
        if starred { Icon::StarFull } else { Icon::Star },
        if starred { "Remove from favorites" } else { "Add to favorites" },
        "",
        Intent::Favourite(id.to_owned()),
    );
    line(ui, Icon::Search, "Look inside", "See what it is made of, in the Inspector", Intent::Item(id.to_owned(), None));
    line(ui, Icon::Wires, "Show on the map", "See everything it uses and everything that uses it", Intent::ShowOnMap(id.to_owned()));
    if n.is_genesis() {
        return;
    }
    match stock().node(id) {
        None => {
            ui.separator();
            line(ui, Icon::Trash, "Delete…", "", Intent::Ask(Ask::Delete(id.to_owned())));
        }
        Some(original) if !same_node(Some(original), n) => {
            ui.separator();
            line(
                ui,
                Icon::Reset,
                "Put back as built in",
                "Undo your changes to this built-in item",
                Intent::Run { cmd: Command::NodeRestore { node: Box::new(original.clone()) }, merge: None },
            );
        }
        Some(_) => {}
    }
}

/// Shows which preset a node was made from ("from Cyber Neon"), when it was.
pub fn origin_line(view: &View<'_>, n: &Node) -> Option<String> {
    let base = n.based_on.as_deref().and_then(|b| project::public(view.graph(), b))?;
    Some(trf("from {name}", &[("name", tr(&base.name))]))
}
