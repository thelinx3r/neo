//! The live preview: the picture through the node being edited, with a before/after split.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use super::Intent;
use crate::i18n::{tr, trf};
use crate::theme::{self, tokens};
use crate::widgets;

/// How large the preview is rendered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Long side 960 px: instant on any machine.
    Draft,
    /// Long side 1600 px.
    Fine,
    /// The picture's own size.
    Full,
}

impl Quality {
    pub fn max_side(self) -> Option<usize> {
        match self {
            Quality::Draft => Some(960),
            Quality::Fine => Some(1600),
            Quality::Full => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Quality::Draft => "Draft",
            Quality::Fine => "Fine",
            Quality::Full => "Full size",
        }
    }
}

/// The preview's state; the app fills in the textures as renders finish.
pub struct PreviewState {
    pub rendered: Option<egui::TextureHandle>,
    pub original: Option<egui::TextureHandle>,
    pub compare: bool,
    /// Where the before/after divider is (0 left – 1 right).
    pub split: f32,
    pub quality: Quality,
    pub took: Option<Duration>,
    pub error: Option<String>,
    /// What the picture is ("Sample scene", a file name).
    pub picture: String,
    /// The document size of the picture.
    pub size: [usize; 2],
    /// How large the picture is shown, against its own size (1 = 100 %).
    pub zoom: f32,
    /// A chosen zoom (points per picture pixel), or `None` to fit the picture in view.
    pub view_zoom: Option<f32>,
    /// The point of the picture (0–1 across and down) in the middle of the view when zoomed.
    pub center: Pos2,
    /// Zoomed in past what the chosen quality shows: render at full size meanwhile.
    pub detail: bool,
}

impl PreviewState {
    /// The quality to render at: the chosen one, or full size while zoomed in for detail.
    pub fn render_quality(&self) -> Quality {
        if self.detail { Quality::Full } else { self.quality }
    }

    /// Fits the picture in view again.
    pub fn fit(&mut self) {
        self.view_zoom = None;
        self.center = Pos2::new(0.5, 0.5);
    }
}

impl std::fmt::Debug for PreviewState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewState")
            .field("compare", &self.compare)
            .field("quality", &self.quality)
            .field("picture", &self.picture)
            .finish_non_exhaustive()
    }
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            rendered: None,
            original: None,
            compare: false,
            split: 0.5,
            quality: Quality::Draft,
            took: None,
            error: None,
            picture: String::new(),
            size: [0, 0],
            zoom: 1.0,
            view_zoom: None,
            center: Pos2::new(0.5, 0.5),
            detail: false,
        }
    }
}

/// What the preview shows, for its header.
#[derive(Clone, Copy, Debug)]
pub struct Showing<'a> {
    pub name: Option<&'a str>,
    pub pinned: bool,
    /// A NeoAgent proposal is shown instead of the graph.
    pub proposal: Option<&'a str>,
    pub busy: bool,
}

pub fn show(ui: &mut Ui, st: &mut PreviewState, showing: Showing<'_>, out: &mut Vec<Intent>) {
    // The picture sits right under its tab, as in PhotoCraft.
    ui.spacing_mut().item_spacing.y = 0.0;
    document_tab(ui, st, showing, out);
    let avail = ui.available_rect_before_wrap();
    let (rect, resp) = ui.allocate_exact_size(avail.size(), Sense::click_and_drag());
    ui.painter().rect_filled(rect, 0.0, tokens().canvas);
    // A node dropped on the picture is shown on it.
    if let Some(d) = resp.dnd_release_payload::<super::DragNode>() {
        out.push(Intent::Select(d.0.clone()));
    }
    let node_over = resp.dnd_hover_payload::<super::DragNode>().is_some();
    let tex = st.rendered.clone().or_else(|| st.original.clone());
    let Some(tex) = tex else {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr("Rendering…"), FontId::proportional(14.0), tokens().text_dim);
        return;
    };
    // Picture pixels; the texture may be smaller (draft quality).
    let pic = if st.size[0] > 0 { Vec2::new(st.size[0] as f32, st.size[1] as f32) } else { tex.size_vec2() };
    let fit_k = ((rect.width() - 24.0) / pic.x).min((rect.height() - 24.0) / pic.y).max(0.01);
    navigate(ui, st, &resp, rect, pic, fit_k);
    let k = st.view_zoom.unwrap_or(fit_k);
    let img_size = pic * k;
    let img_center = match st.view_zoom {
        None => rect.center(),
        Some(_) => rect.center() - (st.center.to_vec2() - Vec2::splat(0.5)) * img_size,
    };
    let img = Rect::from_center_size(img_center, img_size);
    st.zoom = k;
    // Past what the chosen quality shows, render at full size (with a little headroom).
    let shown_side = st.quality.max_side().map_or(f32::INFINITY, |side| side as f32 / pic.x.max(pic.y));
    st.detail = st.view_zoom.is_some() && k * ui.ctx().pixels_per_point() > shown_side * 1.05;
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let painter = ui.painter_at(rect);
    match (st.compare, &st.original, &st.rendered) {
        (true, Some(before), Some(after)) => {
            if (resp.dragged() || resp.clicked())
                && let Some(p) = resp.interact_pointer_pos()
            {
                st.split = ((p.x - img.min.x) / img.width()).clamp(0.0, 1.0);
            }
            let sx = img.min.x + img.width() * st.split;
            // Where the picture is on screen (all of it, or the zoomed-in part).
            let vis = img.intersect(rect);
            let left = Rect::from_min_max(img.min, Pos2::new(sx, img.max.y));
            let right = Rect::from_min_max(Pos2::new(sx, img.min.y), img.max);
            painter.image(before.id(), left, Rect::from_min_max(Pos2::ZERO, Pos2::new(st.split, 1.0)), Color32::WHITE);
            painter.image(after.id(), right, Rect::from_min_max(Pos2::new(st.split, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
            painter.line_segment([Pos2::new(sx, vis.min.y), Pos2::new(sx, vis.max.y)], Stroke::new(2.0, Color32::WHITE));
            painter.circle(Pos2::new(sx, vis.center().y), 11.0, theme::fade(Color32::BLACK, 0.55), Stroke::new(2.0, Color32::WHITE));
            painter.text(Pos2::new(sx, vis.center().y), Align2::CENTER_CENTER, "⇔", FontId::proportional(12.0), Color32::WHITE);
            label(&painter, Pos2::new(vis.min.x + 10.0, vis.min.y + 10.0), Align2::LEFT_TOP, tr("Before"));
            label(&painter, Pos2::new(vis.max.x - 10.0, vis.min.y + 10.0), Align2::RIGHT_TOP, tr("After"));
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        }
        _ => {
            painter.image(tex.id(), img, uv, Color32::WHITE);
        }
    }
    if showing.busy {
        let c = Pos2::new(img.max.x - 18.0, img.max.y - 18.0);
        let t = ui.input(|i| i.time) as f32;
        painter.circle_stroke(c, 7.0, Stroke::new(2.0, theme::fade(Color32::WHITE, 0.25)));
        let a = t * 6.0;
        painter.line_segment([c, c + Vec2::angled(a) * 7.0], Stroke::new(2.0, tokens().accent));
        ui.ctx().request_repaint();
    }
    if let Some(e) = &st.error {
        label(&painter, Pos2::new(img.center().x, img.min.y + 12.0), Align2::CENTER_TOP, e);
    }
    if node_over {
        painter.rect_stroke(rect.shrink(2.0), 0.0, Stroke::new(2.0, tokens().accent), egui::StrokeKind::Inside);
        label(&painter, rect.center(), Align2::CENTER_CENTER, tr("Drop to preview it"));
    }
}

fn label(p: &egui::Painter, at: Pos2, align: Align2, text: &str) {
    let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(11.5), Color32::WHITE);
    let r = align.anchor_size(at, g.size()).expand2(Vec2::new(6.0, 3.0));
    p.rect_filled(r, 4.0, theme::fade(Color32::BLACK, 0.55));
    p.galley(r.min + Vec2::new(6.0, 3.0), g, Color32::WHITE);
}

/// The document tab above the picture, as PhotoCraft shows an open file: the picture, its zoom
/// and what it is seen through.
fn document_tab(ui: &mut Ui, st: &PreviewState, showing: Showing<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let through = match (showing.proposal, showing.name) {
        (Some(p), _) => trf("NeoAgent proposal: {name}", &[("name", p)]),
        (None, Some(n)) if showing.pinned => trf("{name}, pinned", &[("name", n)]),
        (None, Some(n)) => n.to_owned(),
        (None, None) => tr("Original").to_owned(),
    };
    let title = format!("{} @ {:.0}% ({})", st.picture, st.zoom * 100.0, through);
    let (strip, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), widgets::TAB_STRIP_H), Sense::hover());
    let p = ui.painter();
    p.rect_filled(strip, 0.0, t.tab_strip);
    let g = p.layout_no_wrap(title, FontId::proportional(12.0), t.text);
    let tab = Rect::from_min_size(strip.min, Vec2::new((g.size().x + 28.0).min(strip.width() - 120.0).max(60.0), strip.height()));
    p.rect_filled(tab, 0.0, t.chrome);
    let ink = if showing.proposal.is_some() { t.agent } else { t.text };
    p.with_clip_rect(tab.shrink2(Vec2::new(12.0, 0.0))).galley(Pos2::new(tab.min.x + 14.0, tab.center().y - g.size().y / 2.0), g, ink);
    let right = Rect::from_min_max(Pos2::new(tab.max.x + 8.0, strip.min.y), strip.max);
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)));
    {
        let ui = &mut bar;
        ui.add_space(6.0);
        if showing.proposal.is_some() && widgets::pill(ui, tr("Stop Preview")).clicked() {
            out.push(Intent::AgentPreview(None));
        }
        if showing.pinned
            && showing.proposal.is_none()
            && widgets::pill(ui, tr("Unpin")).on_hover_text(tr("Preview the selected node again")).clicked()
        {
            out.push(Intent::Pin(None));
        }
    }
}

/// Zoom and pan: Ctrl+scroll (or a pinch) zooms about the pointer, scrolling pans when zoomed,
/// a double-click goes between fitting the picture and 100 %, and a middle-button drag (or a
/// drag when not comparing) pans.
fn navigate(ui: &Ui, st: &mut PreviewState, resp: &egui::Response, rect: Rect, pic: Vec2, fit_k: f32) {
    let Some(pointer) = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p)) else { return };
    let k = st.view_zoom.unwrap_or(fit_k);
    let img_center = match st.view_zoom {
        None => rect.center(),
        Some(_) => rect.center() - (st.center.to_vec2() - Vec2::splat(0.5)) * pic * k,
    };
    // The picture point under the pointer (0–1).
    let under = (((pointer - img_center) / (pic * k)) + Vec2::splat(0.5)).to_pos2();
    let zoom_to = |st: &mut PreviewState, new_k: f32| {
        let new_k = new_k.clamp(fit_k.min(0.02), 16.0);
        if new_k <= fit_k * 1.001 {
            st.fit();
            return;
        }
        // Keep the point under the pointer where it is.
        let center = under.to_vec2() - (pointer - rect.center()) / (pic * new_k);
        st.view_zoom = Some(new_k);
        st.center = center.to_pos2().clamp(Pos2::ZERO, Pos2::new(1.0, 1.0));
    };
    let zoom_delta = ui.input(|i| i.zoom_delta());
    if (zoom_delta - 1.0).abs() > 1e-4 {
        zoom_to(st, k * zoom_delta);
    } else if st.view_zoom.is_some() {
        let scroll = ui.input(|i| i.smooth_scroll_delta);
        if scroll != Vec2::ZERO {
            st.center = (st.center - scroll / (pic * k)).clamp(Pos2::ZERO, Pos2::new(1.0, 1.0));
        }
    }
    if resp.double_clicked() {
        if st.view_zoom.is_some() { st.fit() } else { zoom_to(st, 1.0 / ui.ctx().pixels_per_point()) }
    }
    let pan = resp.dragged_by(egui::PointerButton::Middle)
        || (!st.compare && st.view_zoom.is_some() && resp.dragged_by(egui::PointerButton::Primary));
    if pan && st.view_zoom.is_some() {
        st.center = (st.center - resp.drag_delta() / (pic * k)).clamp(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}
