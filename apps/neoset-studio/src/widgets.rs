//! The studio's own controls: rows of settings, sliders, pills, segmented choices, sections and
//! small pictures. They share PhotoCraft's look (flat, quiet, one blue accent); every colour and
//! size comes from the theme, and every control says what it is to screen readers and tests.

use std::ops::RangeInclusive;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2,
    vec2,
};
use neodag::{ParamKind, ParamSpec, Scale, Value};

use crate::doc::{is_share, show_value};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};

/// Inner margin of a panel's body.
pub const PANEL_MARGIN: i8 = 10;

/// A pill button with an outline.
pub fn pill(ui: &mut Ui, text: impl Into<String>) -> Response {
    let t = tokens();
    pill_of(ui, RichText::new(text.into()).color(t.text), Color32::TRANSPARENT, Stroke::new(1.0, t.field_border))
}

/// A filled accent pill (the one button that does what a dialog or panel is for).
pub fn pill_primary(ui: &mut Ui, text: impl Into<String>) -> Response {
    let t = tokens();
    pill_of(ui, RichText::new(text.into()).color(t.accent_text), t.accent, Stroke::NONE)
}

fn pill_of(ui: &mut Ui, text: RichText, fill: Color32, line: Stroke) -> Response {
    // A menu bar has tighter buttons; a pill needs room for its round ends.
    let usual = std::mem::replace(&mut ui.spacing_mut().button_padding, Vec2::new(12.0, 3.0));
    let button = egui::Button::new(text).fill(fill).stroke(line).corner_radius(CornerRadius::same(255)).min_size(Vec2::new(0.0, 24.0));
    let r = ui.add(button.wrap_mode(egui::TextWrapMode::Extend));
    ui.spacing_mut().button_padding = usual;
    r
}

/// `text` cut with an ellipsis to fit `width`.
pub fn fit_text(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

/// Draws `text`, cut to fit, with its left middle at `at`.
pub fn text_at(ui: &Ui, at: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let g = fit_text(ui, text, font, color, width);
    let r = Rect::from_min_size(pos2(at.x, at.y - g.size().y / 2.0), g.size());
    ui.painter().galley(r.min, g, color);
    r
}

/// How wide each choice of [`segmented`] is when there is room for its words.
fn segments<T>(ui: &Ui, items: &[(T, &str, &str)]) -> Vec<f32> {
    let width = |l: &str| ui.painter().layout_no_wrap(l.to_owned(), FontId::proportional(12.0), Color32::WHITE).size().x + 20.0;
    items.iter().map(|(_, l, _)| width(l)).collect()
}

/// The same choice as [`segmented`], as a menu where there is no room for every word.
pub fn segmented_or_menu<T: PartialEq + Copy>(ui: &mut Ui, items: &[(T, &str, &str)], current: &mut T, room: f32) -> bool {
    if segments(ui, items).iter().sum::<f32>() + 4.0 <= room {
        return segmented(ui, items, current);
    }
    let mut changed = false;
    let now = items.iter().find(|(v, ..)| v == current).map_or("", |(_, l, _)| *l);
    let t = tokens();
    let g = ui.painter().layout_no_wrap(now.to_owned(), FontId::proportional(12.0), t.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 34.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, now));
    ui.painter().rect_filled(rect, CornerRadius::same(t.radius), if resp.hovered() { t.hover } else { t.field });
    ui.painter().galley(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, t.text);
    let arrow = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), Vec2::splat(12.0));
    icons::paint(ui.painter(), Icon::Down, arrow, t.text_dim);
    egui::Popup::menu(&resp).show(|ui| {
        for (value, label, tip) in items {
            let r = ui.radio(value == current, *label);
            let r = if tip.is_empty() { r } else { r.on_hover_text(*tip) };
            if r.clicked() {
                changed |= *current != *value;
                *current = *value;
                ui.close();
            }
        }
    });
    changed
}

/// A choice between a few things, shown side by side. Returns true when another was chosen.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, items: &[(T, &str, &str)], current: &mut T) -> bool {
    let t = tokens();
    let font = FontId::proportional(12.0);
    let widths = segments(ui, items);
    let total: f32 = widths.iter().sum();
    // Too narrow for every word: share what there is.
    let k = ((ui.available_width() - 4.0) / total).min(1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(total * k + 4.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(t.radius), t.field);
    let mut x = rect.left() + 2.0;
    let mut changed = false;
    for ((value, label, tip), w) in items.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(w * k, 20.0));
        x += w * k;
        let on = *current == *value;
        let resp = ui.interact(r, ui.scope_id().with(("segment", *label)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *label));
        if on {
            ui.painter().rect_filled(r, CornerRadius::same(t.radius_sm), t.pressed);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(t.radius_sm), t.hover);
        }
        let ink = if on { t.text } else { t.text_dim };
        let g = fit_text(ui, label, font.clone(), ink, r.width() - 6.0);
        ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
        let resp = if tip.is_empty() { resp } else { resp.on_hover_text(*tip) };
        if resp.clicked() && !on {
            *current = *value;
            changed = true;
        }
    }
    changed
}

/// A thin rail, filled up to the knob. Arrow keys step it when it has focus (with Shift, ten
/// steps). `log` spaces the rail by ratios. `mark` is the value the setting started at: a small
/// tick on the rail.
pub fn slider(ui: &mut Ui, value: &mut f64, range: RangeInclusive<f64>, log: bool, width: f32, mark: Option<f64>, label: &str) -> Response {
    let t = tokens();
    let (lo, hi) = (*range.start(), *range.end());
    let log = log && lo > 0.0 && hi > lo;
    let to_t = |v: f64| -> f64 {
        let k = if log { (v.max(lo) / lo).ln() / (hi / lo).ln() } else { (v - lo) / (hi - lo).max(f64::EPSILON) };
        k.clamp(0.0, 1.0)
    };
    let from_t = |k: f64| -> f64 { if log { lo * (hi / lo).powf(k) } else { lo + (hi - lo) * k } };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width.max(40.0), 16.0), Sense::click_and_drag());
    let knob = 5.5;
    let rail = Rect::from_min_max(pos2(rect.left() + knob, rect.center().y - 1.5), pos2(rect.right() - knob, rect.center().y + 1.5));
    if (resp.dragged() || resp.clicked() || resp.drag_started())
        && !resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let k = ((p.x - rail.left()) / rail.width()).clamp(0.0, 1.0) as f64;
        let mut v = from_t(k);
        // Near where it started, it settles there.
        if let Some(m) = mark
            && ((to_t(m) - k).abs() as f32) * rail.width() < 3.0
        {
            v = m;
        }
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
        resp.request_focus();
    }
    if resp.has_focus() {
        let (left, right, shift) =
            ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.modifiers.shift));
        if left || right {
            let step = if shift { 0.1 } else { 0.01 };
            let k = (to_t(*value) + if right { step } else { -step }).clamp(0.0, 1.0);
            *value = from_t(k);
            resp.mark_changed();
        }
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let enabled = ui.is_enabled();
        let x_of = |v: f64| rail.left() + rail.width() * to_t(v) as f32;
        let x = x_of(*value);
        // From the middle when the setting goes both ways.
        let zero = if lo < 0.0 && hi > 0.0 { x_of(0.0) } else { rail.left() };
        p.rect_filled(rail, 1.5, t.field_border);
        let fill = Rect::from_min_max(pos2(x.min(zero), rail.top()), pos2(x.max(zero), rail.bottom()));
        p.rect_filled(fill, 1.5, if enabled { t.accent } else { t.text_faint });
        if let Some(m) = mark {
            let mx = x_of(m);
            p.rect_filled(Rect::from_center_size(pos2(mx, rail.center().y), vec2(1.5, 8.0)), 0.0, t.text_faint);
        }
        let c = pos2(x, rect.center().y);
        let r = if resp.hovered() || resp.dragged() { knob + 0.5 } else { knob };
        p.circle(c, r, if enabled { Color32::from_gray(240) } else { t.text_faint }, Stroke::new(1.0, Color32::from_gray(30)));
        if resp.has_focus() {
            p.circle_stroke(c, r + 2.0, Stroke::new(1.5, t.accent));
        }
    }
    let shown = *value;
    resp.widget_info(|| egui::WidgetInfo::slider(true, shown, label));
    resp
}

/// The number of a setting, to drag or type: shares show as percentages.
pub fn number_field(ui: &mut Ui, spec: &ParamSpec, x: &mut f64, width: f32) -> Response {
    let (lo, hi) = spec.range().unwrap_or((0.0, 1.0));
    let suffix = spec.kind_unit();
    let share = is_share(spec);
    let whole = matches!(spec.kind, ParamKind::Int { .. });
    let decimals = if whole || share || hi - lo >= 50.0 { 0 } else { 2 };
    let field = egui::DragValue::new(x)
        .range(lo..=hi)
        .speed((hi - lo).abs() / 300.0)
        .custom_formatter(move |v, _| if share { format!("{:.0}%", v * 100.0) } else { format!("{v:.decimals$}{suffix}") })
        .custom_parser(move |s| {
            let s = s.trim().trim_end_matches(suffix.trim()).trim_end_matches('%').trim().replace(',', ".");
            s.parse::<f64>().ok().map(|v| if share { v / 100.0 } else { v })
        });
    let r = ui
        .scope(|ui| {
            let t = tokens();
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_stroke = Stroke::NONE;
            w.hovered.weak_bg_fill = t.field;
            ui.spacing_mut().button_padding = vec2(4.0, 1.0);
            ui.spacing_mut().interact_size.y = 18.0;
            ui.add_sized([width, 18.0], field)
        })
        .inner;
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(tr(&spec.name)));
    if whole {
        *x = x.round();
    }
    r
}

/// What the small diamond of a setting says: whether it is a control, or follows one.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Marker {
    /// No diamond (the setting cannot be a control here).
    #[default]
    None,
    /// It could become a control.
    Free,
    /// It follows the control of this name.
    Follows(String),
    /// Not a setting but a control itself: a menu of what can be done with it.
    Menu,
}

/// One setting as a row.
#[derive(Debug)]
pub struct Row<'a> {
    pub spec: &'a ParamSpec,
    pub name: &'a str,
    pub value: &'a Value,
    /// What it was before the person changed it; the reset dot shows when it differs.
    pub original: Option<&'a Value>,
    pub marker: Marker,
}

/// What a person did to a row.
#[derive(Debug, Default)]
pub struct RowResponse {
    pub set: Option<Value>,
    pub reset: bool,
    pub marker: Option<Response>,
    /// The pointer is on the row.
    pub hovered: bool,
    /// The row's name, for a menu.
    pub label: Option<Response>,
}

/// Whether two values look the same to a person.
pub fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(a), Value::Num(b)) => (a - b).abs() <= 1e-4 * (1.0 + a.abs()),
        (Value::Color(a), Value::Color(b)) => a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.003),
        _ => a == b,
    }
}

/// A setting: its name, its value, and (for a number) a slider under both. A dot by the value
/// puts it back to what it was.
pub fn setting(ui: &mut Ui, row: &Row<'_>, salt: impl std::hash::Hash + std::fmt::Debug) -> RowResponse {
    let t = tokens();
    let mut out = RowResponse::default();
    let numeric = row.spec.is_linkable();
    let start = ui.cursor().min;
    let width = ui.available_width();
    let changed = row.original.is_some_and(|o| !same_value(o, row.value));
    ui.push_id((&row.spec.key, salt), |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
        ui.horizontal(|ui| {
            ui.set_min_height(18.0);
            let right = if row.marker == Marker::None { 0.0 } else { 18.0 };
            let value_w = if numeric { 58.0 } else { 96.0 };
            let name_w = (width - value_w - right - 26.0).max(40.0);
            let (r, label) = ui.allocate_exact_size(vec2(name_w, 18.0), Sense::click());
            text_at(ui, r.left_center(), row.name, FontId::proportional(12.0), t.text, name_w);
            let label = if row.spec.help.is_empty() { label } else { label.on_hover_text(tr(&row.spec.help)) };
            out.label = Some(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if row.marker != Marker::None {
                    let (icon, weight, tip) = match &row.marker {
                        Marker::Follows(c) => (Icon::DiamondFull, Weight::On, trf("Follows the control “{name}”", &[("name", c)])),
                        Marker::Menu => (Icon::Dots, Weight::Faint, trf("Change the control “{name}”", &[("name", row.name)])),
                        _ => (Icon::Diamond, Weight::Faint, trf("Make a control of “{name}”", &[("name", row.name)])),
                    };
                    out.marker = Some(icons::button(ui, icon, 16.0, &tip, weight));
                }
                match &row.spec.kind {
                    ParamKind::Number { .. } | ParamKind::Int { .. } => {
                        let mut x = row.value.as_f64().unwrap_or(0.0);
                        if number_field(ui, row.spec, &mut x, value_w).changed() {
                            out.set = Some(Value::Num(x));
                        }
                    }
                    ParamKind::Bool { .. } => {
                        let mut on = matches!(row.value, Value::Bool(true));
                        if switch(ui, &mut on, row.name).changed() {
                            out.set = Some(Value::Bool(on));
                        }
                    }
                    ParamKind::Choice { options, .. } => {
                        let now = match row.value {
                            Value::Text(t) => t.clone(),
                            _ => options.first().cloned().unwrap_or_default(),
                        };
                        egui::ComboBox::from_id_salt("choice")
                            .width(value_w + 18.0)
                            .selected_text(crate::panels::choice_label(&now))
                            .show_ui(ui, |ui| {
                                menu_room(ui);
                                for o in options {
                                    if ui.selectable_label(*o == now, crate::panels::choice_label(o)).clicked() {
                                        out.set = Some(Value::Text(o.clone()));
                                    }
                                }
                            });
                    }
                    ParamKind::Color { .. } => {
                        let mut c = match row.value {
                            Value::Color(c) => *c,
                            _ => [0.5; 3],
                        };
                        ui.spacing_mut().interact_size = vec2(44.0, 18.0);
                        let r = ui.color_edit_button_rgb(&mut c);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, row.name));
                        if r.changed() {
                            out.set = Some(Value::Color(c));
                        }
                    }
                }
                if changed && let Some(o) = row.original {
                    let tip = trf("Back to {value}", &[("value", &show_value(row.spec, o))]);
                    let (r, resp) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", row.name, tip)));
                    let hot = resp.hovered();
                    if hot {
                        icons::paint(ui.painter(), Icon::Reset, Rect::from_center_size(r.center(), Vec2::splat(13.0)), t.text);
                    } else {
                        ui.painter().circle_filled(r.center(), 2.6, t.accent);
                    }
                    out.reset = resp.on_hover_text(tip).clicked();
                }
            });
        });
        if let (true, Some((lo, hi))) = (numeric, row.spec.range()) {
            let mut x = row.value.as_f64().unwrap_or(lo);
            let log = matches!(row.spec.kind, ParamKind::Number { scale: Scale::Log, .. });
            let mark = row.original.and_then(Value::as_f64);
            let s = slider(ui, &mut x, lo..=hi, log, width, mark, row.name);
            if s.changed() {
                let whole = matches!(row.spec.kind, ParamKind::Int { .. });
                out.set = Some(Value::Num(if whole { x.round() } else { x }));
            }
            if s.double_clicked() {
                out.set = None;
                out.reset = changed;
            }
        }
    });
    let area = Rect::from_min_max(start, pos2(start.x + width, ui.cursor().min.y));
    out.hovered = ui.rect_contains_pointer(area);
    ui.add_space(if numeric { 4.0 } else { 6.0 });
    out
}

/// An on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let t = tokens();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(28.0, 16.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let now = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, now, name));
    let k = ui.ctx().animate_bool(resp.id, now);
    let fill = if now { t.accent } else { t.field_border };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().circle_filled(pos2(egui::lerp(rect.left() + 8.0..=rect.right() - 8.0, k), rect.center().y), 5.5, Color32::from_gray(242));
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 10.0, Stroke::new(1.5, t.accent), StrokeKind::Outside);
    }
    resp
}

/// A section that opens and closes, with an optional note on the right. Returns whether it is
/// open.
pub fn section(ui: &mut Ui, title: &str, note: &str, open_at_first: bool) -> bool {
    let t = tokens();
    let id = ui.scope_id().with(("section", title));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, open_at_first));
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, title));
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    let ink = if resp.hovered() { t.text } else { t.text_dim };
    let arrow = Rect::from_center_size(pos2(rect.left() + 6.0, rect.center().y), Vec2::splat(12.0));
    icons::paint(ui.painter(), if open { Icon::Down } else { Icon::Right }, arrow, ink);
    let g = fit_text(ui, note, FontId::proportional(10.5), t.text_faint, rect.width() * 0.5);
    let room = rect.width() - g.size().x - 24.0;
    ui.painter().galley(pos2(rect.right() - g.size().x, rect.center().y - g.size().y / 2.0), g, t.text_faint);
    text_at(ui, pos2(rect.left() + 16.0, rect.center().y), title, theme::semibold(11.5), ink, room);
    open
}

/// A plain section title.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).font(theme::semibold(11.5)).color(tokens().text_dim));
}

/// A small rounded tag that can be switched (a filter).
pub fn chip(ui: &mut Ui, text: &str, on: bool, color: Option<Color32>) -> Response {
    let t = tokens();
    let dot = if color.is_some() { 11.0 } else { 0.0 };
    let g = fit_text(ui, text, FontId::proportional(11.0), Color32::PLACEHOLDER, ui.max_rect().width() - 16.0 - dot);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0 + dot, 20.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    let (fill, line, ink) = match (on, resp.hovered()) {
        (true, _) => (theme::fade(t.accent, 0.28), t.accent, t.text),
        (false, true) => (t.hover, t.field_border, t.text),
        (false, false) => (Color32::TRANSPARENT, t.field_border, t.text_dim),
    };
    ui.painter().rect(rect, 10.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    if let Some(c) = color {
        ui.painter().circle_filled(pos2(rect.left() + 11.0, rect.center().y), 3.5, c);
    }
    ui.painter().galley(pos2(rect.left() + 8.0 + dot, rect.center().y - g.size().y / 2.0), g, ink);
    resp
}

/// A small coloured word.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(10.5), color);
    let (rect, resp) = ui.allocate_exact_size(g.size() + vec2(12.0, 5.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, theme::fade(color, 0.18));
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    resp
}

/// A button that looks like a field: a magnifier, what it does, and its shortcut at the end.
pub fn search_button(ui: &mut Ui, text: &str, shortcut: &str) -> Response {
    let t = tokens();
    let words = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(12.0), t.text_dim);
    let keys = ui.painter().layout_no_wrap(shortcut.to_owned(), FontId::proportional(11.0), t.text_dim);
    let edge = 10.0;
    let start = edge + 13.0 + 7.0;
    let w = start + words.size().x + 22.0 + keys.size().x + edge;
    let (rect, resp) = ui.allocate_exact_size(vec2(w.max(176.0), 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    let hot = resp.hovered() || resp.has_focus();
    let line = Stroke::new(1.0, if resp.has_focus() { t.accent } else { t.field_border });
    ui.painter().rect(rect, CornerRadius::same(t.radius), if hot { t.hover } else { t.field }, line, StrokeKind::Inside);
    let icon = Rect::from_center_size(pos2(rect.left() + edge + 6.5, rect.center().y), Vec2::splat(13.0));
    icons::paint(ui.painter(), Icon::Search, icon, if hot { t.text } else { t.text_dim });
    let middle = |g: &egui::Galley| rect.center().y - g.size().y / 2.0;
    ui.painter().galley(pos2(rect.left() + start, middle(&words)), words, t.text_dim);
    ui.painter().galley(pos2(rect.right() - edge - keys.size().x, middle(&keys)), keys, t.text_dim);
    resp
}

/// What a text field offers on a right click: cut, copy, paste and select all. `secret` text can
/// be pasted, but not taken out. Call it right after the field was drawn, with what it holds.
pub fn edit_menu(ui: &Ui, field: &Response, text: &mut String, secret: bool) {
    // One menu at a time: inside a menu, a second one would close the first.
    if egui::containers::menu::is_in_menu(ui) || !ui.is_enabled() {
        return;
    }
    let ctx = ui.ctx();
    let slot = field.id.with("edit-menu");
    let open = field.context_menu_opened();
    let pressed = field.contains_pointer() && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
    let len = text.chars().count();
    let select = |range: std::ops::Range<usize>| {
        let mut st = egui::TextEdit::load_state(ctx, field.id).unwrap_or_default();
        let at = |i: usize| egui::text::CCursor::new(i.min(len));
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(at(range.start), at(range.end))));
        st.store(ctx, field.id);
        field.request_focus();
    };
    // The field takes a right press for the start of a new selection: what was selected before
    // it is what the menu is about.
    let kept = ui.data(|d| d.get_temp::<std::ops::Range<usize>>(slot)).unwrap_or(len..len);
    if pressed && !kept.is_empty() {
        select(kept.clone());
    } else if field.has_focus() && !open {
        let now = egui::TextEdit::load_state(ctx, field.id).and_then(|s| s.cursor.char_range());
        if let Some(now) = now {
            let r = now.as_sorted_char_range();
            ui.data_mut(|d| d.insert_temp(slot, r.start.0..r.end.0));
        }
    } else if !open && !pressed {
        ui.data_mut(|d| d.remove::<std::ops::Range<usize>>(slot));
    }
    field.context_menu(|ui| {
        let key = |k| ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k));
        let (x, c, v, a) = (key(egui::Key::X), key(egui::Key::C), key(egui::Key::V), key(egui::Key::A));
        let part: String = text.chars().skip(kept.start).take(kept.len()).collect();
        let some = !part.is_empty() && !secret;
        if menu_line(ui, None, tr("Cut"), &x, some).clicked() {
            *text = text.chars().take(kept.start).chain(text.chars().skip(kept.end)).collect();
            ui.ctx().copy_text(part.clone());
            select(kept.start..kept.start);
            ui.close();
        }
        if menu_line(ui, None, tr("Copy"), &c, some).clicked() {
            ui.ctx().copy_text(part.clone());
            select(kept.clone());
            ui.close();
        }
        if menu_line(ui, None, tr("Paste"), &v, true).clicked() {
            select(kept.clone());
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ui.close();
        }
        ui.separator();
        if menu_line(ui, None, tr("Select All"), &a, len > 0).clicked() {
            select(0..len);
            ui.close();
        }
    });
}

/// A search field with a magnifier and a clear button.
pub fn search(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let t = tokens();
    let r = ui.add_sized(
        [width, 24.0],
        egui::TextEdit::singleline(text).hint_text(RichText::new(hint).color(t.text_faint)).margin(egui::Margin {
            left: 24,
            right: 20,
            top: 4,
            bottom: 4,
        }),
    );
    edit_menu(ui, &r, text, false);
    let mag = Rect::from_center_size(pos2(r.rect.left() + 12.0, r.rect.center().y), Vec2::splat(12.0));
    icons::paint(ui.painter(), Icon::Search, mag, t.text_faint);
    if !text.is_empty() {
        let x = Rect::from_center_size(pos2(r.rect.right() - 11.0, r.rect.center().y), Vec2::splat(16.0));
        if icons::button_at(ui, r.id.with("clear"), Icon::Close, x, tr("Clear the search"), Weight::Normal).clicked() {
            text.clear();
        }
    }
    r
}

/// Draws a picture to cover `rect`, cropped rather than stretched, with rounded corners.
pub fn cover(p: &egui::Painter, tex: &TextureHandle, rect: Rect, radius: u8, tint: Color32) {
    cover_in(p, tex, rect, CornerRadius::same(radius), tint);
}

/// The same with corners of their own.
pub fn cover_in(p: &egui::Painter, tex: &TextureHandle, rect: Rect, radius: CornerRadius, tint: Color32) {
    let s = tex.size_vec2();
    if s.x < 1.0 || s.y < 1.0 || rect.width() < 1.0 || rect.height() < 1.0 {
        return;
    }
    let k = (rect.width() / s.x).max(rect.height() / s.y);
    let part = vec2(rect.width() / (s.x * k), rect.height() / (s.y * k));
    let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
    p.add(egui::epaint::RectShape::filled(rect, radius, tint).with_texture(tex.id(), uv));
}

/// A picture of something, or a quiet placeholder until it is there.
pub fn thumb(ui: &Ui, tex: Option<&TextureHandle>, rect: Rect, radius: u8, dim: bool) {
    let t = tokens();
    match tex {
        Some(tex) => cover(ui.painter(), tex, rect, radius, if dim { Color32::from_white_alpha(80) } else { Color32::WHITE }),
        None => {
            ui.painter().rect_filled(rect, CornerRadius::same(radius), t.field);
        }
    }
}

/// Slow at both ends: `x` from 0 to 1.
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// `after` over `before`, up to `split` of the width (0: all before, 1: all after), with a line
/// where they meet. Both fill `rect`.
pub fn reveal(p: &egui::Painter, before: &TextureHandle, after: &TextureHandle, rect: Rect, radius: u8, split: f32) {
    cover(p, before, rect, radius, Color32::WHITE);
    let x = rect.left() + rect.width() * split;
    let part = Rect::from_min_max(rect.min, pos2(x, rect.bottom()));
    cover(&p.with_clip_rect(part.intersect(p.clip_rect())), after, rect, radius, Color32::WHITE);
    if split > 0.0 && split < 1.0 {
        p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.5, theme::fade(Color32::WHITE, 0.9)));
    }
}

/// A darkening from clear at the top of `rect` to `alpha` at its bottom, for words on pictures.
pub fn scrim(p: &egui::Painter, rect: Rect, alpha: f32) {
    let mut m = egui::Mesh::default();
    let (top, low) = (Color32::TRANSPARENT, Color32::from_black_alpha((alpha * 255.0) as u8));
    for (at, c) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), low), (rect.left_bottom(), low)] {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
}

/// The same with round lower corners, for cards.
pub fn scrim_round(p: &egui::Painter, rect: Rect, alpha: f32, radius: u8) {
    let r = f32::from(radius);
    let at = |y: f32| Color32::from_black_alpha((alpha * 255.0 * ((y - rect.top()) / rect.height()).clamp(0.0, 1.0)) as u8);
    let mut pts = vec![rect.left_top(), rect.right_top()];
    for (c, from) in [(pos2(rect.right() - r, rect.bottom() - r), 0.0f32), (pos2(rect.left() + r, rect.bottom() - r), 0.25)] {
        pts.extend((0..=8).map(|i| c + Vec2::angled((from + 0.25 * i as f32 / 8.0) * std::f32::consts::TAU) * r));
    }
    let mut m = egui::Mesh::default();
    for q in &pts {
        m.colored_vertex(*q, at(q.y));
    }
    for i in 1..pts.len() as u32 - 1 {
        m.add_triangle(0, i, i + 1);
    }
    p.add(m);
}

/// The strength bar of a block: how much of the picture it changes, from nothing to all of it.
pub fn impact_bar(ui: &Ui, rect: Rect, impact: Option<f32>, on: bool) {
    let t = tokens();
    let r = rect.height() / 2.0;
    ui.painter().rect_filled(rect, r, theme::fade(Color32::WHITE, 0.13));
    if let Some(k) = impact.filter(|_| on) {
        let w = (rect.width() * k.clamp(0.0, 1.0)).max(rect.height());
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), r, t.ok);
    }
}

/// Words in the middle of an empty view.
pub fn empty(ui: &mut Ui, title: &str, text: &str) {
    let t = tokens();
    ui.add_space((ui.available_height() * 0.28).min(90.0));
    ui.vertical_centered(|ui| {
        ui.set_max_width(320.0);
        ui.label(RichText::new(title).font(theme::semibold(14.0)).color(t.text));
        ui.label(RichText::new(text).color(t.text_dim));
    });
}

/// A thin vertical divider for bars.
pub fn bar_divider(ui: &mut Ui) {
    let t = tokens();
    let (r, _) = ui.allocate_exact_size(Vec2::new(9.0, 18.0), Sense::hover());
    ui.painter().line_segment([r.center_top(), r.center_bottom()], Stroke::new(1.0, t.field_border));
}

/// Where the words of a menu line start, after its icon.
const MENU_ICON: f32 = 28.0;

/// A line of a menu with an icon, and a shortcut on the right.
pub fn menu_line(ui: &mut Ui, icon: Option<Icon>, text: &str, shortcut: &str, enabled: bool) -> Response {
    let t = tokens();
    let enabled = enabled && ui.is_enabled();
    let ink = if enabled { t.text } else { t.text_faint };
    let font = FontId::proportional(12.0);
    let words = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), ink);
    let keys = ui.painter().layout_no_wrap(shortcut.to_owned(), font, if enabled { t.text_dim } else { t.text_faint });
    let keys_w = if shortcut.is_empty() { 0.0 } else { keys.size().x + 24.0 };
    let start = if icon.is_some() { MENU_ICON } else { 10.0 };
    let need = start + words.size().x + keys_w + 10.0;
    // At least: every line of a menu is as wide as the widest.
    let (rect, r) = ui.allocate_at_least(vec2(need.max(170.0), 24.0), if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    if enabled && (r.hovered() || r.has_focus()) {
        ui.painter().rect_filled(rect, CornerRadius::same(t.radius_sm), t.hover);
    }
    let middle = |g: &egui::Galley| rect.center().y - g.size().y / 2.0;
    if let Some(i) = icon {
        let at = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), Vec2::splat(13.0));
        icons::paint(ui.painter(), i, at, if enabled { t.icon } else { t.text_faint });
    }
    ui.painter().galley(pos2(rect.left() + start, middle(&words)), words, ink);
    if !shortcut.is_empty() {
        ui.painter().galley(pos2(rect.right() - 10.0 - keys.size().x, middle(&keys)), keys, ink);
    }
    r
}

/// Gives egui's own menu lines the room around their words that [`menu_line`] has. To be called
/// first in every menu and list that is made of them.
pub fn menu_room(ui: &mut Ui) {
    ui.spacing_mut().button_padding = vec2(10.0, 2.0);
}

/// A quiet line that says something, above the lines of a menu that do something.
pub fn menu_note(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(RichText::new(text).small().color(tokens().text_dim));
    });
}

/// A line of a menu that opens another one, in line with the lines that have an icon.
pub fn menu_more(ui: &mut Ui, text: &str, body: impl FnOnce(&mut Ui)) {
    let gap = ui.spacing().icon_spacing;
    let room = MENU_ICON - ui.spacing().button_padding.x - gap;
    ui.menu_button((egui::Atom::custom(egui::IdSalt::new("icon"), vec2(room, 1.0)), text), body);
}

/// A label on a picture, on more than one line where the view is narrower than its words.
pub fn caption(p: &egui::Painter, at: Pos2, align: Align2, text: &str) {
    let room = (p.clip_rect().width() - 34.0).max(60.0);
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(11.5), Color32::WHITE, room);
    job.halign = align.x();
    let g = p.layout_job(job);
    let r = align.anchor_size(at, g.size()).expand2(Vec2::new(7.0, 4.0));
    p.rect_filled(r, 5.0, theme::fade(Color32::BLACK, 0.6));
    // Lines that are centered or end at the right are laid out around that line, not from the left.
    p.galley(r.min + Vec2::new(7.0, 4.0) - g.rect.min.to_vec2(), g, Color32::WHITE);
}

/// A name that can be edited in place: looks like a label until pointed at. Returns the new name
/// once the person is done (Enter, or clicking elsewhere); Escape keeps the old one.
pub fn name_field(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    now: &str,
    hint: &str,
    font: FontId,
    width: f32,
) -> Option<String> {
    let t = tokens();
    let id = ui.scope_id().with(("name", salt));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| now.to_owned());
    // The field reaches a little to the left, so that its words line up with what is under them.
    let (room, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(room.with_min_x(room.left() - 4.0)));
    let v = field.visuals_mut();
    v.text_edit_bg_color = Some(Color32::TRANSPARENT);
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.field_border);
    let r = field
        .add_sized(
            [width + 4.0, 24.0],
            egui::TextEdit::singleline(&mut text)
                .id(id.with("edit"))
                .font(font)
                .hint_text(RichText::new(hint).color(t.text_faint))
                .margin(egui::Margin::symmetric(4, 3)),
        )
        .on_hover_text(tr("Click to rename"));
    edit_menu(ui, &r, &mut text, false);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        let text = text.trim();
        if !text.is_empty() && text != now && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            return Some(text.to_owned());
        }
    }
    None
}
