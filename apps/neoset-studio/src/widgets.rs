//! Controls drawn the way PhotoCraft draws them: panel tab strips, pill buttons, thin sliders
//! with a round white knob, and frameless icon buttons. Colours and sizes come from the theme.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, UiBuilder, Vec2};

use crate::theme::tokens;

/// Height of a panel's tab strip.
pub const TAB_STRIP_H: f32 = 26.0;
/// Inner margin of a panel's body.
pub const PANEL_MARGIN: i8 = 8;

/// A panel's tab strip: the tabs on the strip colour, the chosen one in the panel's colour, and
/// the panel menu (≡) on the right when `menu` is given. Returns true when a tab was chosen.
pub fn tab_strip<T: PartialEq + Copy>(ui: &mut Ui, tabs: &[(T, &str)], current: &mut T, menu: Option<&mut dyn FnMut(&mut Ui)>) -> bool {
    let t = tokens();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), TAB_STRIP_H), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, t.tab_strip);
    let mut x = rect.min.x;
    let mut chosen = false;
    for (value, label) in tabs {
        let active = *current == *value;
        let font = FontId::proportional(12.0);
        let g = ui.painter().layout_no_wrap((*label).to_owned(), font, t.text);
        let r = Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(g.size().x + 24.0, TAB_STRIP_H));
        let resp = ui.interact(r, ui.scope_id().with(("tab", *label)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, *label));
        if active {
            ui.painter().rect_filled(r, 0.0, t.chrome);
        }
        let ink = if active {
            t.text
        } else if resp.hovered() {
            t.text_dim
        } else {
            t.text_faint
        };
        ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
        if resp.clicked() && !active {
            *current = *value;
            chosen = true;
        }
        x = r.max.x;
    }
    if let Some(menu) = menu {
        let r = Rect::from_min_size(Pos2::new(rect.max.x - 30.0, rect.min.y), Vec2::new(26.0, TAB_STRIP_H));
        // A child that takes no room in the panel: the strip has already taken it.
        let mut child =
            ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)));
        child.style_mut().visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        child.style_mut().visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        child.menu_button(RichText::new("≡").color(t.text_dim), |ui| menu(ui)).response.on_hover_text(crate::i18n::tr("Panel menu"));
    }
    chosen
}

/// The body of a panel, below its tab strip.
pub fn panel_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new().inner_margin(egui::Margin::same(PANEL_MARGIN)).show(ui, add).inner
}

/// A pill button with an outline (PhotoCraft's secondary dialog and panel buttons).
pub fn pill(ui: &mut Ui, text: impl Into<String>) -> Response {
    let t = tokens();
    ui.add(
        egui::Button::new(RichText::new(text.into()).color(t.text))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, t.text_dim))
            .corner_radius(CornerRadius::same(255))
            .min_size(Vec2::new(0.0, 24.0)),
    )
}

/// A filled accent pill (the one button that does what a dialog or panel is for).
pub fn pill_primary(ui: &mut Ui, text: impl Into<String>) -> Response {
    let t = tokens();
    ui.add(
        egui::Button::new(RichText::new(text.into()).color(t.accent_text))
            .fill(t.accent)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(255))
            .min_size(Vec2::new(0.0, 24.0)),
    )
}

/// A frameless icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, glyph: &str, tip: &str) -> Response {
    let t = tokens();
    ui.add(egui::Button::new(RichText::new(glyph).color(t.icon)).frame_when_inactive(false).min_size(Vec2::splat(22.0))).on_hover_text(tip)
}

/// A PhotoCraft slider: a thin rail, filled up to the knob, and a round white knob with a dark
/// ring. Arrow keys step it when it has focus (with Shift, ten steps). `log` spaces the rail by
/// ratios (needs a positive lowest value).
pub fn slider(ui: &mut Ui, value: &mut f64, range: RangeInclusive<f64>, log: bool, width: f32, label: &str) -> Response {
    let t = tokens();
    let (lo, hi) = (*range.start(), *range.end());
    let log = log && lo > 0.0 && hi > lo;
    let to_t = |v: f64| -> f64 {
        let k = if log { (v.max(lo) / lo).ln() / (hi / lo).ln() } else { (v - lo) / (hi - lo).max(f64::EPSILON) };
        k.clamp(0.0, 1.0)
    };
    let from_t = |k: f64| -> f64 { if log { lo * (hi / lo).powf(k) } else { lo + (hi - lo) * k } };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width.max(40.0), 20.0), Sense::click_and_drag());
    let knob = 6.0;
    let rail = Rect::from_min_max(
        Pos2::new(rect.left() + knob + 1.0, rect.center().y - 1.5),
        Pos2::new(rect.right() - knob - 1.0, rect.center().y + 1.5),
    );
    if (resp.dragged() || resp.clicked() || resp.drag_started())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let k = ((p.x - rail.left()) / rail.width()).clamp(0.0, 1.0) as f64;
        let v = from_t(k);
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
        let x = rail.left() + rail.width() * to_t(*value) as f32;
        let enabled = ui.is_enabled();
        p.rect_filled(rail, 1.5, t.field_border);
        p.rect_filled(Rect::from_min_max(rail.min, Pos2::new(x, rail.max.y)), 1.5, if enabled { t.text_dim } else { t.text_faint });
        let c = Pos2::new(x, rect.center().y);
        let fill = if enabled { Color32::from_gray(238) } else { t.text_faint };
        p.circle(c, knob, fill, Stroke::new(1.0, Color32::from_gray(40)));
        if resp.has_focus() {
            p.circle_stroke(c, knob + 2.5, Stroke::new(1.5, t.accent));
        }
    }
    let shown = *value;
    resp.widget_info(|| egui::WidgetInfo::slider(true, shown, label));
    resp
}

/// A numeric setting: its range, scale and how it shows.
#[derive(Clone, Copy, Debug)]
pub struct NumberSpec<'a> {
    pub lo: f64,
    pub hi: f64,
    /// What a double-click on the slider puts back, if anything.
    pub default: Option<f64>,
    pub log: bool,
    /// How many decimals the field shows.
    pub decimals: usize,
    pub suffix: &'a str,
    pub label: &'a str,
}

/// A slider with its number field, as PhotoCraft lays out a numeric setting. Double-click the
/// slider to put it back to its default. Returns true when the person changed the value.
pub fn number(ui: &mut Ui, x: &mut f64, spec: NumberSpec<'_>) -> bool {
    let NumberSpec { lo, hi, default, log, decimals, suffix, label } = spec;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let w = ui.spacing().slider_width;
        let s = slider(ui, x, lo..=hi, log, w, label);
        changed |= s.changed();
        if let Some(d) = default {
            if s.double_clicked() && *x != d {
                *x = d;
                changed = true;
            }
            let shown = format!("{:.*}{suffix}", decimals, d);
            s.on_hover_text(crate::i18n::trf("Double-click to reset to {value}", &[("value", &shown)]));
        }
        let speed = (hi - lo).abs() / 300.0;
        let field = egui::DragValue::new(x).range(lo..=hi).speed(speed).max_decimals(decimals).min_decimals(decimals.min(1)).suffix(suffix);
        changed |= ui.add_sized([58.0 + 6.0 * suffix.chars().count() as f32, 22.0], field).changed();
    });
    changed
}

/// A small coloured dot.
pub fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, color);
}

/// A thin vertical divider for bars (the options bar, the status bar).
pub fn bar_divider(ui: &mut Ui) {
    let t = tokens();
    let h = ui.available_height().min(20.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(9.0, h), Sense::hover());
    ui.painter().line_segment([Pos2::new(r.center().x, r.top()), Pos2::new(r.center().x, r.bottom())], Stroke::new(1.0, t.separator));
}
