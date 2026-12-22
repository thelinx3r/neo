//! The inspector: everything about the one thing that is selected, and only that. A block of the
//! look, the look itself, or an item of the library.

use eframe::egui::{self, FontId, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};
use neodag::project::{self, LOOSE, VIA};
use neodag::{Binding, BlendMode, Command, EdgeId, Mask, MaskSource, Mode, Node, ParamSpec, Value, controls};

use super::face::{self, Face};
use super::{Ask, BlockEdit, Intent, Path, Stage, ThumbKey, View, block_menu, block_tools, set_block, set_value, want_thumb};
use crate::actions::Action;
use crate::doc::mode_label;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::masks;
use crate::shelves::Sort;
use crate::theme::{self, tokens};
use crate::widgets::{self, Marker, Row};

/// The section new controls of the person's own go to.
pub const MINE: &str = "Yours";

pub fn show(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    egui::ScrollArea::vertical().id_salt("inspector").auto_shrink([false; 2]).show(ui, |ui| {
        if let Some(id) = &view.sel.item {
            item(ui, view, id, out);
        } else if view.sel.all().len() > 1 {
            several(ui, view, out);
        } else if view.sel.path.is_empty() {
            look(ui, view, out);
        } else {
            block(ui, view, &view.sel.path, out);
        }
        ui.add_space(12.0);
    });
}

// ------------------------------------------------------------------------------------------------
// The look

fn look(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let Some(n) = view.node_at(&[]) else { return };
    if view.doc.is_blank() {
        widgets::empty(ui, tr("Nothing selected"), tr("Add a block, then click it anywhere: its settings show here, and nothing else."));
        return;
    }
    ui.horizontal(|ui| {
        let w = ui.available_width();
        if let Some(name) = widgets::name_field(ui, "look", &n.name, tr("Name your look"), theme::semibold(14.0), w) {
            out.push(set_block(&[], BlockEdit { name: Some(name), ..BlockEdit::default() }));
        }
    });
    ui.label(RichText::new(tr("Your whole look. Click a block to see its own settings.")).size(11.0).color(t.text_dim));
    ui.add_space(8.0);
    how_it_runs(ui, &[], n, out);
    ui.add_space(6.0);
    contents(ui, view, &[], n, out);
}

/// Whether the blocks of a group run one after another or side by side.
fn how_it_runs(ui: &mut Ui, path: &[EdgeId], n: &Node, out: &mut Vec<Intent>) {
    widgets::heading(ui, tr("How its blocks run"));
    let mut mode = n.mode();
    let items = [
        (Mode::Chain, tr(mode_label(Mode::Chain)), tr("One after another: each block works on what the one before it made")),
        (Mode::Mix, tr(mode_label(Mode::Mix)), tr("Side by side on the same picture, then blended together")),
    ];
    if widgets::segmented(ui, &items, &mut mode) {
        out.push(set_block(path, BlockEdit { mode: Some(mode), ..BlockEdit::default() }));
    }
}

/// The blocks inside a group, to click on.
fn contents(ui: &mut Ui, view: &View<'_>, path: &[EdgeId], n: &Node, out: &mut Vec<Intent>) {
    let t = tokens();
    widgets::heading(ui, &trf("Inside ({n})", &[("n", &n.inputs().len().to_string())]));
    for (i, e) in n.inputs().iter().enumerate() {
        let inner: Path = [path, &[e.id]].concat();
        let Some(p) = view.place(&inner) else { continue };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        let name = tr(p.name());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Inside: {name}", &[("name", name)])));
        let hot = ui.rect_contains_pointer(rect);
        if hot {
            ui.painter().rect_filled(rect, t.radius, t.hover);
        }
        let pic = Rect::from_min_size(rect.min + vec2(3.0, 2.0), vec2(40.0, 26.0));
        Face::block(view, &inner).paint(ui, view, pic, 4, face::faint(e.enabled), out);
        let ink = if e.enabled { t.text } else { t.text_faint };
        // Where there is little room, it goes to the names.
        let bar = if rect.width() < 230.0 { 0.0 } else { 34.0 };
        let end = block_tools(ui, view, &inner, rect, hot, bar, out);
        let x = pic.right() + 7.0;
        let label = if n.mode() == Mode::Chain { format!("{}  {name}", i + 1) } else { name.to_owned() };
        widgets::text_at(ui, pos2(x, rect.center().y), &label, FontId::proportional(12.0), ink, end - x);
        super::click_block(ui, &resp, &inner, out);
        resp.context_menu(|ui| block_menu(ui, view, &inner, out));
    }
    ui.add_space(4.0);
    let text = if path.is_empty() { tr("Add a Block…") } else { tr("Add a Block Inside…") };
    if widgets::pill(ui, format!("+  {text}")).clicked() {
        out.push(Intent::Ask(Ask::Add { parent: n.id.clone(), index: None, pos: None }));
    }
}

fn several(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let all = view.sel.all();
    ui.label(RichText::new(trf("{n} blocks selected", &[("n", &all.len().to_string())])).font(theme::semibold(14.0)));
    for p in &all {
        ui.label(RichText::new(format!("•  {}", view.title(p))).color(t.text_dim));
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        for a in [Action::Group, Action::GroupParallel, Action::Duplicate, Action::ToggleBlock, Action::Delete] {
            if widgets::pill(ui, tr(a.info().label)).on_hover_text(tr(a.info().help)).clicked() {
                out.push(Intent::Act(a));
            }
        }
    });
}

// ------------------------------------------------------------------------------------------------
// One block

fn block(ui: &mut Ui, view: &View<'_>, path: &[EdgeId], out: &mut Vec<Intent>) {
    let t = tokens();
    let Some(p) = view.place(path) else { return };
    breadcrumb(ui, view, path, out);
    // Its name and what can be done with it.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let (r, _) = ui.allocate_exact_size(vec2(30.0, 26.0), Sense::hover());
        let tile = Rect::from_min_size(r.min, Vec2::splat(26.0));
        crate::glyphs::tile(ui.painter(), &Face::block(view, path).sign, tile, egui::CornerRadius::same(6), t.chrome, 0.0);
        let w = (ui.available_width() - 56.0).max(60.0);
        if let Some(name) = widgets::name_field(ui, path, tr(p.name()), tr("Name"), theme::semibold(14.0), w) {
            out.push(set_block(path, BlockEdit { name: Some(name), ..BlockEdit::default() }));
        }
        let mut on = p.edge.enabled;
        if widgets::switch(ui, &mut on, tr("Block on")).on_hover_text(tr("Switch the block on or off")).changed() {
            out.push(set_block(path, BlockEdit { enabled: Some(on), ..BlockEdit::default() }));
        }
        let more = icons::button(ui, Icon::Dots, 22.0, tr("More for this block"), Weight::Normal);
        egui::Popup::menu(&more).show(|ui| block_menu(ui, view, path, out));
    });
    let mut kind = super::block_kind(view, p.node);
    if let Some(from) = super::origin_line(view, p.node) {
        kind = format!("{kind} · {from}");
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let end = block_tools(ui, view, path, row, true, 60.0, out);
    widgets::text_at(ui, pos2(row.left() + 4.0, row.center().y), &kind, FontId::proportional(11.0), t.text_dim, end - row.left() - 4.0);
    if project::root_of(view.graph(), path) == LOOSE {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Put aside: it does not change the picture yet.")).color(t.warning));
            if path.len() == 1 && widgets::pill(ui, tr("Connect to the look")).clicked() {
                let gap = view.node(project::LOOK).map_or(0, |n| n.inputs().len());
                out.extend(super::drop_into(view, &super::Dragged::Block(path.to_vec()), project::LOOK, gap, None));
            }
        });
    }
    ui.separator();

    let strength = controls::strength_spec("").help(tr("How strongly this block shows"));
    setting(ui, view, path, None, &strength, tr("Strength"), out);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Blend")).size(12.0)).on_hover_text(tr("How its result is laid over the picture"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| blend(ui, path, p.edge.blend, out));
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Applies to")).size(12.0)).on_hover_text(tr("Which parts of the picture it changes"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| place(ui, path, p.edge.mask.as_ref(), out));
    });
    if let Some(m) = &p.edge.mask {
        mask(ui, path, m, out);
    }
    // What works on the subject shows which one, and how to put it right.
    if view.facts(&p.node.id).subject.contains(&p.node.id) || p.edge.mask.is_some_and(|m| m.source == MaskSource::Subject) {
        ui.add_space(4.0);
        super::subject::card(ui, view, out);
    }
    ui.add_space(4.0);

    let group = !view.is_single(p.node);
    let own: Vec<&ParamSpec> = p.node.settings().iter().filter(|s| !s.key.starts_with(VIA)).collect();
    if !own.is_empty() && widgets::section(ui, if group { tr("Settings of the group") } else { tr("Settings") }, "", true) {
        ui.add_space(2.0);
        for s in &own {
            setting(ui, view, path, Some(&s.key), s, tr(&s.name), out);
        }
    }
    // A ready-made effect has a few telling settings; the raw tool inside it has all of them.
    if let Some((e, inner)) = project::wrapped_effect(view.graph(), p.node) {
        let deep: Path = [path, &[e.id]].concat();
        let note = trf("{n} of {tool}", &[("n", &inner.settings().len().to_string()), ("tool", tr(&inner.name))]);
        if widgets::section(ui, tr("Every setting"), &note, own.is_empty()) {
            ui.add_space(2.0);
            for s in inner.settings() {
                setting(ui, view, &deep, Some(&s.key), s, tr(&s.name), out);
            }
        }
    }
    if group {
        ui.add_space(4.0);
        how_it_runs(ui, path, p.node, out);
        ui.add_space(6.0);
        contents(ui, view, path, p.node, out);
    } else if own.is_empty() && p.node.inputs().is_empty() {
        ui.label(
            RichText::new(tr("This effect has no settings of its own: strength, blending and place are all there is.")).color(t.text_dim),
        );
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if widgets::pill(ui, tr("Reset Block")).on_hover_text(tr(Action::ResetBlock.info().help)).clicked() {
            out.push(Intent::Act(Action::ResetBlock));
        }
        let only = view.stage == Stage::Only;
        let text = if only { tr("Show the whole look") } else { tr("Show only this") };
        if widgets::pill(ui, text).clicked() {
            out.push(Intent::Stage(if only { Stage::Whole } else { Stage::Only }));
        }
    });
}

/// Where the block sits: the look, the groups around it, each a click away.
fn breadcrumb(ui: &mut Ui, view: &View<'_>, path: &[EdgeId], out: &mut Vec<Intent>) {
    let t = tokens();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let loose = project::root_of(view.graph(), path) == LOOSE;
        for i in 0..path.len() {
            let name = if i == 0 && loose { tr("Put aside").to_owned() } else { view.title(&path[..i]) };
            let r = ui.add(egui::Button::new(RichText::new(name).size(11.0).color(t.text_dim)).frame(false));
            if r.on_hover_text(tr("Select this instead")).clicked() {
                out.push(Intent::Select(if loose && i == 0 { Path::new() } else { path[..i].to_vec() }));
            }
            let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
            icons::paint(ui.painter(), Icon::Right, r, t.text_faint);
        }
    });
}

/// One setting of the block at `path`, with the diamond that makes it a control.
fn setting(ui: &mut Ui, view: &View<'_>, path: &[EdgeId], key: Option<&str>, spec: &ParamSpec, name: &str, out: &mut Vec<Intent>) {
    let g = view.graph();
    let Some(value) = project::value_at(g, path, key) else { return };
    let original = project::original_value(g, path, key).or_else(|| key.map(|_| spec.default_value()));
    let follows = controls::trace(g, path, key).map(|l| l.macro_key);
    let look = view.node(project::LOOK).map_or(&[][..], Node::settings);
    let control = follows.as_ref().and_then(|k| look.iter().find(|m| &m.key == k));
    let loose = project::root_of(g, path) == LOOSE;
    let marker = match control {
        _ if loose => Marker::None,
        Some(m) => Marker::Follows(tr(&m.name).to_owned()),
        None => Marker::Free,
    };
    let r = widgets::setting(ui, &Row { spec, name, value: &value, original: original.as_ref(), marker }, (path, key));
    if r.reset {
        out.push(set_value(path, key, original));
    } else if let Some(v) = r.set {
        out.push(set_value(path, key, Some(v)));
    }
    let Some(diamond) = r.marker else { return };
    let setting = key.map(str::to_owned);
    egui::Popup::menu(&diamond).show(|ui| {
        ui.set_min_width(230.0);
        if let Some(m) = control {
            widgets::menu_note(ui, &trf("Follows the control “{name}”", &[("name", tr(&m.name))]));
            if widgets::menu_line(ui, Some(Icon::DiamondFull), tr("Show that control"), "", true).clicked() {
                out.push(Intent::ShowControl(m.key.clone()));
                ui.close();
            }
            if widgets::menu_line(ui, Some(Icon::Close), tr("Stop following it"), "", true).clicked() {
                out.push(Intent::Run { cmd: Command::ControlDetach { path: path.to_vec(), setting }, merge: None });
                ui.close();
            }
            return;
        }
        if widgets::menu_line(ui, Some(Icon::Plus), tr("Make a new control of this"), "", true)
            .on_hover_text(tr("A slider for it among the look's controls"))
            .clicked()
        {
            let block = view.title(path);
            let name = if key.is_none() { block } else { format!("{block} {}", name.to_lowercase()) };
            out.push(Intent::Run {
                cmd: Command::ControlAdd { path: path.to_vec(), setting: setting.clone(), name, group: MINE.into() },
                merge: None,
            });
            ui.close();
        }
        let fits: Vec<&ParamSpec> = look.iter().filter(|m| spec.can_follow(m)).collect();
        if !fits.is_empty() {
            widgets::menu_more(ui, tr("Let a control move this too"), |ui| {
                widgets::menu_room(ui);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for m in fits {
                        if ui.button(tr(&m.name)).clicked() {
                            let cmd = Command::ControlAttach { key: m.key.clone(), path: path.to_vec(), setting: setting.clone() };
                            out.push(Intent::Run { cmd, merge: None });
                            ui.close();
                        }
                    }
                });
            });
        }
    });
}

/// The blend modes, in the families photo editors know.
const BLENDS: [&[BlendMode]; 6] = [
    &[BlendMode::Normal],
    &[BlendMode::Darken, BlendMode::Multiply, BlendMode::ColorBurn],
    &[BlendMode::Lighten, BlendMode::Screen, BlendMode::ColorDodge, BlendMode::Add],
    &[BlendMode::Overlay, BlendMode::SoftLight, BlendMode::HardLight],
    &[BlendMode::Difference, BlendMode::Exclusion, BlendMode::Subtract],
    &[BlendMode::Hue, BlendMode::Saturation, BlendMode::Color, BlendMode::Luminosity],
];

fn blend(ui: &mut Ui, path: &[EdgeId], now: BlendMode, out: &mut Vec<Intent>) {
    egui::ComboBox::from_id_salt("blend").width(118.0).height(420.0).selected_text(tr(now.label())).show_ui(ui, |ui| {
        widgets::menu_room(ui);
        for (i, family) in BLENDS.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            for b in *family {
                if ui.selectable_label(now == *b, tr(b.label())).clicked() && now != *b {
                    out.push(set_block(path, BlockEdit { blend: Some(*b), ..BlockEdit::default() }));
                }
            }
        }
    });
}

fn place(ui: &mut Ui, path: &[EdgeId], now: Option<&Mask>, out: &mut Vec<Intent>) {
    let mut pick = |m: Option<Mask>| out.push(set_block(path, BlockEdit { mask: Some(m), ..BlockEdit::default() }));
    egui::ComboBox::from_id_salt("place").width(118.0).height(420.0).selected_text(masks::label(now)).show_ui(ui, |ui| {
        widgets::menu_room(ui);
        if ui.selectable_label(now.is_none(), tr("Everywhere")).clicked() && now.is_some() {
            pick(None);
        }
        ui.separator();
        for (name, help, m) in &masks::PLACES {
            let on = now == Some(m);
            if ui.selectable_label(on, tr(name)).on_hover_text(tr(help)).clicked() && !on {
                pick(Some(*m));
            }
        }
    });
}

/// The finer points of where a block applies: a bar shows which values are in and which are out.
fn mask(ui: &mut Ui, path: &[EdgeId], m: &Mask, out: &mut Vec<Intent>) {
    let t = tokens();
    let mut next = *m;
    egui::Frame::new().fill(t.field).corner_radius(t.radius).inner_margin(8.0).show(ui, |ui| {
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("measure").width(130.0).selected_text(tr(masks::source_label(next.source))).show_ui(ui, |ui| {
                widgets::menu_room(ui);
                for s in [MaskSource::Subject, MaskSource::Luma, MaskSource::Saturation, MaskSource::Radial] {
                    if ui.selectable_label(next.source == s, tr(masks::source_label(s))).clicked() && next.source != s {
                        next = masks::first_of(s);
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::switch(ui, &mut next.invert, tr("Everywhere else instead"));
                ui.label(RichText::new(tr("Everywhere else")).size(11.0).color(t.text_dim));
            });
        });
        ui.add_space(4.0);
        if next.source == MaskSource::Subject {
            subject_edge(ui, &mut next);
            return;
        }
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
        let steps = 64;
        for i in 0..steps {
            let v = (i as f32 + 0.5) / steps as f32;
            let r = Rect::from_min_size(
                pos2(egui::lerp(bar.x_range(), i as f32 / steps as f32), bar.top()),
                vec2(bar.width() / steps as f32 + 0.6, 14.0),
            );
            ui.painter().rect_filled(r, 0.0, theme::fade(t.accent, 0.12 + 0.88 * next.weight(v)));
        }
        let (low, high) = match next.source {
            MaskSource::Luma => (tr("dark"), tr("bright")),
            MaskSource::Saturation => (tr("gray"), tr("vivid")),
            MaskSource::Radial | MaskSource::Subject => (tr("center"), tr("corners")),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(low).size(10.0).color(t.text_faint));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(high).size(10.0).color(t.text_faint))
            });
        });
        mask_row(ui, "From", "", &mut next.lo, 0.0..=1.0);
        mask_row(ui, "To", "", &mut next.hi, 0.0..=1.0);
        mask_row(ui, "Softness", "", &mut next.soft, 0.0..=0.5);
        if next.lo > next.hi {
            if next.lo == m.lo { next.lo = next.hi } else { next.hi = next.lo }
        }
    });
    if next != *m {
        let cmd = Command::BlockSet { path: path.to_vec(), name: None, blend: None, mask: Some(Some(next)), enabled: None, mode: None };
        out.push(Intent::Run { cmd, merge: Some(format!("mask:{path:?}")) });
    }
}

fn mask_row(ui: &mut Ui, name: &str, help: &str, x: &mut f32, range: std::ops::RangeInclusive<f64>) {
    let spec = ParamSpec::number("mask", name, *range.start(), *range.end(), 0.0).help(tr(help));
    let r = widgets::setting(
        ui,
        &Row { spec: &spec, name: tr(name), value: &Value::Num(f64::from(*x)), original: None, marker: Marker::None },
        name,
    );
    if let Some(Value::Num(v)) = r.set {
        *x = v as f32;
    }
}

/// How the edge of the subject is taken for this block.
fn subject_edge(ui: &mut Ui, next: &mut Mask) {
    mask_row(ui, "Grow or shrink", "Moves the edge outwards, or inwards below zero", &mut next.grow, -80.0..=80.0);
    mask_row(ui, "Soft edge", "Lets the effect fade out across the edge", &mut next.feather, 0.0..=200.0);
}

// ------------------------------------------------------------------------------------------------
// An item of the library

fn item(ui: &mut Ui, view: &View<'_>, id: &str, out: &mut Vec<Intent>) {
    let t = tokens();
    let Some(n) = view.node(id) else { return };
    let sort = super::sort_of(view, id);
    let line = vec2(ui.available_width(), 24.0);
    ui.allocate_ui_with_layout(line, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if widgets::pill(ui, tr("Back to my look")).clicked() {
            out.push(Intent::CloseItem);
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let what = trf("{kind} in the library", &[("kind", tr(sort.label()))]);
            ui.add(egui::Label::new(RichText::new(what).size(11.0).color(t.text_dim)).truncate());
        });
    });
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
        crate::glyphs::tile(ui.painter(), &Face::item(view, id).sign, r, egui::CornerRadius::same(6), t.chrome, 0.0);
        ui.add(egui::Label::new(RichText::new(tr(&n.name)).font(theme::semibold(14.0))).wrap());
    });
    if !n.description.is_empty() {
        ui.add(egui::Label::new(RichText::new(tr(&n.description)).color(t.text_dim)).wrap());
    }
    if let Some(from) = super::origin_line(view, n) {
        ui.label(RichText::new(from).size(11.0).color(t.text_dim));
    }
    ui.add_space(4.0);
    let w = ui.available_width();
    let (pic, r) = ui.allocate_exact_size(vec2(w, (w * 0.56).min(210.0)), Sense::hover());
    widgets::thumb(ui, want_thumb(view, ThumbKey::Item(n.id.clone()), out), pic, 6, false);
    if r.hovered() {
        out.push(Intent::Peek(super::Peek::Item(n.id.clone())));
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if sort == Sort::Preset && widgets::pill_primary(ui, tr("Open as my look")).clicked() {
            out.push(Intent::Open(n.id.clone()));
        }
        if widgets::pill(ui, tr("Add to my look")).clicked() {
            out.push(Intent::Use(n.id.clone()));
        }
        if widgets::pill(ui, tr("Show on the map")).clicked() {
            out.push(Intent::ShowOnMap(n.id.clone()));
        }
    });
    ui.add_space(6.0);
    let users = view.library.users_of(id);
    if n.is_genesis() {
        if widgets::section(ui, tr("Its settings"), &n.settings().len().to_string(), true) {
            for s in n.settings() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr(&s.name)).size(12.0)).on_hover_text(tr(&s.help));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(crate::doc::show_value(s, &s.default_value())).size(11.0).color(t.text_dim));
                    });
                });
            }
        }
    } else {
        parts(ui, view, n, users.len(), out);
    }
    if !users.is_empty() && widgets::section(ui, tr("Used in"), &users.len().to_string(), false) {
        for (u, e) in users {
            let Some(user) = view.node(u) else { continue };
            if ui.add(egui::Button::new(tr(&user.name)).frame(false)).clicked() {
                out.push(Intent::Item(u.clone(), Some(*e)));
            }
        }
    }
}

/// What a library item is made of. One part at a time opens its settings, which can be changed
/// for everything that uses the item.
fn parts(ui: &mut Ui, view: &View<'_>, n: &Node, users: usize, out: &mut Vec<Intent>) {
    let t = tokens();
    if !widgets::section(ui, tr("Made of"), tr(mode_label(n.mode())), true) {
        return;
    }
    for e in n.inputs() {
        let Some(source) = view.node(&e.source) else { continue };
        let open = view.sel.item_edge == Some(e.id);
        ui.push_id(e.id, |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            let name = tr(project::block_name(e, source));
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, trf("Part: {name}", &[("name", name)])));
            if open || resp.hovered() {
                ui.painter().rect_filled(rect, t.radius, if open { t.row_selected } else { t.hover });
            }
            let pic = Rect::from_min_size(rect.min + vec2(3.0, 1.0), vec2(40.0, 26.0));
            Face::item(view, &e.source).paint(ui, view, pic, 4, face::faint(e.enabled), out);
            widgets::text_at(ui, pos2(pic.right() + 7.0, rect.center().y), name, FontId::proportional(12.0), t.text, rect.width() - 80.0);
            let go = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), Vec2::splat(20.0));
            if icons::button_at(ui, resp.id.with("in"), Icon::Right, go, &trf("Look inside {name}", &[("name", name)]), Weight::Faint)
                .clicked()
            {
                out.push(Intent::Item(e.source.clone(), None));
            }
            if resp.clicked() {
                out.push(Intent::Item(n.id.clone(), (!open).then_some(e.id)));
            }
            if open {
                egui::Frame::new()
                    .fill(t.field)
                    .corner_radius(t.radius)
                    .inner_margin(8.0)
                    .show(ui, |ui| part(ui, n, e, source, users, out));
            }
        });
    }
}

fn part(ui: &mut Ui, n: &Node, e: &neodag::Edge, source: &Node, users: usize, out: &mut Vec<Intent>) {
    let t = tokens();
    let warn = if users == 0 {
        trf("Changes here change “{name}” in your library.", &[("name", tr(&n.name))])
    } else {
        trf(
            "Changes here change “{name}” in your library and the {n} items that use it.",
            &[("name", tr(&n.name)), ("n", &users.to_string())],
        )
    };
    ui.add(egui::Label::new(RichText::new(warn).size(10.5).color(t.warning)).wrap());
    ui.add_space(4.0);
    let stock = super::stock().node(&n.id).and_then(|s| {
        // The same part of the built-in version, as far as it can be told.
        let i = n.inputs().iter().position(|x| x.id == e.id)?;
        s.inputs().get(i).filter(|x| x.source == e.source)
    });
    let strength = controls::strength_spec("");
    let mut row = |ui: &mut Ui, key: Option<&str>, spec: &ParamSpec, name: &str| {
        let binding = match key {
            None => Some(&e.opacity),
            Some(k) => e.values.get(k),
        };
        let was = stock.and_then(|s| match key {
            None => Some(s.opacity.clone()),
            Some(k) => s.values.get(k).cloned(),
        });
        if let Some(Binding::Link(l)) = binding {
            let control = n.settings().iter().find(|m| m.key == l.macro_key).map_or(l.macro_key.as_str(), |m| tr(&m.name));
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).size(12.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(trf("follows “{name}”", &[("name", control)])).size(11.0).color(t.accent));
                });
            });
            return;
        }
        let eval = |b: &Binding| b.eval(n.settings(), &neodag::Params::defaults(n.settings()));
        let value = binding.and_then(eval).unwrap_or_else(|| spec.default_value());
        let original = if stock.is_some() { was.as_ref().and_then(eval).or_else(|| Some(spec.default_value())) } else { None };
        let r = widgets::setting(ui, &Row { spec, name, value: &value, original: original.as_ref(), marker: Marker::None }, ("part", key));
        let next = if r.reset { Some(was.unwrap_or_else(|| Binding::Const(spec.default_value()))) } else { r.set.map(Binding::Const) };
        if let Some(b) = next {
            let (parent, edge) = (n.id.clone(), e.id);
            let cmd = match key {
                None => Command::PathSet { parent, edge, opacity: Some(b), blend: None, mask: None, enabled: None, label: None },
                Some(k) => Command::PathValue { parent, edge, key: k.to_owned(), value: Some(b) },
            };
            out.push(Intent::Run { cmd, merge: Some(format!("library:{}:{}:{key:?}", n.id, e.id)) });
        }
    };
    row(ui, None, &strength, tr("Strength"));
    for s in source.settings() {
        row(ui, Some(&s.key), s, tr(&s.name));
    }
}
