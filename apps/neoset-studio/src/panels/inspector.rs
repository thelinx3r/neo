//! The inspector: the selected node's description, macros and paths, every value editable.

use eframe::egui::{self, PopupCloseBehavior, RichText, Ui};
use egui::containers::menu::{MenuButton, MenuConfig};
use neodag::{Binding, BlendMode, Command, Edge, Mask, MaskSource, Mode, Node, NodeId, NodeKind, ParamSpec};

use super::library::matches;
use super::{Intent, SettingChange, View, badge, heading, node_summary, setting_row};
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::theme::{self, TOKENS};

/// Text being edited, kept until the field loses focus (one undo step per edit, not per key).
#[derive(Debug, Default)]
pub struct InspectorState {
    node: NodeId,
    rev: u64,
    name: String,
    family: String,
    tags: String,
    description: String,
    macro_names: Vec<String>,
    add_query: String,
}

impl InspectorState {
    fn load(&mut self, n: &Node, rev: u64) {
        self.node = n.id.clone();
        self.rev = rev;
        self.name = n.name.clone();
        self.family = n.family.clone();
        self.tags = n.tags.join(", ");
        self.description = n.description.clone();
        self.macro_names = n.settings().iter().map(|m| m.name.clone()).collect();
    }
}

pub fn show(ui: &mut Ui, st: &mut InspectorState, view: &View<'_>, rev: u64, out: &mut Vec<Intent>) {
    let Some(node) = view.selected.and_then(|id| view.graph.node(id)) else {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(tr("Select a node in the library, the graph or a stack")).color(TOKENS.text_weak));
        });
        return;
    };
    // Reload the text buffers when the node or the graph changed, unless one is being edited.
    let editing = ui.ctx().memory(|m| m.focused().is_some());
    if st.node != node.id || (st.rev != rev && !editing) {
        st.load(node, rev);
    }

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        header(ui, st, view, node, out);
        ui.add_space(6.0);
        match &node.kind {
            NodeKind::Genesis { .. } => genesis(ui, node),
            NodeKind::Composite { mode, inputs, macros } => {
                mode_row(ui, node, *mode, out);
                macros_section(ui, st, node, macros, out);
                paths_section(ui, st, view, node, inputs, macros, out);
            }
        }
        used_by(ui, view, node, out);
    });
}

fn header(ui: &mut Ui, st: &mut InspectorState, view: &View<'_>, node: &Node, out: &mut Vec<Intent>) {
    let color = view.facts.color(&node.id);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(4.0, 26.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 2.0, color);
        let name = ui.add_enabled(
            !node.is_genesis(),
            egui::TextEdit::singleline(&mut st.name).font(egui::TextStyle::Heading).desired_width(f32::INFINITY),
        );
        if name.lost_focus() && st.name.trim() != node.name && !st.name.trim().is_empty() {
            out.push(set_node(node, |c| {
                if let Command::NodeSet { name, .. } = c {
                    *name = Some(st.name.trim().to_owned());
                }
            }));
        }
    });
    ui.horizontal_wrapped(|ui| {
        badge(ui, &theme::level_name(view.facts.level(&node.id)), color);
        let origin = match node.origin {
            neodag::Origin::Genesis => tr("Genesis node"),
            neodag::Origin::Stock => tr("Stock"),
            neodag::Origin::User => tr("Yours"),
            neodag::Origin::Agent => tr("Made by NeoAgent"),
        };
        badge(ui, origin, TOKENS.text_weak);
        if ui
            .add(egui::Label::new(RichText::new(&node.id).monospace().small().color(TOKENS.text_weak)).sense(egui::Sense::click()))
            .on_hover_text(tr("Node id: click to copy"))
            .clicked()
        {
            ui.ctx().copy_text(node.id.clone());
        }
    });
    ui.horizontal(|ui| {
        let pinned = view.pinned == Some(node.id.as_str());
        let pin = if pinned { tr("Unpin preview") } else { tr("Pin preview") };
        if ui.selectable_label(pinned, format!("📌 {pin}")).on_hover_text(tr("Keep previewing this node while you edit others")).clicked()
        {
            out.push(Intent::Pin(if pinned { None } else { Some(node.id.clone()) }));
        }
        if ui.button(tr("Duplicate")).on_hover_text(Action::DuplicateNode.info().help).clicked() {
            out.push(Intent::Act(Action::DuplicateNode));
        }
        if ui.button(tr("Plug-in…")).on_hover_text(Action::ExportPlugin.info().help).clicked() {
            out.push(Intent::Act(Action::ExportPlugin));
        }
        if let Some(stock) = super::edited_stock(node)
            && ui
                .button(format!("↺ {}", tr("Revert to Stock")))
                .on_hover_text(tr(
                    "Undo every change made to this node since it came from the stock library (the nodes it uses keep theirs)",
                ))
                .clicked()
        {
            out.push(super::revert_to_stock(stock));
        }
        if !node.is_genesis() && ui.button(RichText::new(tr("Delete")).color(TOKENS.danger)).clicked() {
            out.push(Intent::Act(Action::DeleteNode));
        }
    });
    if node.is_genesis() {
        if !node.description.is_empty() {
            ui.label(RichText::new(tr(&node.description)).color(TOKENS.text_weak));
        }
        return;
    }
    let d = ui.add(
        egui::TextEdit::multiline(&mut st.description)
            .hint_text(tr("What this node does, in one sentence"))
            .desired_rows(2)
            .desired_width(f32::INFINITY),
    );
    if d.lost_focus() && st.description.trim() != node.description {
        out.push(set_node(node, |c| {
            if let Command::NodeSet { description, .. } = c {
                *description = Some(st.description.trim().to_owned());
            }
        }));
    }
    egui::Grid::new("node-fields").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label(tr("Family"));
        let f = ui.add(egui::TextEdit::singleline(&mut st.family).hint_text(tr("Film, Glitch, Signature…")).desired_width(f32::INFINITY));
        if f.lost_focus() && st.family.trim() != node.family {
            out.push(set_node(node, |c| {
                if let Command::NodeSet { family, .. } = c {
                    *family = Some(st.family.trim().to_owned());
                }
            }));
        }
        ui.end_row();
        ui.label(tr("Tags"));
        let t = ui.add(egui::TextEdit::singleline(&mut st.tags).hint_text(tr("warm, grain, film")).desired_width(f32::INFINITY));
        let tags: Vec<String> = st.tags.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
        if t.lost_focus() && tags != node.tags {
            out.push(set_node(node, |c| {
                if let Command::NodeSet { tags: slot, .. } = c {
                    *slot = Some(tags.clone());
                }
            }));
        }
        ui.end_row();
    });
}

/// A `NodeSet` for `node` with one field filled in by `f`.
fn set_node(node: &Node, f: impl FnOnce(&mut Command)) -> Intent {
    let mut cmd = Command::NodeSet { id: node.id.clone(), name: None, mode: None, family: None, tags: None, description: None };
    f(&mut cmd);
    Intent::Run { cmd, merge: None }
}

fn genesis(ui: &mut Ui, node: &Node) {
    let Some(spec) = node.spec() else { return };
    heading(ui, "Operation");
    ui.label(RichText::new(trf("{op} · {category}", &[("op", &spec.op), ("category", tr(spec.category.label()))])).monospace());
    if spec.full_frame {
        ui.label(RichText::new(tr("Needs the whole picture at once (it cannot run on bands of a larger image).")).color(TOKENS.warn));
    }
    ui.label(
        RichText::new(tr("Genesis nodes are the fixed foundation of the NeoDAG. Use one by adding it as a path of a node you make; each path sets its own values."))
            .color(TOKENS.text_weak),
    );
    heading(ui, "Settings");
    egui::Grid::new("genesis-settings").num_columns(2).striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
        for p in &spec.params {
            let l = ui.label(tr(&p.name));
            if !p.help.is_empty() {
                l.on_hover_text(tr(&p.help));
            }
            ui.label(RichText::new(describe_domain(p)).color(TOKENS.text_weak));
            ui.end_row();
        }
    });
}

fn describe_domain(p: &ParamSpec) -> String {
    use neodag::ParamKind as K;
    match &p.kind {
        K::Number { min, max, default, unit, .. } => format!("{min} … {max}{}  ({} {default})", unit.suffix(), tr("default")),
        K::Int { min, max, default, unit } => format!("{min} … {max}{}  ({} {default})", unit.suffix(), tr("default")),
        K::Bool { default } => format!("{} {}", tr("switch, default"), if *default { tr("on") } else { tr("off") }),
        K::Choice { options, .. } => options.join(" · "),
        K::Color { .. } => tr("colour").to_owned(),
    }
}

fn mode_row(ui: &mut Ui, node: &Node, mode: Mode, out: &mut Vec<Intent>) {
    ui.horizontal(|ui| {
        ui.label(tr("Combine"));
        let mut m = mode;
        ui.selectable_value(&mut m, Mode::Chain, tr("Chain")).on_hover_text(tr("Each path works on the result of the one before it"));
        ui.selectable_value(&mut m, Mode::Mix, tr("Mix"))
            .on_hover_text(tr("Every path works on the input, and the results are blended in order"));
        if m != mode {
            out.push(set_node(node, |c| {
                if let Command::NodeSet { mode, .. } = c {
                    *mode = Some(m);
                }
            }));
        }
    });
}

fn macros_section(ui: &mut Ui, st: &mut InspectorState, node: &Node, macros: &[ParamSpec], out: &mut Vec<Intent>) {
    ui.horizontal(|ui| {
        heading(ui, "Macros");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(format!("+ {}", tr("Macro"))).on_hover_text(tr("Add a knob that paths can follow")).clicked() {
                let n = (1..).find(|i| !macros.iter().any(|m| m.key == format!("knob_{i}"))).unwrap_or(1);
                let spec = ParamSpec::number(&format!("knob_{n}"), &trf("Knob {n}", &[("n", &n.to_string())]), 0.0, 1.0, 0.5);
                out.push(Intent::Run { cmd: Command::MacroAdd { id: node.id.clone(), spec }, merge: None });
            }
        });
    });
    if macros.is_empty() {
        ui.label(
            RichText::new(tr(
                "Macros are this node's own knobs: link any path setting to one, and the node becomes adjustable as a whole.",
            ))
            .small()
            .color(TOKENS.text_weak),
        );
        return;
    }
    st.macro_names.resize(macros.len(), String::new());
    egui::Grid::new(("macros", &node.id)).num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
        for (i, m) in macros.iter().enumerate() {
            let name = ui.add_sized([92.0, 20.0], egui::TextEdit::singleline(&mut st.macro_names[i]));
            if name.lost_focus() && st.macro_names[i].trim() != m.name && !st.macro_names[i].trim().is_empty() {
                let mut all = macros.to_vec();
                all[i].name = st.macro_names[i].trim().to_owned();
                out.push(Intent::Run { cmd: Command::MacroSet { id: node.id.clone(), macros: all }, merge: None });
            }
            let id = ui.make_persistent_id(("macro", &node.id, &m.key));
            if let Some(v) = super::value_editor(ui, m, &m.default_value(), id) {
                let mut all = macros.to_vec();
                set_default(&mut all[i], &v);
                out.push(Intent::Run {
                    cmd: Command::MacroSet { id: node.id.clone(), macros: all },
                    merge: Some(format!("macro:{}:{}", node.id, m.key)),
                });
            }
            // Back to the value the stock library gives this macro.
            let stock = (node.origin == neodag::Origin::Stock)
                .then(|| super::stock_version(&node.id))
                .flatten()
                .and_then(|n| n.settings().iter().find(|x| x.key == m.key))
                .filter(|x| x.default_value() != m.default_value());
            if let Some(x) = stock
                && ui.small_button("↺").on_hover_text(tr("Back to the stock value")).clicked()
            {
                let mut all = macros.to_vec();
                set_default(&mut all[i], &x.default_value());
                out.push(Intent::Run { cmd: Command::MacroSet { id: node.id.clone(), macros: all }, merge: None });
            }
            if ui.small_button("×").on_hover_text(tr("Remove this macro (paths that follow it keep its current value)")).clicked() {
                out.push(Intent::Run { cmd: Command::MacroRemove { id: node.id.clone(), key: m.key.clone() }, merge: None });
            }
            ui.end_row();
        }
    });
}

fn set_default(spec: &mut ParamSpec, v: &neodag::Value) {
    use neodag::ParamKind as K;
    use neodag::Value as V;
    match (&mut spec.kind, v) {
        (K::Number { default, .. }, V::Num(x)) => *default = *x,
        (K::Int { default, .. }, V::Num(x)) => *default = x.round() as i64,
        (K::Bool { default }, V::Bool(b)) => *default = *b,
        (K::Choice { default, .. }, V::Text(t)) => default.clone_from(t),
        (K::Color { default }, V::Color(c)) => *default = *c,
        _ => {}
    }
}

fn paths_section(
    ui: &mut Ui,
    st: &mut InspectorState,
    view: &View<'_>,
    node: &Node,
    inputs: &[Edge],
    macros: &[ParamSpec],
    out: &mut Vec<Intent>,
) {
    ui.horizontal(|ui| {
        heading(ui, "Paths");
        ui.label(RichText::new(inputs.len().to_string()).small().color(TOKENS.text_weak));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            add_path_menu(ui, st, view, node, out);
        });
    });
    let order = match node.mode() {
        Mode::Chain => tr("Applied from the first path to the last, each on the result of the one before."),
        Mode::Mix => tr("Each path works on this node's input; the results are blended over one another in order."),
    };
    ui.label(RichText::new(order).small().color(TOKENS.text_weak));
    if inputs.is_empty() {
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr("No paths yet. Add nodes from the library (right-click › Use in…) or with + Path.")).color(TOKENS.text_weak),
        );
    }
    for (i, e) in inputs.iter().enumerate() {
        path_card(ui, view, node, e, i, inputs.len(), macros, out);
    }
}

fn add_path_menu(ui: &mut Ui, st: &mut InspectorState, view: &View<'_>, node: &Node, out: &mut Vec<Intent>) {
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    MenuButton::new(format!("+ {}", tr("Path"))).config(config).ui(ui, |ui| {
        ui.set_min_width(260.0);
        let search = ui.add(egui::TextEdit::singleline(&mut st.add_query).hint_text(tr("Find a node to add…")));
        if search.gained_focus() || st.add_query.is_empty() {
            search.request_focus();
        }
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            let mut shown = 0;
            let mut nodes: Vec<&Node> = view
                .graph
                .nodes()
                .filter(|n| n.id != node.id && !view.graph.depends_on(&n.id, &node.id) && matches(n, &st.add_query))
                .collect();
            nodes.sort_by_key(|n| (view.facts.level(&n.id), n.name.clone()));
            for n in nodes {
                shown += 1;
                if shown > 200 {
                    break;
                }
                let r = ui.add(egui::Button::new(format!("{}  ·  {}", n.name, theme::level_name(view.facts.level(&n.id)))).frame(false));
                if r.clicked() {
                    out.push(Intent::Run {
                        cmd: Command::PathConnect {
                            parent: node.id.clone(),
                            source: n.id.clone(),
                            index: None,
                            values: Default::default(),
                            opacity: None,
                            blend: None,
                        },
                        merge: None,
                    });
                    st.add_query.clear();
                    ui.close();
                }
            }
            if shown == 0 {
                ui.label(RichText::new(tr("No node matches")).color(TOKENS.text_weak));
            }
        });
    });
}

fn path_card(ui: &mut Ui, view: &View<'_>, node: &Node, e: &Edge, index: usize, count: usize, macros: &[ParamSpec], out: &mut Vec<Intent>) {
    let selected = view.selected_path == Some(e.id);
    let color = view.facts.color(&e.source);
    let stroke = if selected { egui::Stroke::new(1.5, TOKENS.accent) } else { egui::Stroke::new(1.0, TOKENS.line) };
    let frame = egui::Frame::new().fill(TOKENS.card).stroke(stroke).corner_radius(TOKENS.radius).inner_margin(8.0);
    let parent = node.id.clone();
    let set = |opacity: Option<Binding>, blend: Option<BlendMode>, mask: Option<Option<Mask>>, enabled: Option<bool>| Command::PathSet {
        parent: parent.clone(),
        edge: e.id,
        opacity,
        blend,
        mask,
        enabled,
        label: None,
    };
    ui.add_space(4.0);
    let resp = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            let mut on = e.enabled;
            if ui.checkbox(&mut on, "").on_hover_text(tr("Turn this path on or off")).changed() {
                out.push(Intent::Run { cmd: set(None, None, None, Some(on)), merge: None });
            }
            ui.label(RichText::new(format!("{}", index + 1)).small().color(TOKENS.text_weak));
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, color);
            let name = RichText::new(view.name_of(&e.source)).strong().color(if e.enabled { TOKENS.text } else { TOKENS.text_weak });
            if ui.link(name).on_hover_text(node_summary(view, &e.source)).clicked() {
                out.push(Intent::Select(e.source.clone()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("⋯", |ui| {
                    if ui.add_enabled(index > 0, egui::Button::new(tr("Move up"))).clicked() {
                        out.push(Intent::Run {
                            cmd: Command::PathReorder { parent: node.id.clone(), edge: e.id, index: index - 1 },
                            merge: None,
                        });
                        ui.close();
                    }
                    if ui.add_enabled(index + 1 < count, egui::Button::new(tr("Move down"))).clicked() {
                        out.push(Intent::Run {
                            cmd: Command::PathReorder { parent: node.id.clone(), edge: e.id, index: index + 1 },
                            merge: None,
                        });
                        ui.close();
                    }
                    if ui.button(tr("Open the node it uses")).clicked() {
                        out.push(Intent::Select(e.source.clone()));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(RichText::new(tr("Remove path")).color(TOKENS.danger)).clicked() {
                        out.push(Intent::Run { cmd: Command::PathDisconnect { parent: node.id.clone(), edge: e.id }, merge: None });
                        ui.close();
                    }
                });
                let mut blend = e.blend;
                egui::ComboBox::from_id_salt(("blend", &node.id, e.id)).width(100.0).selected_text(tr(blend.label())).show_ui(ui, |ui| {
                    for b in BlendMode::ALL {
                        ui.selectable_value(&mut blend, b, tr(b.label()));
                    }
                });
                if blend != e.blend {
                    out.push(Intent::Run { cmd: set(None, Some(blend), None, None), merge: None });
                }
            });
        });
        if let Some(l) = &e.label {
            ui.label(RichText::new(l).italics().small().color(TOKENS.text_weak));
        }
        let opacity_spec = ParamSpec::number("opacity", "Opacity", 0.0, 1.0, 1.0).help("How strongly this path applies");
        egui::Grid::new(("path-top", &node.id, e.id)).num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
            if let Some(ch) = setting_row(ui, &opacity_spec, Some(&e.opacity), macros, ("opacity", &node.id, e.id)) {
                let b = match ch {
                    SettingChange::Set(b) => b,
                    SettingChange::Reset => Binding::num(1.0),
                };
                out.push(Intent::Run { cmd: set(Some(b), None, None, None), merge: Some(format!("opacity:{}:{}", node.id, e.id)) });
            }
        });
        let Some(source) = view.graph.node(&e.source) else { return };
        let settings = source.settings();
        if !settings.is_empty() {
            let changed = e.values.len();
            let title = if changed == 0 {
                trf("Settings ({n})", &[("n", &settings.len().to_string())])
            } else {
                trf("Settings ({n}, {k} set)", &[("n", &settings.len().to_string()), ("k", &changed.to_string())])
            };
            egui::CollapsingHeader::new(title)
                .id_salt(("path-settings", &node.id, e.id))
                .default_open(selected || settings.len() <= 4)
                .show(ui, |ui| {
                    egui::Grid::new(("path-settings-grid", &node.id, e.id)).num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                        for s in settings {
                            if let Some(ch) = setting_row(ui, s, e.values.get(&s.key), macros, (&node.id, e.id)) {
                                let value = match ch {
                                    SettingChange::Set(b) => Some(b),
                                    SettingChange::Reset => None,
                                };
                                out.push(Intent::Run {
                                    cmd: Command::PathValue { parent: node.id.clone(), edge: e.id, key: s.key.clone(), value },
                                    merge: Some(format!("value:{}:{}:{}", node.id, e.id, s.key)),
                                });
                            }
                        }
                    });
                });
        }
        mask_editor(ui, node, e, out, &set);
    });
    // A click anywhere on the card selects the path (shown in the stack and the graph), without
    // taking the click from the controls on it.
    if !selected && ui.rect_contains_pointer(resp.response.rect) && ui.input(|i| i.pointer.primary_clicked()) {
        out.push(Intent::SelectPath(node.id.clone(), e.id));
    }
}

fn mask_editor(ui: &mut Ui, node: &Node, e: &Edge, out: &mut Vec<Intent>, set: &PathSet<'_>) {
    let merge = Some(format!("mask:{}:{}", node.id, e.id));
    ui.horizontal(|ui| {
        let mut on = e.mask.is_some();
        if ui
            .checkbox(&mut on, tr("Mask"))
            .on_hover_text(tr(
                "Apply this path only where the picture is in a range of brightness, colourfulness or distance from the centre",
            ))
            .changed()
        {
            let m = on.then_some(Mask { source: MaskSource::Luma, lo: 0.0, hi: 0.5, soft: 0.15, invert: false });
            out.push(Intent::Run { cmd: set(None, None, Some(m), None), merge: None });
        }
        if let Some(m) = e.mask {
            let mut m2 = m;
            egui::ComboBox::from_id_salt(("mask-src", &node.id, e.id)).width(96.0).selected_text(tr(mask_label(m.source))).show_ui(
                ui,
                |ui| {
                    for s in [MaskSource::Luma, MaskSource::Saturation, MaskSource::Radial] {
                        ui.selectable_value(&mut m2.source, s, tr(mask_label(s)));
                    }
                },
            );
            ui.checkbox(&mut m2.invert, tr("Invert"));
            if m2 != m {
                out.push(Intent::Run { cmd: set(None, None, Some(Some(m2)), None), merge: None });
            }
        }
    });
    if let Some(m) = e.mask {
        let mut m2 = m;
        egui::Grid::new(("mask-grid", &node.id, e.id)).num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
            ui.label(tr("From"));
            ui.add(egui::Slider::new(&mut m2.lo, 0.0..=1.0).max_decimals(2));
            ui.end_row();
            ui.label(tr("To"));
            ui.add(egui::Slider::new(&mut m2.hi, 0.0..=1.0).max_decimals(2));
            ui.end_row();
            ui.label(tr("Softness"));
            ui.add(egui::Slider::new(&mut m2.soft, 0.0..=0.5).max_decimals(2));
            ui.end_row();
        });
        if m2 != m {
            out.push(Intent::Run { cmd: set(None, None, Some(Some(m2)), None), merge });
        }
    }
}

/// Builds a `PathSet` for one path from the fields to change: opacity, blend, mask, enabled.
type PathSet<'a> = dyn Fn(Option<Binding>, Option<BlendMode>, Option<Option<Mask>>, Option<bool>) -> Command + 'a;

fn mask_label(s: MaskSource) -> &'static str {
    match s {
        MaskSource::Luma => "Brightness",
        MaskSource::Saturation => "Colourfulness",
        MaskSource::Radial => "Distance",
    }
}

fn used_by(ui: &mut Ui, view: &View<'_>, node: &Node, out: &mut Vec<Intent>) {
    let users = view.facts.users_of(&node.id);
    heading(ui, "Used by");
    if users.is_empty() {
        ui.label(RichText::new(tr("Nothing uses this node yet.")).small().color(TOKENS.text_weak));
        return;
    }
    let mut names: Vec<(&str, &NodeId, u64)> = users.iter().map(|(p, e)| (view.name_of(p), p, *e)).collect();
    names.sort();
    ui.horizontal_wrapped(|ui| {
        for (name, id, edge) in names {
            if ui.link(name).clicked() {
                out.push(Intent::SelectPath(id.clone(), edge));
            }
        }
    });
}
