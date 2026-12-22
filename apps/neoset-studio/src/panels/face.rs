//! What stands for a block or a library item wherever one is shown: its sign on a tile in the
//! colour of its kind, or a small picture of what it makes of the person's photo.
//!
//! One effect shows its sign, for that says what it does at a glance. Several together show their
//! picture, for no sign could. Where a picture would be a speck, or is not there yet, the sign
//! takes its place.

use eframe::egui::{Color32, CornerRadius, Rect, Ui};
use neodag::EdgeId;
use neodag::project::Place;

use super::{Intent, ThumbKey, View, want_thumb};
use crate::glyphs::{self, Sign};
use crate::theme::{self, tokens};
use crate::widgets;

/// A picture less wide than this on the screen shows nothing.
const SPECK: f32 = 38.0;

#[derive(Clone, Debug)]
pub struct Face {
    pub sign: Sign,
    /// The picture to show, where there is room for one.
    pub picture: Option<ThumbKey>,
}

impl Face {
    /// What stands for a library item.
    pub fn item(view: &View<'_>, id: &str) -> Self {
        let Some(n) = view.node(id) else { return Self { sign: glyphs::of_family(None), picture: None } };
        let c = view.facts(id).category.get(id).copied().flatten();
        let picture = (!glyphs::is_one(view.graph(), n)).then(|| ThumbKey::Item(id.to_owned()));
        Self { sign: glyphs::of_node(view.graph(), n, c), picture }
    }

    /// What stands for a block of the look.
    pub fn block(view: &View<'_>, path: &[EdgeId]) -> Self {
        let Some(p) = view.place(path) else {
            return Self { sign: glyphs::of_family(None), picture: Some(ThumbKey::Block(path.to_vec())) };
        };
        let c = view.facts(&p.node.id).category.get(&p.node.id).copied().flatten();
        let picture = !(glyphs::is_one(view.graph(), p.node) || p.node.inputs().is_empty());
        Self { sign: glyphs::of_place(view.graph(), &p, c), picture: picture.then(|| ThumbKey::Block(path.to_vec())) }
    }

    /// The same with a picture in any case: for a view that is about how things look.
    pub fn with_picture(self, key: ThumbKey) -> Self {
        Self { picture: Some(key), ..self }
    }

    /// Whether `r` will hold a picture, not a sign.
    pub fn is_picture(&self, ui: &Ui, r: Rect) -> bool {
        self.picture.is_some() && r.width() * zoom(ui) >= SPECK
    }

    /// Draws it. `faint` (0 to 1) takes it back, for what is off or beside the point.
    pub fn paint(&self, ui: &Ui, view: &View<'_>, r: Rect, radius: u8, faint: f32, out: &mut Vec<Intent>) {
        self.paint_in(ui, view, r, CornerRadius::same(radius), faint, out);
    }

    /// The same with corners of its own.
    pub fn paint_in(&self, ui: &Ui, view: &View<'_>, r: Rect, radius: CornerRadius, faint: f32, out: &mut Vec<Intent>) {
        if !ui.clip_rect().intersects(r) {
            return;
        }
        if let Some(key) = self.picture.as_ref().filter(|_| self.is_picture(ui, r))
            && let Some(tex) = want_thumb(view, key.clone(), out)
        {
            let tint = Color32::from_white_alpha((255.0 * (1.0 - 0.8 * faint)) as u8);
            widgets::cover_in(ui.painter(), tex, r, radius, tint);
            return;
        }
        glyphs::tile(ui.painter(), &self.sign, r, radius, tokens().chrome, faint);
    }
}

/// How faint what is switched off looks.
pub const OFF: f32 = 0.6;

/// How faint something is that is on, or off.
pub fn faint(on: bool) -> f32 {
    if on { 0.0 } else { OFF }
}

/// What a block stands on: a card with a touch of the colour of its kind.
pub fn ground(view: &View<'_>, p: &Place<'_>, hot: bool) -> Color32 {
    let t = tokens();
    let color = glyphs::ground(view.color(&p.node.id));
    theme::mix(if hot { t.hover } else { t.card }, color, if p.edge.enabled { 0.16 } else { 0.0 })
}

/// How much larger things are on the screen than they are drawn, on a canvas that zooms.
fn zoom(ui: &Ui) -> f32 {
    ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(1.0, |t| t.scaling)
}
