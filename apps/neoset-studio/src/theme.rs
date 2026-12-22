//! Theme tokens: every colour and size the panels use, in one place.
//!
//! The studio wears PhotoCraft's own "Pro" look, so it feels like part of the app it works for:
//! the same two dark interface brightnesses (Dark and Medium Gray), the
//! same flat panels with tab strips, blue accent, pill buttons, Inter for words and JetBrains Mono
//! for numbers. The values are those PhotoCraft's theme uses for its Pro palettes. NeoSet adds
//! only what PhotoCraft has no token for: the colours of the operation families, a green for
//! "done" and the LINXEN magenta of its mark.

use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Stroke, TextStyle, Vec2};
use neodag::Category;

/// The interface brightness (PhotoCraft's Pro palettes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Brightness {
    /// #535353 panels: PhotoCraft's default.
    MediumGray,
    /// #323232 panels: the studio's default, as the picture and its thumbnails stand out more.
    #[default]
    Dark,
}

impl Brightness {
    pub const ALL: [Brightness; 2] = [Brightness::MediumGray, Brightness::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Brightness::MediumGray => "Medium Gray",
            Brightness::Dark => "Dark",
        }
    }

    /// The name used in the settings file and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Brightness::MediumGray => "medium",
            Brightness::Dark => "dark",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Brightness::ALL.into_iter().find(|b| b.key() == key)
    }
}

/// The studio's colours and radii.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    /// Menu bar, options bar, panels.
    pub chrome: Color32,
    /// Around the picture, and behind the stack and the graph.
    pub canvas: Color32,
    /// The gaps between docked panels.
    pub dock: Color32,
    /// Cards on a panel (paths in the inspector).
    pub card: Color32,
    pub card_border: Color32,
    /// Text fields, number fields, dropdowns.
    pub field: Color32,
    pub field_border: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub text: Color32,
    /// Secondary words: summaries, units, captions.
    pub text_dim: Color32,
    /// Hints and disabled words.
    pub text_faint: Color32,
    pub icon: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub separator: Color32,
    /// The strip behind a panel's tabs.
    pub tab_strip: Color32,
    /// A selected row of a list.
    pub row_selected: Color32,
    pub danger: Color32,
    pub warning: Color32,
    /// Done, added, yours.
    pub ok: Color32,
    /// The LINXEN magenta: the mark, and what is marked.
    pub brand: Color32,
    pub radius_sm: u8,
    pub radius: u8,
    pub radius_lg: u8,
}

const fn gray(v: u8) -> Color32 {
    Color32::from_rgb(v, v, v)
}

const DARK: Tokens = Tokens {
    chrome: gray(50),
    canvas: gray(40),
    dock: gray(30),
    card: gray(50),
    card_border: gray(30),
    field: gray(36),
    field_border: gray(74),
    hover: gray(66),
    pressed: gray(78),
    text: gray(222),
    text_dim: gray(178),
    text_faint: gray(128),
    icon: gray(200),
    accent: Color32::from_rgb(55, 142, 240),
    accent_text: Color32::WHITE,
    separator: gray(30),
    tab_strip: gray(38),
    row_selected: gray(82),
    danger: Color32::from_rgb(236, 91, 98),
    warning: Color32::from_rgb(232, 176, 70),
    ok: Color32::from_rgb(79, 209, 165),
    brand: Color32::from_rgb(255, 92, 210),
    radius_sm: 3,
    radius: 4,
    radius_lg: 6,
};

const MEDIUM_GRAY: Tokens = Tokens {
    chrome: gray(83),
    dock: gray(66),
    card: gray(83),
    card_border: gray(66),
    field: gray(69),
    field_border: gray(104),
    hover: gray(98),
    pressed: gray(112),
    text: gray(238),
    text_dim: gray(212),
    text_faint: gray(160),
    icon: gray(226),
    separator: gray(62),
    tab_strip: gray(74),
    row_selected: gray(107),
    ..DARK
};

static BRIGHTNESS: AtomicU8 = AtomicU8::new(0);

/// The brightness in use.
pub fn brightness() -> Brightness {
    match BRIGHTNESS.load(Ordering::Relaxed) {
        1 => Brightness::Dark,
        _ => Brightness::MediumGray,
    }
}

/// The tokens of the brightness in use.
pub fn tokens() -> Tokens {
    match brightness() {
        Brightness::MediumGray => MEDIUM_GRAY,
        Brightness::Dark => DARK,
    }
}

/// The colour of a family of operations (genesis category), used on every node and brick.
pub fn category_color(c: Option<Category>) -> Color32 {
    match c {
        Some(Category::Light) => Color32::from_rgb(0xf2, 0xc1, 0x4e),
        Some(Category::Color) => Color32::from_rgb(0xff, 0x5c, 0xa8),
        Some(Category::Stylize) => Color32::from_rgb(0x9b, 0x7b, 0xff),
        Some(Category::Print) => Color32::from_rgb(0xd9, 0xc7, 0xa0),
        Some(Category::Optics) => Color32::from_rgb(0x3f, 0xc8, 0xff),
        Some(Category::Distort) => Color32::from_rgb(0x5b, 0x8c, 0xff),
        Some(Category::Glitch) => Color32::from_rgb(0xff, 0x5a, 0x5f),
        Some(Category::Film) => Color32::from_rgb(0xf0, 0x8a, 0x4b),
        Some(Category::Generate) => Color32::from_rgb(0x4f, 0xd1, 0xa5),
        Some(Category::Cutout) => Color32::from_rgb(0xa9, 0xd8, 0x4e),
        None => Color32::from_rgb(0x8a, 0x8f, 0x98),
    }
}

/// A darker or lighter version of `c` (`k` < 1 darkens).
pub fn shade(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| ((v as f32) * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// `a` with `k` (0..1) of `b` in it.
pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let f = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * k.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// `c` with opacity `a` (0..1).
pub fn fade(c: Color32, a: f32) -> Color32 {
    let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// The semibold face, for headings and the names of things.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Installs the fonts: Inter for words, JetBrains Mono for numbers (PhotoCraft's faces), with
/// egui's own faces behind them for symbols Inter lacks (arrows, pins, eye).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let add = |fonts: &mut egui::FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_owned(), std::sync::Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "Inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add(&mut fonts, "Inter-SemiBold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    add(&mut fonts, "JetBrainsMono", include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"));
    let fallbacks: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono_fallbacks: Vec<String> = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let with = |first: &[&str], rest: &[String], extra: &[String]| -> Vec<String> {
        let mut v: Vec<String> = first.iter().map(|s| (*s).to_owned()).collect();
        for f in rest.iter().chain(extra) {
            if !v.contains(f) {
                v.push(f.clone());
            }
        }
        v
    };
    // Arrows and small symbols (⇄ → ⋯ ↶ ●) live in egui's monospace face: words fall back to it.
    fonts.families.insert(FontFamily::Proportional, with(&["Inter"], &fallbacks, &mono_fallbacks));
    fonts.families.insert(FontFamily::Name("semibold".into()), with(&["Inter-SemiBold", "Inter"], &fallbacks, &mono_fallbacks));
    fonts.families.insert(FontFamily::Monospace, with(&["JetBrainsMono"], &mono_fallbacks, &fallbacks));
    ctx.set_fonts(fonts);
}

/// Applies the tokens of `b` to egui's style, as PhotoCraft does for its Pro palettes.
pub fn apply(ctx: &egui::Context, b: Brightness) {
    BRIGHTNESS.store(b as u8, Ordering::Relaxed);
    let t = tokens();
    let mut v = egui::Visuals::dark();
    v.panel_fill = t.chrome;
    v.window_fill = t.card;
    v.window_stroke = Stroke::new(1.0, t.card_border);
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.card;
    v.code_bg_color = t.field;
    v.override_text_color = Some(t.text);
    v.hyperlink_color = t.accent;
    v.warn_fg_color = t.warning;
    v.error_fg_color = t.danger;
    v.window_corner_radius = CornerRadius::same(t.radius_lg);
    v.menu_corner_radius = CornerRadius::same(t.radius);
    v.window_shadow = egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(150) };
    v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(150) };
    v.selection.bg_fill = t.accent;
    v.selection.stroke = Stroke::new(1.0, t.accent_text);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.striped = false;
    let r = CornerRadius::same(t.radius_sm);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.card;
    w.noninteractive.weak_bg_fill = t.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_dim);
    w.noninteractive.corner_radius = r;
    for (wv, bg, stroke) in [
        (&mut w.inactive, t.field, t.field_border),
        (&mut w.hovered, t.hover, t.field_border),
        (&mut w.active, t.pressed, t.accent),
        (&mut w.open, t.hover, t.field_border),
    ] {
        wv.bg_fill = bg;
        wv.weak_bg_fill = bg;
        wv.bg_stroke = Stroke::new(1.0, stroke);
        wv.fg_stroke = Stroke::new(1.0, t.text);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(10.5)),
            (TextStyle::Body, FontId::proportional(12.0)),
            (TextStyle::Button, FontId::proportional(12.0)),
            (TextStyle::Heading, semibold(15.0)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        s.drag_value_text_style = TextStyle::Monospace;
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(10.0, 4.0);
        s.spacing.interact_size = Vec2::new(24.0, 24.0);
        s.spacing.slider_width = 150.0;
        s.spacing.combo_width = 120.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(16);
        s.spacing.icon_width = 14.0;
        s.visuals.indent_has_left_vline = false;
        s.interaction.tooltip_delay = 0.35;
        // Thin scroll bars, always visible where the list is. They keep as much room as they fill
        // when pointed at: anything less, and they lie over the buttons at the end of each line.
        let mut scroll = egui::style::ScrollStyle::thin();
        scroll.foreground_color = true;
        scroll.dormant_handle_opacity = 0.3;
        scroll.active_handle_opacity = 0.45;
        scroll.interact_handle_opacity = 1.0;
        scroll.interact_background_opacity = 0.4;
        scroll.floating_width = 4.0;
        scroll.bar_width = 8.0;
        scroll.floating_allocated_width = 10.0;
        s.spacing.scroll = scroll;
        s.spacing.tooltip_width = 280.0;
    });
    // egui picks its style by the system's light or dark mode: both get the same look.
    let style = ctx.global_style();
    ctx.set_style_of(egui::Theme::Light, std::sync::Arc::clone(&style));
    ctx.set_style_of(egui::Theme::Dark, style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_brightness_round_trips_through_its_key() {
        for b in Brightness::ALL {
            assert_eq!(Brightness::from_key(b.key()), Some(b));
        }
        assert_eq!(Brightness::from_key("no such"), None);
    }

    #[test]
    fn a_scroll_bar_never_lies_over_what_it_scrolls() {
        let ctx = egui::Context::default();
        apply(&ctx, Brightness::MediumGray);
        let bar = ctx.global_style().spacing.scroll;
        assert!(bar.floating && bar.allocated_width() >= bar.bar_width, "the last buttons of each line would be under it");
    }

    #[test]
    fn dark_is_darker_than_medium_gray_and_text_stays_readable() {
        let luma = |c: Color32| 0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b());
        for (dark, medium) in [(DARK.chrome, MEDIUM_GRAY.chrome), (DARK.dock, MEDIUM_GRAY.dock), (DARK.field, MEDIUM_GRAY.field)] {
            assert!(luma(dark) < luma(medium));
        }
        for t in [DARK, MEDIUM_GRAY] {
            // Body text, dimmed text and the dock behind them keep a clear step between them.
            assert!(luma(t.text) > luma(t.text_dim) && luma(t.text_dim) > luma(t.dock) + 60.0);
        }
    }
}
