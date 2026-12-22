//! The signs of the library: a picture-like icon for every basic tool and every effect, on a tile
//! in the colour of its kind. All of them are our own drawings, made of lines and shapes, so they
//! are crisp at any size and need no files.
//!
//! What people see follows one rule everywhere ([`crate::panels::face::Face`]): one effect is a colourful block with
//! its sign, for a sign says what it does better than a tiny picture that hardly changed; several
//! together are a small picture of what they make of the person's own photo. Where a picture
//! would be too small to read, or is not there yet, its place holds the sign as well.
//!
//! A sign shows the effect's own colours where it has some: the ramp of a *Dusk Ramp* and the two
//! inks of a *Duotone* are the ones the effect paints with, also while the person changes them.

mod draw;
mod pen;

use eframe::egui::{self, Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2};
use neodag::project::{self, Place};
use neodag::{Category, Edge, Graph, Node, Value};

use crate::theme;

/// What a thing's sign looks like.
#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    /// The drawing, by name.
    pub name: String,
    /// The colours the effect works with.
    pub tints: Vec<Color32>,
    /// The colour of its kind.
    pub color: Color32,
}

/// Whether a drawing of that name exists.
pub fn exists(name: &str) -> bool {
    let mut p = pen::Pen::new(Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(24.0)), Color32::WHITE, Color32::BLACK, &[]);
    draw::draw(&mut p, name)
}

/// The sign of a family of effects.
pub fn of_family(c: Option<Category>) -> Sign {
    let name = c.map_or("group".to_owned(), |c| format!("kind.{}", c.label().to_lowercase()));
    Sign { name, tints: Vec::new(), color: theme::category_color(c) }
}

/// The genres' signs and colours, in the order of [`neodag::stock::GENRES`].
const GENRES: [(&str, Color32); 10] = [
    ("genre.signature", Color32::from_rgb(0xf0, 0xb4, 0x3c)),
    ("genre.cut-out", Color32::from_rgb(0x9c, 0xcf, 0x45)),
    ("genre.film", Color32::from_rgb(0xe8, 0x84, 0x48)),
    ("genre.cinematic", Color32::from_rgb(0x3d, 0xb2, 0xe6)),
    ("genre.dreamy", Color32::from_rgb(0xc7, 0x8a, 0xf5)),
    ("genre.fine-art", Color32::from_rgb(0x47, 0xc2, 0x9c)),
    ("genre.poster", Color32::from_rgb(0xf0, 0x5f, 0x62)),
    ("genre.retro-digital", Color32::from_rgb(0xf7, 0x5c, 0xb0)),
    ("genre.dark", Color32::from_rgb(0x7a, 0x74, 0xe0)),
    ("genre.clean", Color32::from_rgb(0x8f, 0x9d, 0xb0)),
];

/// The sign of a genre of presets, by its name; of the person's own presets for any other.
pub fn of_genre(genre: &str) -> Sign {
    let i = neodag::stock::GENRES.iter().position(|(g, _)| *g == genre);
    let (name, color) = i.and_then(|i| GENRES.get(i)).copied().unwrap_or(("kind.generate", theme::tokens().accent));
    Sign { name: name.to_owned(), tints: Vec::new(), color }
}

/// The one basic tool an effect is made with, however it is laid over the picture.
fn tool_in<'a>(g: &'a Graph, n: &'a Node) -> Option<(&'a Edge, &'a Node)> {
    let [e] = n.inputs() else { return None };
    g.node(&e.source).filter(|t| t.is_genesis()).map(|t| (e, t))
}

/// Whether people know `n` by its sign: one tool, however it is tuned.
pub fn is_one(g: &Graph, n: &Node) -> bool {
    n.is_genesis() || tool_in(g, n).is_some()
}

/// The sign of a library node or of a node of the look, of the family `c`, as it is set when
/// nothing moves it.
pub fn of_node(g: &Graph, n: &Node, c: Option<Category>) -> Sign {
    let values = neodag::Params::defaults(n.settings());
    let inner = tool_in(g, n);
    let tints = match inner {
        Some((e, tool)) => tints(tool, |k| e.values.get(k).and_then(|b| b.eval(n.settings(), &values))),
        None => tints(n, |_| None),
    };
    named(g, n, inner.map(|(_, tool)| tool), c, tints)
}

/// The sign of a block where it stands in the look, with the colours it has there now.
pub fn of_place(g: &Graph, p: &Place<'_>, c: Option<Category>) -> Sign {
    let inner = tool_in(g, p.node);
    let tints = match inner {
        Some((e, tool)) => tints(tool, |k| e.values.get(k).and_then(|b| b.eval(p.node.settings(), &p.values))),
        None => tints(p.node, |k| p.values.0.get(k).cloned()),
    };
    named(g, p.node, inner.map(|(_, tool)| tool), c, tints)
}

fn named(g: &Graph, n: &Node, tool: Option<&Node>, c: Option<Category>, tints: Vec<Color32>) -> Sign {
    let color = theme::category_color(c);
    let sign = |name: String| Sign { name, tints: tints.clone(), color };
    // An effect that looks different from its tool has a drawing of its own; so has a copy of it.
    let own = [Some(n.id.as_str()), n.based_on.as_deref()].into_iter().flatten().find(|id| id.starts_with("m.") && exists(id));
    if let Some(id) = own {
        return sign(id.to_owned());
    }
    let tool = if n.is_genesis() { Some(n) } else { tool };
    if let Some(name) = tool.and_then(|t| t.id.strip_prefix("g.")).filter(|name| exists(name)) {
        return sign(name.to_owned());
    }
    if neodag::stock::is_preset(n) {
        return of_genre(&n.family);
    }
    let base = n.based_on.as_deref().and_then(|b| project::public(g, b)).filter(|b| neodag::stock::is_preset(b));
    base.map_or_else(|| of_family(c), |b| of_genre(&b.family))
}

/// The colours `tool` paints with, where they are what it is about.
fn tints(tool: &Node, value: impl Fn(&str) -> Option<Value>) -> Vec<Color32> {
    let value = |k: &str| value(k).or_else(|| tool.settings().iter().find(|s| s.key == k).map(neodag::ParamSpec::default_value));
    let rgb = |c: [f32; 3]| {
        let [r, g, b] = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
        Color32::from_rgb(r, g, b)
    };
    let colors = |keys: &[&str]| -> Vec<Color32> {
        keys.iter().filter_map(|k| if let Some(Value::Color(c)) = value(k) { Some(rgb(c)) } else { None }).collect()
    };
    let hue = |k: &str| rgb(neofx::color::hue_color(value(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32));
    match tool.id.as_str() {
        "g.ramp" => colors(&["c1", "c2", "c3", "c4", "c5"]),
        "g.duotone" => colors(&["dark", "light"]),
        "g.gradient_map" => colors(&["shadow", "mid", "highlight"]),
        "g.aura" => colors(&["c1", "c2", "c3", "c4"]),
        "g.gradient_fill" => colors(&["start", "end"]),
        "g.spot_inks" => colors(&["ink_a", "ink_b"]),
        "g.color_fill" | "g.backdrop" | "g.shape_behind" | "g.glow_behind" => colors(&["color"]),
        "g.colorize" | "g.light_leak" | "g.color_splash" => vec![hue("hue")],
        "g.split_tone" => {
            // A half that does nothing stays gray.
            let half = |h: &str, k: &str| {
                let k = value(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                theme::mix(Color32::from_gray(150), hue(h), (k * 6.0).min(1.0))
            };
            vec![half("shadow_hue", "shadow_amount"), half("highlight_hue", "highlight_amount")]
        }
        "g.palette_map" => match value("palette") {
            Some(Value::Text(name)) => neofx::palette_colors(&name).iter().map(|[r, g, b]| Color32::from_rgb(*r, *g, *b)).collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The tile's own colour behind a sign: strong, but dark enough for white to stand out on it.
pub fn ground(color: Color32) -> Color32 {
    // More of the colour itself, or the darker ones turn muddy.
    let [r, g, b, _] = color.to_array().map(f32::from);
    let gray = 0.3 * r + 0.59 * g + 0.11 * b;
    let [r, g, b] = [r, g, b].map(|v| (v + 0.45 * (v - gray)).clamp(0.0, 255.0) as u8);
    let color = Color32::from_rgb(r, g, b);
    let mut k = 1.0;
    while k > 0.4 && brightness(theme::shade(color, k)) > 0.26 {
        k -= 0.03;
    }
    theme::shade(color, k)
}

/// How bright a colour is to the eye, from 0 to 1.
fn brightness(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_array().map(|v| (f32::from(v) / 255.0).powf(2.2));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Draws only the sign, in `ink` on something of the colour `back`.
pub fn paint(p: &Painter, sign: &Sign, r: Rect, ink: Color32, back: Color32) {
    let mut pen = pen::Pen::new(r, ink, back, &sign.tints);
    draw::draw(&mut pen, &sign.name);
    p.extend(pen.out);
}

/// A soft light from above, for every tile.
fn sheen(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::unique("tile-sheen");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let n = 32;
    let pixels = (0..n).flat_map(|y| [Color32::from_gray((255.0 - 62.0 * (y as f32 / (n - 1) as f32)).round() as u8); 2]).collect();
    let t = ctx.load_texture("tile-sheen", egui::ColorImage::new([2, n], pixels), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// A block in the colour of its kind with its sign on it. `faint` (0 to 1) takes it back towards
/// `under`, for what is off or beside the point.
pub fn tile(p: &Painter, sign: &Sign, r: Rect, radius: CornerRadius, under: Color32, faint: f32) {
    if !p.clip_rect().intersects(r) {
        return;
    }
    let base = ground(sign.color);
    let fill = theme::mix(theme::mix(base, Color32::WHITE, 0.10), under, faint);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    p.add(egui::epaint::RectShape::filled(r, radius, fill).with_texture(sheen(p.ctx()).id(), uv));
    p.rect_stroke(r, radius, Stroke::new(1.0, theme::fade(Color32::WHITE, 0.16 * (1.0 - faint))), StrokeKind::Inside);
    // On specks a sign is noise.
    let zoom = p.ctx().layer_transform_to_global(p.layer_id()).map_or(1.0, |t| t.scaling);
    let side = (r.height() * 0.72).min(r.width() * 0.72).min(r.height() - 5.0);
    if side * zoom < 7.0 {
        return;
    }
    let back = theme::shade(fill, 0.88);
    let ink = theme::mix(Color32::WHITE, back, faint * 0.75);
    let mut sign = std::borrow::Cow::Borrowed(sign);
    if faint > 0.0 {
        for c in &mut sign.to_mut().tints {
            *c = theme::mix(*c, back, faint * 0.75);
        }
    }
    paint(p, &sign, Rect::from_center_size(r.center(), vec2(side, side)), ink, back);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn shapes(name: &str) -> Option<String> {
        let mut p = pen::Pen::new(Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(24.0)), Color32::WHITE, Color32::BLACK, &[]);
        draw::draw(&mut p, name).then(|| format!("{:?}", p.out))
    }

    #[test]
    fn every_basic_tool_has_a_drawing_of_its_own() {
        let g = Graph::new();
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for n in g.nodes() {
            let name = n.id.trim_start_matches("g.");
            let drawn = shapes(name).unwrap_or_else(|| panic!("no drawing for {}", n.id));
            assert!(!drawn.is_empty());
            if let Some(other) = seen.insert(drawn, n.id.clone()) {
                panic!("{} looks like {other}", n.id);
            }
        }
        assert!(seen.len() > 130);
    }

    #[test]
    fn every_family_and_genre_has_a_sign() {
        for c in Category::ALL {
            assert!(exists(&of_family(Some(c)).name), "{}", c.label());
        }
        let mut names = std::collections::BTreeSet::new();
        for (genre, _) in neodag::stock::GENRES {
            let s = of_genre(genre);
            assert!(exists(&s.name) && names.insert(s.name), "{genre}");
        }
        assert!(exists("group") && exists(&of_genre("mine").name));
    }

    #[test]
    fn drawings_stay_on_their_square() {
        for n in neodag::stock::graph().expect("stock").nodes() {
            for name in [n.id.as_str(), n.id.trim_start_matches("g.")] {
                let mut p = pen::Pen::new(Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(24.0)), Color32::WHITE, Color32::BLACK, &[]);
                draw::draw(&mut p, name);
                for s in &p.out {
                    let b = s.visual_bounding_rect();
                    assert!(b.min.x > -1.2 && b.min.y > -1.2 && b.max.x < 25.2 && b.max.y < 25.2, "{name}: {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_sign_wears_the_colors_of_its_effect() {
        let g = neodag::stock::graph().expect("stock");
        let of = |id: &str| of_node(&g, g.node(id).expect("node"), g.category_of(id));
        assert_eq!(of("m.dusk_ramp").tints.len(), 5);
        assert_ne!(of("m.dusk_ramp").tints, of("m.ember_ramp").tints);
        assert_eq!(of("m.handheld").tints.len(), 4);
        assert_eq!(of("m.darken").name, "m.darken");
        assert_eq!(of("m.sunset_duo").name, "duotone");
        assert_eq!(of("l.cyber_neon").name, "genre.retro-digital");
    }

    #[test]
    fn white_stands_out_on_every_tile() {
        let kinds = Category::ALL.into_iter().map(|c| theme::category_color(Some(c)));
        for c in kinds.chain(GENRES.iter().map(|g| g.1)) {
            assert!(1.05 / (brightness(ground(c)) + 0.05) >= 3.0, "{c:?}");
        }
    }
}
