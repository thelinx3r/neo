//! The studio's panels. Each one draws from a read-only [`View`] of the document and reports
//! what the person did as [`Intent`]s; the app applies them after the frame is drawn. Panels
//! never change the graph themselves: every change is a [`neodag::Command`].

pub mod agent;
pub mod graph;
pub mod inspector;
pub mod library;
pub mod preview;
pub mod stack;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use eframe::egui::{self, Color32, RichText, Sense, Ui, Vec2};
use neodag::{Binding, Category, Command, Curve, EdgeId, Graph, Link, NodeId, ParamKind, ParamSpec, Value};

use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::jobs::AgentAsk;
use crate::theme::{self, tokens};
use crate::widgets;

/// The stock library's version of a node (for Revert to Stock), read once.
pub fn stock_version(id: &str) -> Option<&'static neodag::Node> {
    static STOCK: std::sync::OnceLock<Option<Graph>> = std::sync::OnceLock::new();
    STOCK.get_or_init(|| neodag::stock::graph().ok()).as_ref()?.node(id)
}

/// The stock version of `node`, when `node` came from the stock library and has been changed
/// since (its paths, macros, mode or descriptive fields; not where it sits in the editor).
pub fn edited_stock(node: &neodag::Node) -> Option<&'static neodag::Node> {
    if node.origin != neodag::Origin::Stock || node.is_genesis() {
        return None;
    }
    let stock = stock_version(&node.id)?;
    let same = node.kind == stock.kind
        && node.name == stock.name
        && node.description == stock.description
        && node.tags == stock.tags
        && node.family == stock.family;
    (!same).then_some(stock)
}

/// The command that puts a node back as the stock library has it.
pub fn revert_to_stock(stock: &neodag::Node) -> Intent {
    Intent::Group {
        label: trf("Revert {name} to Stock", &[("name", &stock.name)]),
        cmds: vec![Command::NodeRestore { node: Box::new(stock.clone()) }],
    }
}

/// A node being dragged (from the library, a stack or the graph).
#[derive(Clone, Debug)]
pub struct DragNode(pub NodeId);

/// A path being dragged by its grip in the inspector, to reorder it.
#[derive(Clone, Debug)]
pub struct DragPath {
    pub parent: NodeId,
    pub edge: EdgeId,
}

/// The command that adds `source` as a path of `parent` (at `index`, or last), or why it cannot.
pub fn connect(view: &View<'_>, parent: &str, source: &str, index: Option<usize>) -> Result<Intent, String> {
    let (Some(p), Some(s)) = (view.graph.node(parent), view.graph.node(source)) else { return Err(tr("That node is gone").to_owned()) };
    if p.is_genesis() {
        return Err(trf("{name} is a genesis node: it has no paths", &[("name", &p.name)]));
    }
    if parent == source || view.graph.depends_on(source, parent) {
        return Err(trf("{a} already uses {b}: adding it would make a loop", &[("a", &s.name), ("b", &p.name)]));
    }
    Ok(Intent::Run {
        cmd: Command::PathConnect {
            parent: parent.to_owned(),
            source: source.to_owned(),
            index,
            values: Default::default(),
            opacity: None,
            blend: None,
        },
        merge: None,
    })
}

/// What a person did, for the app to carry out.
#[derive(Clone, Debug)]
pub enum Intent {
    /// Run a command; commands with the same `merge` key in quick succession are one undo step.
    Run {
        cmd: Command,
        merge: Option<String>,
    },
    /// Run commands as one undo step, then select the node the last one created (if any).
    Group {
        label: String,
        cmds: Vec<Command>,
    },
    Select(NodeId),
    /// Selects a path in the inspector (and its parent).
    SelectPath(NodeId, EdgeId),
    /// Adds a node to, or removes it from, the marked set (for blending).
    Mark(NodeId),
    /// Keeps previewing a node (or stops, with `None`).
    Pin(Option<NodeId>),
    Act(Action),
    /// A library row became visible and has no up-to-date thumbnail.
    WantThumb(NodeId),
    AgentAsk(AgentAsk),
    /// Chooses a reference picture for NeoAgent.
    AgentPickReference,
    AgentClearReference,
    /// Previews proposal `i` without adding it (or stops, with `None`).
    AgentPreview(Option<usize>),
    /// Adds proposal `i` to the NeoDAG.
    AgentAccept(usize),
    /// Something could not be done; tell the person why.
    Explain(String),
}

/// Facts about the graph that several panels need, recomputed when the graph changes.
#[derive(Debug, Default)]
pub struct Facts {
    pub levels: BTreeMap<NodeId, u32>,
    pub category: BTreeMap<NodeId, Option<Category>>,
    /// Who uses each node, through which path.
    pub users: BTreeMap<NodeId, Vec<(NodeId, EdgeId)>>,
    /// Identity of what each node does (changes when it or anything below it changes).
    pub hashes: BTreeMap<String, u64>,
}

impl Facts {
    pub fn of(g: &Graph) -> Self {
        let levels = g.levels();
        let mut category = BTreeMap::new();
        let mut users: BTreeMap<NodeId, Vec<(NodeId, EdgeId)>> = BTreeMap::new();
        for n in g.nodes() {
            category.insert(n.id.clone(), g.category_of(&n.id));
            for e in n.inputs() {
                users.entry(e.source.clone()).or_default().push((n.id.clone(), e.id));
            }
        }
        Self { levels, category, users, hashes: neofx::render::structure_hashes(g) }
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

/// Library thumbnails, by node.
pub type Thumbs = HashMap<NodeId, egui::TextureHandle>;

/// What panels read.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub graph: &'a Graph,
    pub facts: &'a Facts,
    pub selected: Option<&'a str>,
    pub selected_path: Option<EdgeId>,
    pub marked: &'a BTreeSet<NodeId>,
    pub pinned: Option<&'a str>,
    pub thumbs: &'a Thumbs,
}

impl std::fmt::Debug for View<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("View").field("selected", &self.selected).field("pinned", &self.pinned).finish_non_exhaustive()
    }
}

impl View<'_> {
    pub fn name_of<'b>(&'b self, id: &'b str) -> &'b str {
        self.graph.node(id).map_or(id, |n| n.name.as_str())
    }
}

/// A section title.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(tr(text).to_uppercase()).small().strong().color(tokens().text_dim));
}

/// A small coloured tag.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(10.5), color);
    let size = galley.size() + Vec2::new(10.0, 4.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 4.0, theme::fade(color, 0.16));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// What a settings row asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingChange {
    Set(Binding),
    /// Back to the setting's default.
    Reset,
}

/// One setting of a path (or of a macro's default): the right control for its kind, a reset
/// button when it differs from the default, and linking to one of the parent's macros.
///
/// `binding` is what the path carries (`None`: the default). `macros` are the parent's macros a
/// number can be linked to.
pub fn setting_row(
    ui: &mut Ui,
    spec: &ParamSpec,
    binding: Option<&Binding>,
    macros: &[ParamSpec],
    salt: impl std::hash::Hash + std::fmt::Debug,
) -> Option<SettingChange> {
    let id = ui.make_persistent_id(("setting", &spec.key, salt));
    let mut change = None;
    let label = ui.label(tr(&spec.name));
    if !spec.help.is_empty() {
        label.on_hover_text(tr(&spec.help));
    }
    match binding {
        Some(Binding::Link(link)) => {
            ui.horizontal(|ui| {
                let mut l = link.clone();
                let macro_name = macros.iter().find(|m| m.key == l.macro_key).map_or(l.macro_key.as_str(), |m| m.name.as_str());
                ui.label(RichText::new(format!("⇄ {}", tr(macro_name))).color(tokens().accent)).on_hover_text(tr(
                    "Follows a macro of this node: as the macro goes from its lowest to its highest value, this setting goes from the first number to the second",
                ));
                let (lo, hi) = spec.range().unwrap_or((0.0, 1.0));
                let speed = (hi - lo).abs() / 300.0;
                let a = ui.add(egui::DragValue::new(&mut l.from).speed(speed).range(lo..=hi).max_decimals(3));
                ui.label("→");
                let b = ui.add(egui::DragValue::new(&mut l.to).speed(speed).range(lo..=hi).max_decimals(3));
                let mut curve_changed = false;
                egui::ComboBox::from_id_salt(id.with("curve")).width(74.0).selected_text(tr(curve_label(l.curve))).show_ui(ui, |ui| {
                    for c in [Curve::Linear, Curve::Smooth, Curve::EaseIn, Curve::EaseOut] {
                        curve_changed |= ui.selectable_value(&mut l.curve, c, tr(curve_label(c))).changed();
                    }
                });
                if a.changed() || b.changed() || curve_changed {
                    change = Some(SettingChange::Set(Binding::Link(l.clone())));
                }
            });
            if ui.small_button("×").on_hover_text(tr("Unlink: keep a fixed value")).clicked() {
                let mid = Binding::num(link.from);
                change = Some(SettingChange::Set(mid));
            }
        }
        _ => {
            let current = match binding {
                Some(Binding::Const(v)) => spec.coerce(v).unwrap_or_else(|_| spec.default_value()),
                _ => spec.default_value(),
            };
            if let Some(v) = value_editor(ui, spec, &current, id) {
                change = Some(SettingChange::Set(Binding::Const(v)));
            }
            ui.horizontal(|ui| {
                let linkable: Vec<&ParamSpec> = macros.iter().filter(|m| m.is_linkable()).collect();
                if spec.is_linkable() && !linkable.is_empty() {
                    ui.menu_button(RichText::new("⇄").color(tokens().text_dim), |ui| {
                        ui.label(RichText::new(tr("Follow a macro")).strong());
                        for m in linkable {
                            if ui.button(tr(&m.name)).clicked() {
                                let x = current.as_f64().unwrap_or(0.0);
                                let (lo, hi) = spec.range().unwrap_or((0.0, 1.0));
                                let to = if (x - hi).abs() > (x - lo).abs() { hi } else { lo };
                                change = Some(SettingChange::Set(Binding::Link(Link {
                                    macro_key: m.key.clone(),
                                    from: x,
                                    to,
                                    curve: Curve::Linear,
                                })));
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr("Link to a macro of this node"));
                }
                if binding.is_some()
                    && current != spec.default_value()
                    && ui.small_button("↺").on_hover_text(tr("Back to the default")).clicked()
                {
                    change = Some(SettingChange::Reset);
                }
            });
        }
    }
    ui.end_row();
    change
}

/// The control for one value; returns the new value when the person changed it.
pub fn value_editor(ui: &mut Ui, spec: &ParamSpec, current: &Value, id: egui::Id) -> Option<Value> {
    value_editor_reset(ui, spec, current, id, Some(&spec.default_value()))
}

/// [`value_editor`] with the value a double-click on a slider puts back (none: no reset).
pub fn value_editor_reset(ui: &mut Ui, spec: &ParamSpec, current: &Value, id: egui::Id, reset: Option<&Value>) -> Option<Value> {
    let reset = reset.and_then(Value::as_f64);
    match &spec.kind {
        ParamKind::Number { min, max, unit, scale, .. } => {
            let mut x = current.as_f64().unwrap_or(*min);
            let n = widgets::NumberSpec {
                lo: *min,
                hi: *max,
                default: reset,
                log: *scale == neodag::Scale::Log,
                decimals: if (max - min) >= 50.0 { 1 } else { 3 },
                suffix: unit.suffix(),
                label: &spec.name,
            };
            widgets::number(ui, &mut x, n).then_some(Value::Num(x))
        }
        ParamKind::Int { min, max, unit, .. } => {
            let mut x = current.as_f64().unwrap_or(*min as f64).round();
            let n = widgets::NumberSpec {
                lo: *min as f64,
                hi: *max as f64,
                default: reset.map(f64::round),
                log: false,
                decimals: 0,
                suffix: unit.suffix(),
                label: &spec.name,
            };
            widgets::number(ui, &mut x, n).then_some(Value::Num(x.round()))
        }
        ParamKind::Bool { .. } => {
            let mut b = matches!(current, Value::Bool(true));
            ui.checkbox(&mut b, "").changed().then_some(Value::Bool(b))
        }
        ParamKind::Choice { options, .. } => {
            let now = match current {
                Value::Text(t) => t.clone(),
                _ => options.first().cloned().unwrap_or_default(),
            };
            let mut picked = None;
            egui::ComboBox::from_id_salt(id.with("choice")).selected_text(choice_label(&now)).show_ui(ui, |ui| {
                for o in options {
                    if ui.selectable_label(*o == now, choice_label(o)).clicked() {
                        picked = Some(Value::Text(o.clone()));
                    }
                }
            });
            picked
        }
        ParamKind::Color { .. } => {
            let mut c = match current {
                Value::Color(c) => *c,
                _ => [0.5; 3],
            };
            ui.color_edit_button_rgb(&mut c).changed().then_some(Value::Color(c))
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

pub fn curve_label(c: Curve) -> &'static str {
    match c {
        Curve::Linear => "Linear",
        Curve::Smooth => "Smooth",
        Curve::EaseIn => "Ease in",
        Curve::EaseOut => "Ease out",
        Curve::Direct => "Same value",
    }
}

/// A one-line summary of a node: its level, family and size.
pub fn node_summary(view: &View<'_>, id: &str) -> String {
    let Some(n) = view.graph.node(id) else { return String::new() };
    let level = theme::level_name(view.facts.level(id));
    // Stock looks sit in the family named like their level: say it once.
    let family =
        if n.family.is_empty() || tr(&n.family).eq_ignore_ascii_case(&level) { String::new() } else { format!(" · {}", tr(&n.family)) };
    if n.is_genesis() {
        format!("{level}{family}")
    } else {
        let paths = n.inputs().len();
        let count = if paths == 1 { tr("1 path").to_owned() } else { trf("{n} paths", &[("n", &paths.to_string())]) };
        format!("{level}{family} · {count}")
    }
}
