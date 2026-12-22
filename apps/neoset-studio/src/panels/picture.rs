//! The picture: the person's photo through the look, with a before/after split, and whatever is
//! pointed at elsewhere (a preset, a version, the look without one block).

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2, pos2, vec2};

use super::placing::{self, Placing};
use super::subject::{self, Brush, Do};
use super::{Against, Dragged, Intent, Peek, Stage, View};
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::shelves::Sort;
use crate::theme::{self, tokens};
use crate::widgets;

/// How large the picture is rendered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Long side 960 px: instant on any machine.
    Fast,
    /// Long side 1600 px.
    Fine,
    /// The picture's own size.
    Full,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Fast, Quality::Fine, Quality::Full];

    pub fn max_side(self) -> Option<usize> {
        match self {
            Quality::Fast => Some(960),
            Quality::Fine => Some(1600),
            Quality::Full => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Quality::Fast => "Fast preview",
            Quality::Fine => "Fine preview",
            Quality::Full => "Full size",
        }
    }

    fn explain(self) -> &'static str {
        match self {
            Quality::Fast => "Quickest while you work",
            Quality::Fine => "Sharper, a little slower",
            Quality::Full => "Exactly what an export gives",
        }
    }
}

/// The picture view's state; the app fills in the textures as renders finish.
pub struct PictureState {
    /// The picture through the look.
    pub look: Option<TextureHandle>,
    /// The picture as it was before a preset was opened, which the new look wipes away.
    old: Option<(TextureHandle, Option<Instant>)>,
    pub original: Option<TextureHandle>,
    /// The version compared with, when that is not the original.
    pub version: Option<TextureHandle>,
    /// What is pointed at right now, once it is ready, with its caption.
    pub peek: Option<(TextureHandle, String)>,
    pub compare: bool,
    pub against: Against,
    /// Where the before/after divider is (0 left – 1 right).
    pub split: f32,
    pub quality: Quality,
    pub took: Option<Duration>,
    pub error: Option<String>,
    /// What the picture is ("Sample scene", a file name).
    pub name: String,
    /// The picture's own size.
    pub size: [usize; 2],
    /// How large the picture is shown, against its own size (1 = 100 %).
    pub zoom: f32,
    /// A chosen zoom (points per picture pixel), or `None` to fit the picture in view.
    pub view_zoom: Option<f32>,
    /// The point of the picture (0–1 across and down) in the middle of the view when zoomed.
    pub center: Pos2,
    /// Zoomed in past what the chosen quality shows: render at full size meanwhile.
    pub detail: bool,
    /// Where the view and the picture in it were last drawn.
    pub shown: Option<(Rect, Rect)>,
    /// Something else is shown over the picture or explains it, so it gives no hints.
    pub covered: bool,
    /// The brush that puts the subject right.
    pub brush: Brush,
    /// The frame that places the subject.
    pub placing: Placing,
}

impl PictureState {
    /// The quality to render at: the chosen one, or full size while zoomed in for detail.
    pub fn render_quality(&self) -> Quality {
        if self.detail { Quality::Full } else { self.quality }
    }

    /// A look is about to be replaced by quite another: the next one sweeps over it.
    pub fn wipe(&mut self) {
        if let Some(t) = self.look.take().or_else(|| self.original.clone()) {
            self.old = Some((t, None));
        }
    }

    /// Another picture was opened: nothing is left to sweep over.
    pub fn settle(&mut self) {
        self.old = None;
    }

    /// Fits the picture in view again.
    pub fn fit(&mut self) {
        self.view_zoom = None;
        self.center = pos2(0.5, 0.5);
    }
}

impl std::fmt::Debug for PictureState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PictureState").field("compare", &self.compare).field("name", &self.name).finish_non_exhaustive()
    }
}

impl Default for PictureState {
    fn default() -> Self {
        Self {
            look: None,
            old: None,
            original: None,
            version: None,
            peek: None,
            compare: false,
            against: Against::default(),
            split: 0.5,
            quality: Quality::Fast,
            took: None,
            error: None,
            name: String::new(),
            size: [0, 0],
            zoom: 1.0,
            view_zoom: None,
            center: pos2(0.5, 0.5),
            detail: false,
            shown: None,
            covered: false,
            brush: Brush::default(),
            placing: Placing::default(),
        }
    }
}

/// How long a look that was just opened takes to sweep over the picture, in seconds.
const WIPE: f32 = 0.55;

pub fn show(ui: &mut Ui, st: &mut PictureState, view: &View<'_>, busy: bool, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.spacing_mut().item_spacing.y = 0.0;
    toolbar(ui, st, view, out);
    let painting = view.subject.editing;
    if painting {
        subject::strip(ui, &mut st.brush, view, out);
    }
    let size = ui.available_size().max(Vec2::splat(20.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("Your picture")));
    ui.painter().rect_filled(rect, 0.0, t.canvas);
    let old = st.old.as_ref().map(|(t, _)| t.clone());
    let Some(tex) = st.look.clone().or(old).or_else(|| st.original.clone()) else {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr("Rendering…"), FontId::proportional(14.0), t.text_dim);
        return;
    };
    let pic = if st.size[0] > 0 { vec2(st.size[0] as f32, st.size[1] as f32) } else { tex.size_vec2() };
    let fit_k = ((rect.width() - 20.0) / pic.x).min((rect.height() - 20.0) / pic.y).max(0.01);
    navigate(ui, st, &resp, rect, pic, fit_k, painting);
    let k = st.view_zoom.unwrap_or(fit_k);
    let center = match st.view_zoom {
        None => rect.center(),
        Some(_) => rect.center() - (st.center.to_vec2() - Vec2::splat(0.5)) * pic * k,
    };
    let img = Rect::from_center_size(center, pic * k);
    st.zoom = k;
    st.shown = Some((rect, img));
    // Past what the chosen quality shows, render at full size (with a little headroom).
    let shown_side = st.quality.max_side().map_or(f32::INFINITY, |side| side as f32 / pic.x.max(pic.y));
    st.detail = st.view_zoom.is_some() && k * ui.ctx().pixels_per_point() > shown_side * 1.05;
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let p = ui.painter_at(rect);
    let vis = img.intersect(rect);
    let before = match st.against {
        Against::Original => st.original.as_ref(),
        Against::Version(_) => st.version.as_ref(),
    };
    if let Some((peek, text)) = &st.peek {
        p.image(peek.id(), img, uv, Color32::WHITE);
        widgets::caption(&p, vis.left_top() + vec2(10.0, 10.0), Align2::LEFT_TOP, text);
    } else if painting {
        let shown = if st.brush.result { &tex } else { st.original.as_ref().unwrap_or(&tex) };
        p.image(shown.id(), img, uv, Color32::WHITE);
        subject::canvas(ui, &mut st.brush, view, &resp, &p, img, out);
        if let Some(text) = subject::advice(view) {
            subject::note(&p, vis, &text);
        }
    } else if let (true, Some(before), Some(after)) = (st.compare, before, &st.look) {
        if (resp.dragged_by(egui::PointerButton::Primary) || resp.clicked())
            && let Some(at) = resp.interact_pointer_pos()
        {
            st.split = ((at.x - img.min.x) / img.width()).clamp(0.0, 1.0);
        }
        let sx = img.min.x + img.width() * st.split;
        let left = Rect::from_min_max(img.min, pos2(sx, img.max.y));
        let right = Rect::from_min_max(pos2(sx, img.min.y), img.max);
        p.image(before.id(), left, Rect::from_min_max(Pos2::ZERO, pos2(st.split, 1.0)), Color32::WHITE);
        p.image(after.id(), right, Rect::from_min_max(pos2(st.split, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        p.line_segment([pos2(sx, vis.min.y), pos2(sx, vis.max.y)], Stroke::new(2.0, Color32::WHITE));
        let knob = pos2(sx, vis.center().y);
        p.circle(knob, 12.0, theme::fade(Color32::BLACK, 0.6), Stroke::new(2.0, Color32::WHITE));
        icons::paint(&p, Icon::Compare, Rect::from_center_size(knob, Vec2::splat(13.0)), Color32::WHITE);
        let name = match st.against {
            Against::Original => tr("Before").to_owned(),
            Against::Version(id) => view.doc.history.get(id).map_or_else(|| tr("Before").to_owned(), super::super::history::Version::title),
        };
        widgets::caption(&p, vis.left_top() + vec2(10.0, 10.0), Align2::LEFT_TOP, &name);
        widgets::caption(&p, vis.right_top() + vec2(-10.0, 10.0), Align2::RIGHT_TOP, tr("After"));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    } else {
        p.image(tex.id(), img, uv, Color32::WHITE);
        wipe(ui, st, &p, img, vis);
        let text = match view.stage {
            _ if view.lit.is_some() => view.lit.map(|l| trf("What {name} changes", &[("name", &view.title(l))])),
            Stage::Whole => None,
            Stage::UpTo => (!view.sel.path.is_empty()).then(|| trf("Up to {name}", &[("name", &view.title(&view.sel.path))])),
            Stage::Only => (!view.sel.path.is_empty()).then(|| trf("Only {name}", &[("name", &view.title(&view.sel.path))])),
        };
        if let Some(text) = text {
            widgets::caption(&p, vis.left_top() + vec2(10.0, 10.0), Align2::LEFT_TOP, &text);
        }
        if view.stage == Stage::Whole && view.lit.is_none() && !st.covered {
            placing::show(ui, &mut st.placing, view, &p, img, vis, out);
        }
    }
    if view.awaits_subject() && !painting && !st.covered && st.peek.is_none() {
        subject::note(&p, vis, &subject::status(view));
    }
    if view.doc.is_blank() && st.peek.is_none() && !painting && !st.covered {
        let text = tr("Pick a preset from the Library, or drag effects here to build a look of your own");
        widgets::caption(&p, vis.center_bottom() - vec2(0.0, 14.0), Align2::CENTER_BOTTOM, text);
    }
    if busy {
        let c = pos2(rect.max.x - 20.0, rect.max.y - 20.0);
        p.circle_stroke(c, 7.0, Stroke::new(2.0, theme::fade(Color32::WHITE, 0.25)));
        let a = ui.input(|i| i.time) as f32 * 6.0;
        p.line_segment([c, c + Vec2::angled(a) * 7.0], Stroke::new(2.0, t.accent));
        ui.ctx().request_repaint();
    }
    if let Some(e) = &st.error {
        widgets::caption(&p, pos2(vis.center().x, vis.min.y + 12.0), Align2::CENTER_TOP, e);
    }
    drops(ui, view, rect, &resp, out);
}

/// The look that was just opened sweeps over the picture as it was.
fn wipe(ui: &Ui, st: &mut PictureState, p: &egui::Painter, img: Rect, vis: Rect) {
    let Some((old, since)) = &mut st.old else { return };
    // Until the new look has rendered, the old one stays.
    let k = if st.look.is_some() { widgets::ease(since.get_or_insert_with(Instant::now).elapsed().as_secs_f32() / WIPE) } else { 0.0 };
    if k >= 1.0 {
        st.old = None;
        return;
    }
    let x = img.min.x + img.width() * k;
    let rest = Rect::from_min_max(pos2(x, img.min.y), img.max);
    p.image(old.id(), rest, Rect::from_min_max(pos2(k, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    if k > 0.0 {
        p.line_segment([pos2(x, vis.min.y), pos2(x, vis.max.y)], Stroke::new(2.0, theme::fade(Color32::WHITE, 0.9)));
    }
    ui.ctx().request_repaint();
}

/// Something from the library dropped on the picture goes on it.
fn drops(ui: &Ui, view: &View<'_>, rect: Rect, resp: &egui::Response, out: &mut Vec<Intent>) {
    let Some(what) = resp.dnd_hover_payload::<Dragged>() else { return };
    let Dragged::Item(id) = &*what else { return };
    let opens = view.doc.is_blank() && super::sort_of(view, id) == Sort::Preset;
    let text = if opens { tr("Drop to put this look on your picture") } else { tr("Drop to add it to your look") };
    let p = ui.painter_at(rect);
    p.rect_stroke(rect.shrink(2.0), 0.0, Stroke::new(2.0, tokens().accent), egui::StrokeKind::Inside);
    widgets::caption(&p, rect.center(), Align2::CENTER_CENTER, text);
    if let Some(d) = resp.dnd_release_payload::<Dragged>()
        && let Dragged::Item(id) = &*d
    {
        out.push(if opens { Intent::Open(id.clone()) } else { Intent::Use(id.clone()) });
    }
}

fn toolbar(ui: &mut Ui, st: &mut PictureState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    ui.painter().rect_filled(strip, 0.0, t.chrome);
    let mut bar = ui
        .new_child(egui::UiBuilder::new().max_rect(strip.shrink2(vec2(8.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut bar;
    ui.set_clip_rect(strip);
    ui.spacing_mut().item_spacing.x = 6.0;
    let wide = strip.width() > 640.0;
    ui.spacing_mut().item_spacing.x = 4.0;
    let tip = tr("Point here to see your picture without the look");
    let r = if wide {
        icons::worded(ui, Icon::Eye, tr("Original"), tip, false)
    } else {
        icons::button(ui, Icon::Eye, 22.0, tip, Weight::Normal)
    };
    if r.hovered() {
        out.push(Intent::Peek(Peek::Original));
    }
    let mut compare = st.compare;
    let tip = tr("Compare before and after, side by side");
    let c = if wide {
        icons::worded(ui, Icon::Compare, tr("Compare"), tip, compare)
    } else {
        icons::button(ui, Icon::Compare, 22.0, tip, if compare { Weight::On } else { Weight::Normal })
    };
    if c.clicked() {
        compare = !compare;
        out.push(Intent::Act(Action::ToggleCompare));
    }
    let editing = view.subject.editing;
    let tip = tr(Action::EditSubject.info().help);
    let s = if strip.width() > 800.0 {
        icons::worded(ui, Icon::Subject, tr("Subject"), tip, editing)
    } else {
        icons::button(ui, Icon::Subject, 22.0, tr("Subject"), if editing { Weight::On } else { Weight::Normal })
    };
    if s.clicked() {
        out.push(Intent::Subject(Do::Edit(!editing)));
    }
    if compare {
        let now = match st.against {
            Against::Original => tr("with the original").to_owned(),
            Against::Version(id) => {
                trf("with “{name}”", &[("name", &view.doc.history.get(id).map(super::super::history::Version::title).unwrap_or_default())])
            }
        };
        ui.menu_button(RichText::new(now).color(t.text_dim), |ui| {
            widgets::menu_room(ui);
            if ui.selectable_label(st.against == Against::Original, tr("The original picture")).clicked() {
                out.push(Intent::Against(Against::Original));
                ui.close();
            }
            ui.separator();
            widgets::menu_note(ui, tr("A version from the timeline"));
            let mut kept: Vec<_> = view.doc.history.iter().filter(|v| v.is_milestone()).collect();
            kept.reverse();
            for v in kept.iter().take(12) {
                if ui.selectable_label(st.against == Against::Version(v.id), v.title()).clicked() {
                    out.push(Intent::Against(Against::Version(v.id)));
                    ui.close();
                }
            }
        });
    }
    widgets::bar_divider(ui);
    if view.sel.path.is_empty() {
        let what = if view.doc.is_blank() { tr("No look yet") } else { view.doc.look_name() };
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(what).color(t.text)).truncate());
    } else {
        let mut stage = view.stage;
        let items = [
            (Stage::Whole, tr("Whole look"), tr("Your picture through every block")),
            (Stage::UpTo, tr("Up to this block"), tr("Stop after the selected block")),
            (Stage::Only, tr("Only this block"), tr("The selected block alone, on your picture")),
        ];
        let room = if wide { 330.0 } else { strip.width() - 230.0 };
        if widgets::segmented_or_menu(ui, &items, &mut stage, room) {
            out.push(Intent::Stage(stage));
        }
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if wide {
            ui.menu_button(RichText::new(tr(st.quality.label())).color(t.text_dim), |ui| {
                widgets::menu_room(ui);
                for q in Quality::ALL {
                    if ui.selectable_label(st.quality == q, tr(q.label())).on_hover_text(tr(q.explain())).clicked() {
                        st.quality = q;
                        ui.close();
                    }
                }
            });
        }
        let mut zoom_to = None;
        ui.menu_button(RichText::new(format!("{:.0}%", st.zoom * 100.0)).monospace(), |ui| {
            widgets::menu_room(ui);
            if ui.button(tr("Fit in view")).clicked() {
                zoom_to = Some(None);
                ui.close();
            }
            for k in [0.5, 1.0, 2.0, 4.0] {
                if ui.button(format!("{:.0}%", k * 100.0)).clicked() {
                    zoom_to = Some(Some(k));
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(tr("Zoom (scroll with Ctrl, or double-click the picture)"));
        match zoom_to {
            Some(None) => st.fit(),
            Some(Some(k)) => st.view_zoom = Some(k / ui.ctx().pixels_per_point()),
            None => {}
        }
    });
}

/// Zoom and pan: Ctrl+scroll (or a pinch) zooms about the pointer, scrolling pans when zoomed,
/// a double-click goes between fitting the picture and 100 %, and a middle-button drag (or a
/// drag when not comparing) pans. While the subject is painted, dragging paints, and pans with the
/// space bar held.
fn navigate(ui: &Ui, st: &mut PictureState, resp: &egui::Response, rect: Rect, pic: Vec2, fit_k: f32, painting: bool) {
    let Some(pointer) = ui.input(|i| i.pointer.hover_pos()).filter(|_| resp.contains_pointer() || resp.dragged()) else { return };
    let k = st.view_zoom.unwrap_or(fit_k);
    let center = match st.view_zoom {
        None => rect.center(),
        Some(_) => rect.center() - (st.center.to_vec2() - Vec2::splat(0.5)) * pic * k,
    };
    // The picture point under the pointer (0–1).
    let under = (((pointer - center) / (pic * k)) + Vec2::splat(0.5)).to_pos2();
    let zoom_to = |st: &mut PictureState, new_k: f32| {
        let new_k = new_k.clamp(fit_k.min(0.02), 16.0);
        if new_k <= fit_k * 1.001 {
            st.fit();
            return;
        }
        // Keep the point under the pointer where it is.
        let center = under.to_vec2() - (pointer - rect.center()) / (pic * new_k);
        st.view_zoom = Some(new_k);
        st.center = center.to_pos2().clamp(Pos2::ZERO, pos2(1.0, 1.0));
    };
    let zoom_delta = ui.input(|i| i.zoom_delta());
    if (zoom_delta - 1.0).abs() > 1e-4 {
        zoom_to(st, k * zoom_delta);
    } else if st.view_zoom.is_some() {
        let scroll = ui.input(|i| i.smooth_scroll_delta);
        if scroll != Vec2::ZERO {
            st.center = (st.center - scroll / (pic * k)).clamp(Pos2::ZERO, pos2(1.0, 1.0));
        }
    }
    if resp.double_clicked() && !painting {
        if st.view_zoom.is_some() { st.fit() } else { zoom_to(st, 1.0 / ui.ctx().pixels_per_point()) }
    }
    let pan = resp.dragged_by(egui::PointerButton::Middle)
        || (st.view_zoom.is_some()
            && resp.dragged_by(egui::PointerButton::Primary)
            && if painting { subject::is_hand(ui) } else { !st.compare });
    if pan && st.view_zoom.is_some() {
        st.center = (st.center - resp.drag_delta() / (pic * k)).clamp(Pos2::ZERO, pos2(1.0, 1.0));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}
