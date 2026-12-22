//! The controls: the sliders that matter most for the look, by name, ready to use. Every preset
//! comes with a set; the person can change what each one does and make their own.

use eframe::egui::{self, RichText, Ui};
use neodag::project::{self, LOOK};
use neodag::search::folded;
use neodag::{Command, Curve, ParamSpec, Value, controls};

use super::{Ask, Intent, View, set_value};
use crate::actions::Action;
use crate::doc::show_value;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};
use crate::widgets::{self, Marker, Row};

#[derive(Debug, Default)]
pub struct ControlsState {
    /// The control whose workings are shown.
    pub open: Option<String>,
    /// The new control is scrolled to and marked.
    pub reveal: Option<String>,
    query: String,
    /// The preset the list was last shown for: another one starts at the top.
    shown: Option<String>,
}

/// The menu of a control has fields to type in: a click inside must not close it.
const STAY: egui::PopupCloseBehavior = egui::PopupCloseBehavior::CloseOnClickOutside;

/// More controls than this get a search field.
const MANY: usize = 14;

pub fn show(ui: &mut Ui, st: &mut ControlsState, view: &View<'_>, out: &mut Vec<Intent>) {
    let Some(look) = view.node(LOOK) else { return };
    header(ui, view, out);
    if look.inputs().is_empty() {
        widgets::empty(
            ui,
            tr("Nothing to adjust yet"),
            tr("Open a preset from the Library, or add effects to your look. Their most useful sliders appear here."),
        );
        ui.vertical_centered(|ui| {
            if widgets::pill_primary(ui, tr("Add a Block…")).clicked() {
                out.push(Intent::Act(Action::AddBlock));
            }
        });
        return;
    }
    if st.open.as_ref().is_some_and(|k| !look.settings().iter().any(|m| &m.key == k)) {
        st.open = None;
    }
    if look.settings().len() > MANY {
        let w = ui.available_width();
        widgets::search(ui, &mut st.query, tr("Find a control"), w);
        ui.add_space(4.0);
    } else {
        st.query.clear();
    }
    let q = folded(st.query.trim());
    let mut scroll = egui::ScrollArea::vertical().id_salt("controls").auto_shrink([false; 2]);
    let from = view.doc.origin().map(|o| o.id.clone());
    if st.shown != from {
        st.shown = from;
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    scroll.show(ui, |ui| {
        if q.is_empty() {
            overall(ui, view, out);
            if view.needs_subject() {
                super::subject::card(ui, view, out);
                ui.add_space(6.0);
            }
        }
        let mut groups: Vec<(&str, Vec<&ParamSpec>)> = Vec::new();
        for m in look.settings() {
            if !q.is_empty() && !folded(&m.name).contains(&q) && !folded(&m.group).contains(&q) {
                continue;
            }
            match groups.iter_mut().find(|(g, _)| *g == m.group) {
                Some((_, v)) => v.push(m),
                None => groups.push((&m.group, vec![m])),
            }
        }
        if groups.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("No control by that name")).color(tokens().text_dim));
        }
        let single = groups.len() == 1;
        for (group, specs) in groups {
            let (title, note, open) = match group {
                "" => (tr("Main"), "", true),
                controls::BLOCKS => (tr("Blocks"), tr("part by part"), true),
                controls::DETAIL => (tr("Detail"), tr("finer settings"), true),
                controls::COLOURS => (tr("Colors"), "", true),
                other => (other, "", true),
            };
            if single || widgets::section(ui, title, note, open) {
                for m in specs {
                    control(ui, st, view, m, out);
                }
                ui.add_space(4.0);
            }
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if widgets::pill(ui, format!("+  {}", tr("New Control…"))).on_hover_text(tr(Action::NewControl.info().help)).clicked() {
                out.push(Intent::Ask(Ask::Control));
            }
        });
        ui.add_space(12.0);
    });
}

/// The look's name, where it comes from, and what to do with it as a whole.
fn header(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let blank = view.doc.is_blank();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let w = (ui.available_width() - 54.0).max(60.0);
        if let Some(name) = widgets::name_field(ui, "look", view.doc.look_name(), tr("Name your look"), theme::semibold(14.0), w) {
            out.push(super::set_block(&[], super::BlockEdit { name: Some(name), ..Default::default() }));
        }
        ui.add_enabled_ui(!blank, |ui| {
            if icons::button(ui, Icon::Dice, 24.0, tr("Surprise me: nudge the controls at random"), Weight::Normal).clicked() {
                out.push(Intent::Act(Action::Vary));
            }
            if icons::button(ui, Icon::Reset, 24.0, tr("Put everything back as the preset has it"), Weight::Normal).clicked() {
                out.push(Intent::Act(Action::ResetLook));
            }
        });
    });
    let changed = view.doc.is_changed();
    let mine = view.doc.preset();
    let from = match view.doc.origin() {
        _ if mine.is_some() && changed => tr("Changed since you saved it").to_owned(),
        Some(o) if mine.is_some_and(|m| m.id != o.id) => trf("Yours, made from {name}", &[("name", tr(&o.name))]),
        Some(o) if changed => trf("Made from {name}", &[("name", tr(&o.name))]),
        Some(_) => tr("Change anything: the preset itself stays as it is").to_owned(),
        None if blank => String::new(),
        None => match neolab::blend::sides(view.doc.look()) {
            Some(s) => trf("A mix of {a} and {b}", &[("a", tr(&s.names[0])), ("b", tr(&s.names[1]))]),
            None => tr("Made from scratch").to_owned(),
        },
    };
    // Always the same height: a slider must not move away from under the hand that first drags it.
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !blank && changed {
                let save = if mine.is_some() { tr("Save as New…") } else { tr("Save as Preset…") };
                if widgets::pill(ui, save).on_hover_text(tr(Action::SavePreset.info().help)).clicked() {
                    out.push(Intent::Act(Action::SavePreset));
                }
                if let Some(mine) = mine {
                    let tip = trf("Keep these changes in your preset “{name}”", &[("name", &mine.name)]);
                    if widgets::pill(ui, tr("Update")).on_hover_text(tip).clicked() {
                        out.push(Intent::Act(Action::UpdatePreset));
                    }
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(from).size(11.0).color(t.text_dim)).truncate());
            });
        });
    });
    ui.separator();
}

/// How strongly the whole look applies.
fn overall(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    let spec = controls::strength_spec("").help(tr("How much of the look shows on your picture"));
    let Some(v) = project::value_at(view.graph(), &[], None) else { return };
    let row = Row { spec: &spec, name: tr("Overall strength"), value: &v, original: Some(&Value::Num(1.0)), marker: Marker::None };
    let r = widgets::setting(ui, &row, "overall");
    if r.reset {
        out.push(set_value(&[], None, Some(Value::Num(1.0))));
    } else if let Some(v) = r.set {
        out.push(set_value(&[], None, Some(v)));
    }
}

fn control(ui: &mut Ui, st: &mut ControlsState, view: &View<'_>, m: &ParamSpec, out: &mut Vec<Intent>) {
    let t = tokens();
    let value = m.default_value();
    let original = view.originals.iter().find(|o| o.key == m.key).map(ParamSpec::default_value);
    let top = ui.cursor().min;
    let row = Row { spec: m, name: tr(&m.name), value: &value, original: original.as_ref(), marker: Marker::Menu };
    let r = widgets::setting(ui, &row, "control");
    if r.hovered && !super::is_dragging(ui) {
        out.push(Intent::PointAt(m.key.clone()));
    }
    if r.reset {
        out.push(set_value(&[], Some(&m.key), original.clone()));
    } else if let Some(v) = r.set {
        out.push(set_value(&[], Some(&m.key), Some(v)));
    }
    if st.reveal.as_deref() == Some(&m.key) {
        let area = egui::Rect::from_min_max(top, egui::pos2(top.x + ui.available_width(), ui.cursor().min.y));
        ui.scroll_to_rect(area, Some(egui::Align::Center));
        st.reveal = None;
    }
    if let Some(marker) = r.marker {
        egui::Popup::menu(&marker).close_behavior(STAY).show(|ui| menu(ui, st, view, m, out));
    }
    if let Some(label) = r.label {
        egui::Popup::context_menu(&label).close_behavior(STAY).show(|ui| menu(ui, st, view, m, out));
    }
    if st.open.as_deref() == Some(&m.key) {
        egui::Frame::new().fill(t.field).corner_radius(t.radius).inner_margin(8.0).show(ui, |ui| workings(ui, st, view, m, out));
        ui.add_space(6.0);
    }
}

fn menu(ui: &mut Ui, st: &mut ControlsState, view: &View<'_>, m: &ParamSpec, out: &mut Vec<Intent>) {
    ui.set_min_width(210.0);
    let key = &m.key;
    let set = |name: Option<String>, group: Option<String>, index: Option<usize>| Intent::Run {
        cmd: Command::ControlSet { key: key.clone(), name, group, help: None, index },
        merge: None,
    };
    if let Some(name) = widgets::name_field(ui, ("control", key), &m.name, tr("Name"), theme::semibold(12.5), 200.0) {
        out.push(set(Some(name), None, None));
        ui.close();
    }
    ui.separator();
    let open = st.open.as_deref() == Some(key);
    if widgets::menu_line(ui, Some(Icon::Link), if open { tr("Hide what it moves") } else { tr("Show what it moves") }, "", true).clicked()
    {
        st.open = (!open).then(|| key.clone());
        ui.close();
    }
    let Some(look) = view.node(LOOK) else { return };
    let i = look.settings().iter().position(|x| &x.key == key).unwrap_or(0);
    let mates: Vec<usize> = look.settings().iter().enumerate().filter(|(_, x)| x.group == m.group).map(|(i, _)| i).collect();
    let up = mates.iter().rev().find(|j| **j < i).copied();
    let down = mates.iter().find(|j| **j > i).copied();
    if widgets::menu_line(ui, Some(Icon::Up), tr("Move up"), "", up.is_some()).clicked() {
        out.push(set(None, None, up));
        ui.close();
    }
    if widgets::menu_line(ui, Some(Icon::Down), tr("Move down"), "", down.is_some()).clicked() {
        out.push(set(None, None, down));
        ui.close();
    }
    widgets::menu_more(ui, tr("Put in section"), |ui| {
        widgets::menu_room(ui);
        let mut names: Vec<&str> = Vec::new();
        for x in look.settings() {
            if !names.contains(&x.group.as_str()) {
                names.push(&x.group);
            }
        }
        for g in names {
            let label = if g.is_empty() { tr("Main") } else { tr(g) };
            if ui.selectable_label(m.group == g, label).clicked() {
                out.push(set(None, Some(g.to_owned()), None));
                ui.close();
            }
        }
        ui.separator();
        // It has a box here: without one, an empty field looks like a line that does nothing.
        egui::Frame::new().fill(tokens().field).corner_radius(tokens().radius).inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
            let hint = tr("Name a new section");
            if let Some(name) = widgets::name_field(ui, ("section", key), "", hint, egui::FontId::proportional(12.0), 150.0) {
                out.push(set(None, Some(name), None));
                ui.close();
            }
        });
    });
    ui.separator();
    if widgets::menu_line(ui, Some(Icon::Trash), tr("Remove this control"), "", true)
        .on_hover_text(tr("What it moves keeps the value it has now"))
        .clicked()
    {
        out.push(Intent::Run { cmd: Command::ControlRemove { key: key.clone() }, merge: None });
        ui.close();
    }
}

/// What a control moves, and how far.
fn workings(ui: &mut Ui, st: &mut ControlsState, view: &View<'_>, m: &ParamSpec, out: &mut Vec<Intent>) {
    let t = tokens();
    let g = view.graph();
    ui.horizontal(|ui| {
        ui.label(RichText::new(trf("“{name}” moves", &[("name", tr(&m.name))])).font(theme::semibold(11.5)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::button(ui, Icon::Close, 18.0, tr("Hide what it moves"), Weight::Normal).clicked() {
                st.open = None;
            }
        });
    });
    let targets = controls::targets(g, &m.key);
    if targets.is_empty() {
        ui.label(RichText::new(tr("Nothing yet.")).color(t.text_dim));
    }
    for (i, target) in targets.iter().enumerate() {
        let Some(spec) = project::setting_spec(g, &target.path, target.setting.as_deref()) else { continue };
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let what = if target.setting.is_none() { tr("Strength").to_owned() } else { tr(&spec.name).to_owned() };
                let label = format!("{} · {what}", view.title(&target.path));
                let w = (ui.available_width() - 22.0).max(40.0);
                let r = ui.add_sized([w, 18.0], egui::Button::new(RichText::new(label).size(11.5)).truncate().frame(false));
                if r.on_hover_text(tr("Go to this block")).clicked() {
                    out.push(Intent::Select(target.path.clone()));
                }
                if icons::button(ui, Icon::Close, 18.0, tr("Let it go: it keeps its value and stops following"), Weight::Faint).clicked() {
                    out.push(Intent::Run {
                        cmd: Command::ControlDetach { path: target.path.clone(), setting: target.setting.clone() },
                        merge: None,
                    });
                }
            });
            if !m.is_linkable() || !spec.is_linkable() {
                return;
            }
            let (lo, hi) = m.range().unwrap_or((0.0, 1.0));
            let direct = target.link.curve == Curve::Direct;
            let (mut from, mut to) = if direct { (lo, hi) } else { (target.link.from, target.link.to) };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(8.0);
                let mut changed = false;
                ui.label(RichText::new(tr("lowest")).size(10.5).color(t.text_faint));
                changed |= widgets::number_field(ui, &spec, &mut from, 54.0).on_hover_text(at_end(m, lo)).changed();
                ui.label(RichText::new(tr("highest")).size(10.5).color(t.text_faint));
                changed |= widgets::number_field(ui, &spec, &mut to, 54.0).on_hover_text(at_end(m, hi)).changed();
                if changed {
                    let curve = if direct { Curve::Linear } else { target.link.curve };
                    let merge = Some(format!("range:{:?}:{:?}", target.path, target.setting));
                    out.push(Intent::Run {
                        cmd: Command::ControlRange { path: target.path.clone(), setting: target.setting.clone(), from, to, curve },
                        merge,
                    });
                }
            });
        });
    }
    ui.add_space(2.0);
    let hint = tr("To make it move more, select a block and click the diamond beside any of its settings.");
    ui.add(egui::Label::new(RichText::new(hint).size(10.5).color(t.text_faint)).wrap());
}

fn at_end(m: &ParamSpec, x: f64) -> String {
    trf("Its value when “{name}” is at {value}", &[("name", tr(&m.name)), ("value", &show_value(m, &Value::Num(x)))])
}
