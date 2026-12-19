//! Theme tokens: every colour and size the panels use, in one place.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};
use neodag::Category;

/// The studio's colours (a dark, neutral workspace so pictures are judged fairly, with the
/// LINXEN cyan and magenta as accents).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub canvas: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub accent: Color32,
    pub accent_alt: Color32,
    pub danger: Color32,
    pub warn: Color32,
    pub ok: Color32,
    pub radius: u8,
    pub gap: f32,
}

pub const TOKENS: Tokens = Tokens {
    canvas: Color32::from_rgb(0x16, 0x17, 0x1a),
    panel: Color32::from_rgb(0x1e, 0x20, 0x24),
    card: Color32::from_rgb(0x27, 0x2a, 0x30),
    card_hover: Color32::from_rgb(0x30, 0x34, 0x3b),
    line: Color32::from_rgb(0x3a, 0x3e, 0x46),
    text: Color32::from_rgb(0xe6, 0xe8, 0xec),
    text_weak: Color32::from_rgb(0x96, 0x9b, 0xa5),
    accent: Color32::from_rgb(0x21, 0xd4, 0xfd),
    accent_alt: Color32::from_rgb(0xff, 0x3c, 0xc7),
    danger: Color32::from_rgb(0xff, 0x5a, 0x5f),
    warn: Color32::from_rgb(0xf2, 0xc1, 0x4e),
    ok: Color32::from_rgb(0x4f, 0xd1, 0xa5),
    radius: 6,
    gap: 6.0,
};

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
        None => Color32::from_rgb(0x8a, 0x8f, 0x98),
    }
}

/// The name of a level of the NeoDAG (how far a node is from the genesis nodes).
pub fn level_name(level: u32) -> String {
    let key = match level {
        0 => "Genesis",
        1 => "Micro",
        2 => "Component",
        3 => "Look",
        4 => "Signature",
        5 => "Opus",
        _ => return crate::i18n::trf("Level {n}", &[("n", &level.to_string())]),
    };
    crate::i18n::tr(key).to_owned()
}

/// A darker or lighter version of `c` (`k` < 1 darkens).
pub fn shade(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| ((v as f32) * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// `c` with opacity `a` (0..1).
pub fn fade(c: Color32, a: f32) -> Color32 {
    let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Applies the tokens to egui's style.
pub fn apply(ctx: &egui::Context) {
    // Arrows and small symbols (⇄ → ⋯ ↶ ●) live in egui's monospace font: let proportional text
    // fall back to it.
    let mut fonts = egui::FontDefinitions::default();
    if let Some(mono) = fonts.families.get(&egui::FontFamily::Monospace).and_then(|f| f.first()).cloned() {
        fonts.families.entry(egui::FontFamily::Proportional).or_default().push(mono);
    }
    ctx.set_fonts(fonts);

    let t = TOKENS;
    let mut v = egui::Visuals::dark();
    v.panel_fill = t.panel;
    v.window_fill = t.panel;
    v.extreme_bg_color = t.canvas;
    v.faint_bg_color = t.card;
    v.override_text_color = Some(t.text);
    v.hyperlink_color = t.accent;
    v.selection.bg_fill = shade(t.accent, 0.45);
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.window_stroke = Stroke::new(1.0, t.line);
    v.window_corner_radius = CornerRadius::same(t.radius + 2);
    v.menu_corner_radius = CornerRadius::same(t.radius);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(t.radius - 2);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text_weak);
    v.widgets.inactive.weak_bg_fill = t.card;
    v.widgets.inactive.bg_fill = t.card;
    v.widgets.hovered.weak_bg_fill = t.card_hover;
    v.widgets.hovered.bg_fill = t.card_hover;
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(t.gap + 2.0, t.gap);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.spacing.slider_width = 150.0;
        s.spacing.interact_size.y = 22.0;
    });
}
