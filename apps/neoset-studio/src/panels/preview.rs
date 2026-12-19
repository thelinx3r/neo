//! The live preview: the picture through the node being edited, with a before/after split.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::Intent;
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::theme::{self, TOKENS};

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

    fn label(self) -> &'static str {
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
    ui.horizontal(|ui| {
        match (showing.proposal, showing.name) {
            (Some(p), _) => {
                ui.label(RichText::new(trf("NeoAgent proposal: {name}", &[("name", p)])).strong().color(TOKENS.accent_alt));
                if ui.small_button(tr("Stop")).clicked() {
                    out.push(Intent::AgentPreview(None));
                }
            }
            (None, Some(n)) => {
                ui.label(RichText::new(n).strong());
                if showing.pinned {
                    ui.label(RichText::new(format!("📌 {}", tr("pinned"))).color(TOKENS.accent));
                    if ui.small_button(tr("Unpin")).clicked() {
                        out.push(Intent::Pin(None));
                    }
                }
            }
            (None, None) => {
                ui.label(RichText::new(tr("Original picture")).color(TOKENS.text_weak));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("preview-quality").width(90.0).selected_text(tr(st.quality.label())).show_ui(ui, |ui| {
                for q in [Quality::Draft, Quality::Fine, Quality::Full] {
                    ui.selectable_value(&mut st.quality, q, tr(q.label()));
                }
            });
            ui.toggle_value(&mut st.compare, tr("Before / After")).on_hover_text(Action::ToggleCompare.info().help);
            ui.menu_button(format!("🖼 {}", st.picture), |ui| {
                for a in [Action::SampleScene, Action::SampleChart, Action::OpenImage] {
                    if ui.button(tr(a.info().label)).clicked() {
                        out.push(Intent::Act(a));
                        ui.close();
                    }
                }
            });
        });
    });

    let avail = ui.available_rect_before_wrap();
    let (rect, resp) = ui.allocate_exact_size(avail.size(), Sense::click_and_drag());
    ui.painter().rect_filled(rect, 0.0, TOKENS.canvas);
    let tex = st.rendered.as_ref().or(st.original.as_ref());
    let Some(tex) = tex else {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr("Rendering…"), FontId::proportional(14.0), TOKENS.text_weak);
        return;
    };
    let size = tex.size_vec2();
    let k = ((rect.width() - 24.0) / size.x).min((rect.height() - 24.0) / size.y).max(0.01);
    let img = Rect::from_center_size(rect.center(), size * k);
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
            let left = Rect::from_min_max(img.min, Pos2::new(sx, img.max.y));
            let right = Rect::from_min_max(Pos2::new(sx, img.min.y), img.max);
            painter.image(before.id(), left, Rect::from_min_max(Pos2::ZERO, Pos2::new(st.split, 1.0)), Color32::WHITE);
            painter.image(after.id(), right, Rect::from_min_max(Pos2::new(st.split, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
            painter.line_segment([Pos2::new(sx, img.min.y), Pos2::new(sx, img.max.y)], Stroke::new(2.0, Color32::WHITE));
            painter.circle(Pos2::new(sx, img.center().y), 11.0, theme::fade(Color32::BLACK, 0.55), Stroke::new(2.0, Color32::WHITE));
            painter.text(Pos2::new(sx, img.center().y), Align2::CENTER_CENTER, "⇔", FontId::proportional(12.0), Color32::WHITE);
            label(&painter, Pos2::new(img.min.x + 10.0, img.min.y + 10.0), Align2::LEFT_TOP, tr("Before"));
            label(&painter, Pos2::new(img.max.x - 10.0, img.min.y + 10.0), Align2::RIGHT_TOP, tr("After"));
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        }
        _ => {
            painter.image(tex.id(), img, uv, Color32::WHITE);
        }
    }
    let mut info = vec![format!("{} × {}", st.size[0], st.size[1])];
    if let Some(t) = st.took {
        info.push(trf("{ms} ms", &[("ms", &format!("{:.0}", t.as_secs_f64() * 1000.0))]));
    }
    label(&painter, Pos2::new(img.min.x + 10.0, img.max.y - 10.0), Align2::LEFT_BOTTOM, &info.join("  ·  "));
    if showing.busy {
        let c = Pos2::new(img.max.x - 18.0, img.max.y - 18.0);
        let t = ui.input(|i| i.time) as f32;
        painter.circle_stroke(c, 7.0, Stroke::new(2.0, theme::fade(Color32::WHITE, 0.25)));
        let a = t * 6.0;
        painter.line_segment([c, c + Vec2::angled(a) * 7.0], Stroke::new(2.0, TOKENS.accent));
        ui.ctx().request_repaint();
    }
    if let Some(e) = &st.error {
        label(&painter, Pos2::new(img.center().x, img.min.y + 12.0), Align2::CENTER_TOP, e);
    }
}

fn label(p: &egui::Painter, at: Pos2, align: Align2, text: &str) {
    let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(11.5), Color32::WHITE);
    let r = align.anchor_size(at, g.size()).expand2(Vec2::new(6.0, 3.0));
    p.rect_filled(r, 4.0, theme::fade(Color32::BLACK, 0.55));
    p.galley(r.min + Vec2::new(6.0, 3.0), g, Color32::WHITE);
}
