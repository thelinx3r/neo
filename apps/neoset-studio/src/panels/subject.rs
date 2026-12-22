//! The subject of the picture: what is known about it, the brush that puts it right, and the
//! small picture of it beside the settings that work around it.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke as Line, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use neosubject::{Method, Model, Stroke};

use super::{Ask, Intent, View};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::theme::{self, tokens};
use crate::widgets;

/// What is known about the picture's subject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Known {
    /// Nobody has looked for it.
    #[default]
    Not,
    Looking,
    Found,
    /// Nothing stands out: the whole picture counts as the subject.
    Nothing,
}

/// Where the outline comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The picture brought it along.
    Picture,
    Finder(Method),
    /// Painted from nothing.
    Hand,
}

/// A finder being downloaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coming {
    pub model: Model,
    pub share: f32,
}

/// What the views show of the subject. The app keeps it up to date.
#[derive(Default)]
pub struct Subject {
    pub known: Known,
    pub by: Option<By>,
    /// How far a search is, while one runs.
    pub search: Option<(Method, f32)>,
    /// Whether the brush is out.
    pub editing: bool,
    /// Strokes that were taken back.
    pub undone: Vec<Stroke>,
    /// The picture's surroundings darkened, to lay over it.
    pub shade: Option<TextureHandle>,
    /// A small picture of the subject.
    pub card: Option<TextureHandle>,
    /// Counts up whenever the outline on the picture changes.
    pub rev: u64,
    /// Whether it is looked for without being asked.
    pub auto: bool,
    pub method: Method,
    /// What that method comes down to on this computer.
    pub settled: Method,
    pub downloads: Vec<Coming>,
}

impl std::fmt::Debug for Subject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subject").field("known", &self.known).field("by", &self.by).field("editing", &self.editing).finish_non_exhaustive()
    }
}

/// What a person does about the subject.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Take the brush out, or put it away.
    Edit(bool),
    Paint(Stroke),
    /// Look for it, or look again: what was painted is let go.
    Find,
    /// Begin with nothing chosen and paint all of it.
    FromNothing,
    /// Look for it in every picture without being asked, or stop doing so.
    Auto(bool),
    Use(Method),
    Get(Model),
    Stop(Model),
    Remove(Model),
}

fn act(d: Do) -> Intent {
    Intent::Subject(d)
}

/// The finder's name for people.
pub fn method_label(m: Method) -> &'static str {
    match m {
        Method::Best => "The best one here",
        Method::Instant => "Instant",
        Method::Precise => "Precise",
        Method::Finest => "Finest",
    }
}

/// The finder a model is for.
pub fn method_of(model: Model) -> Method {
    match model {
        Model::Precise => Method::Precise,
        Model::Finest => Method::Finest,
    }
}

pub fn model_label(model: Model) -> &'static str {
    method_label(method_of(model))
}

/// One line on how things stand.
pub fn status(view: &View<'_>) -> String {
    let s = view.subject;
    if let Some((m, k)) = s.search {
        let pct = format!("{:.0}", k * 100.0);
        return if m == Method::Instant {
            tr("Finding the subject…").to_owned()
        } else if s.known == Known::Found {
            trf("Making the outline precise… {pct}%", &[("pct", &pct)])
        } else {
            trf("Finding the subject… {pct}%", &[("pct", &pct)])
        };
    }
    let painted = !view.doc.painted.strokes.is_empty();
    match (s.known, s.by) {
        (Known::Not, _) => tr("Not looked for yet").to_owned(),
        (Known::Looking, _) => tr("Finding the subject…").to_owned(),
        (_, Some(By::Hand)) => tr("Painted by you").to_owned(),
        (_, _) if painted => tr("Found by itself, put right by you").to_owned(),
        (Known::Nothing, _) => tr("Nothing stands out: the whole picture counts").to_owned(),
        (Known::Found, _) => tr("Found by itself").to_owned(),
    }
}

/// The subject beside the settings that depend on it: a picture of it, how it was found, and the
/// way to put it right.
pub fn card(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let s = view.subject;
    egui::Frame::new().fill(t.field).corner_radius(t.radius).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let aspect = view.photo.width.max(1) as f32 / view.photo.height.max(1) as f32;
        let h = (ui.available_width() * 0.42 / aspect).clamp(56.0, 92.0);
        ui.horizontal(|ui| {
            let (pic, resp) = ui.allocate_exact_size(vec2((h * aspect).min(ui.available_width() * 0.5), h), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("The subject: click to put it right")));
            widgets::thumb(ui, s.card.as_ref(), pic, 5, false);
            let hot = resp.hovered();
            ui.painter().rect_stroke(
                pic,
                5.0,
                Line::new(if hot { 1.5 } else { 1.0 }, if hot { t.accent } else { t.field_border }),
                egui::StrokeKind::Inside,
            );
            if s.search.is_some() {
                spinner(ui, pic.right_bottom() - vec2(12.0, 12.0));
            }
            if resp.on_hover_text(tr("Click to put it right with a brush")).clicked() {
                out.push(act(Do::Edit(true)));
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(tr("The subject")).font(theme::semibold(12.0)));
                ui.add(egui::Label::new(RichText::new(status(view)).size(11.0).color(t.text_dim)).wrap());
                ui.add_space(2.0);
                if s.known == Known::Not {
                    if widgets::pill_primary(ui, tr("Find It")).clicked() {
                        out.push(act(Do::Find));
                    }
                } else if s.editing {
                    if widgets::pill_primary(ui, tr("Done")).clicked() {
                        out.push(act(Do::Edit(false)));
                    }
                } else if widgets::pill(ui, tr("Fix with a Brush")).clicked() {
                    out.push(act(Do::Edit(true)));
                }
            });
        });
        better(ui, view, out);
    });
}

/// Offers the precise finder where the instant one did the work.
fn better(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    let s = view.subject;
    let t = tokens();
    if let Some(c) = s.downloads.first() {
        ui.add_space(4.0);
        let r = ui.add(egui::ProgressBar::new(c.share).desired_height(5.0).fill(t.accent));
        r.on_hover_text(tr("The precise finder is on its way"));
        return;
    }
    if s.by == Some(By::Finder(Method::Instant)) && s.settled == Method::Instant && s.method != Method::Instant {
        ui.add_space(3.0);
        let text = trf("Cleaner outlines: a free download, {size}…", &[("size", &Model::Precise.size_label())]);
        let r = ui.add(egui::Button::new(RichText::new(text).size(11.0).color(t.accent)).frame(false));
        if r.on_hover_text(tr("The precise finder sees hair, fur and thin things, and what the instant one misses")).clicked() {
            out.push(Intent::Ask(Ask::Subject));
        }
    }
}

fn spinner(ui: &Ui, c: Pos2) {
    let p = ui.painter();
    p.circle_filled(c, 8.0, Color32::from_black_alpha(150));
    p.circle_stroke(c, 5.0, Line::new(1.5, theme::fade(Color32::WHITE, 0.25)));
    let a = ui.input(|i| i.time) as f32 * 6.0;
    p.line_segment([c, c + Vec2::angled(a) * 5.0], Line::new(1.5, tokens().accent));
    ui.ctx().request_repaint();
}

// ------------------------------------------------------------------------------------------------
// The brush

/// What is being painted right now, as a picture of its own: a stroke that crosses itself must not
/// grow darker there.
struct Trail {
    cover: Vec<u8>,
    size: [usize; 2],
    tex: TextureHandle,
    /// The outline it was painted on; once that has changed, the trail has done its job.
    on: u64,
}

/// The brush, as the person has set it.
pub struct Brush {
    pub add: bool,
    /// Its radius as a share of the picture's shorter side.
    pub radius: f32,
    pub softness: f32,
    /// Whether strokes stop at the picture's edges.
    pub snap: bool,
    /// Show the look while painting, not the outline.
    pub result: bool,
    stroke: Option<Stroke>,
    trail: Option<Trail>,
}

impl Default for Brush {
    fn default() -> Self {
        Self { add: true, radius: 0.05, softness: 0.25, snap: true, result: false, stroke: None, trail: None }
    }
}

impl std::fmt::Debug for Brush {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Brush").field("add", &self.add).field("radius", &self.radius).finish_non_exhaustive()
    }
}

/// The smallest and the largest brush.
const RADII: std::ops::RangeInclusive<f32> = 0.004..=0.3;
/// Long side of the picture of a stroke while it is painted.
const TRAIL: f32 = 640.0;

/// The bar over the picture while the brush is out.
pub fn strip(ui: &mut Ui, b: &mut Brush, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::mix(t.chrome, t.accent, 0.16));
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Line::new(1.0, theme::fade(t.accent, 0.6)));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 4.0))).layout(layout).id_salt("brush"));
    let ui = &mut bar;
    ui.set_clip_rect(rect);
    ui.spacing_mut().item_spacing.x = 6.0;
    let (wide, roomy) = (rect.width() > 780.0, rect.width() > 1000.0);
    let items = [
        (true, tr("Add"), tr("Paint over what belongs to the subject")),
        (false, tr("Take away"), tr("Paint over what does not belong to it (or hold Alt)")),
    ];
    ui.scope(|ui| {
        ui.set_max_width(170.0);
        widgets::segmented(ui, &items, &mut b.add);
    });
    let word = |ui: &mut Ui, text: &str| {
        if wide {
            ui.label(RichText::new(text).size(11.5).color(t.text_dim));
        }
    };
    word(ui, tr("Size"));
    let mut size = f64::from(b.radius);
    let range = f64::from(*RADII.start())..=f64::from(*RADII.end());
    widgets::slider(ui, &mut size, range, true, if roomy { 120.0 } else { 74.0 }, None, tr("Brush size"))
        .on_hover_text(tr("How large the brush is ([ and ] change it too)"));
    b.radius = size as f32;
    word(ui, tr("Soft"));
    let mut soft = f64::from(b.softness);
    widgets::slider(ui, &mut soft, 0.0..=1.0, false, if roomy { 80.0 } else { 54.0 }, None, tr("Brush softness"))
        .on_hover_text(tr("How much the brush fades out towards its rim"));
    b.softness = soft as f32;
    if widgets::chip(ui, if wide { tr("Follow edges") } else { tr("Edges") }, b.snap, None)
        .on_hover_text(tr("A stroke stops at the edges in the picture, so you can paint roughly"))
        .clicked()
    {
        b.snap = !b.snap;
    }
    widgets::bar_divider(ui);
    let painted = &view.doc.painted.strokes;
    ui.add_enabled_ui(!painted.is_empty(), |ui| {
        if icons::button(ui, Icon::Undo, 22.0, tr("Take back the last stroke"), Weight::Normal).clicked() {
            out.push(Intent::Act(crate::actions::Action::Undo));
        }
    });
    ui.add_enabled_ui(!view.subject.undone.is_empty(), |ui| {
        if icons::button(ui, Icon::Redo, 22.0, tr("Paint that stroke again"), Weight::Normal).clicked() {
            out.push(Intent::Act(crate::actions::Action::Redo));
        }
    });
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if widgets::pill_primary(ui, tr("Done")).on_hover_text(tr("Put the brush away (Escape)")).clicked() {
            out.push(act(Do::Edit(false)));
        }
        let more = icons::button(ui, Icon::Dots, 22.0, tr("Other ways to choose the subject"), Weight::Normal);
        egui::Popup::menu(&more).show(|ui| {
            ui.set_min_width(230.0);
            if widgets::menu_line(ui, Some(Icon::Search), tr("Find the subject again"), "", true)
                .on_hover_text(tr("Lets go of everything painted and looks anew"))
                .clicked()
            {
                out.push(act(Do::Find));
                ui.close();
            }
            if widgets::menu_line(ui, Some(Icon::Brush), tr("Paint it from nothing"), "", true)
                .on_hover_text(tr("Begin with nothing chosen: only what you paint is the subject"))
                .clicked()
            {
                out.push(act(Do::FromNothing));
                ui.close();
            }
            ui.separator();
            if widgets::menu_line(ui, None, tr("How it is found…"), "", true).clicked() {
                out.push(Intent::Ask(Ask::Subject));
                ui.close();
            }
        });
        let items = [
            (false, tr("Outline"), tr("Your picture, with everything but the subject darkened")),
            (true, tr("Result"), tr("The look, so you see what each stroke does to it")),
        ];
        ui.scope(|ui| {
            ui.set_max_width(140.0);
            widgets::segmented(ui, &items, &mut b.result);
        });
    });
}

/// Paints on the picture, shown at `img` within `vis`.
pub fn canvas(ui: &Ui, b: &mut Brush, view: &View<'_>, resp: &egui::Response, p: &egui::Painter, img: Rect, out: &mut Vec<Intent>) {
    let t = tokens();
    let s = view.subject;
    if !b.result
        && let Some(shade) = &s.shade
    {
        p.image(shade.id(), img, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    if !ui.ctx().text_edit_focused() {
        let by =
            ui.input(|i| f32::from(i8::from(i.key_pressed(egui::Key::CloseBracket)) - i8::from(i.key_pressed(egui::Key::OpenBracket))));
        if by != 0.0 {
            b.radius = (b.radius * 1.2f32.powf(by)).clamp(*RADII.start(), *RADII.end());
        }
    }
    let short = img.width().min(img.height()).max(1.0);
    let (pointer, pressed, down, alt) =
        ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers.alt));
    let place = |at: Pos2| [(at.x - img.left()) / img.width().max(1.0), (at.y - img.top()) / img.height().max(1.0)];
    if pressed
        && !is_hand(ui)
        && resp.contains_pointer()
        && let Some(at) = pointer
    {
        let stroke = Stroke { add: b.add != alt, radius: b.radius, softness: b.softness, snap: b.snap, points: vec![place(at)] };
        let mut trail = Trail::new(ui, img, s.rev);
        trail.stamp(&stroke, stroke.points[0], stroke.points[0]);
        (b.trail, b.stroke) = (Some(trail), Some(stroke));
    } else if let (Some(stroke), Some(at), true) = (&mut b.stroke, pointer, down) {
        let (last, next) = (stroke.points[stroke.points.len() - 1], place(at));
        let gone = vec2((next[0] - last[0]) * img.width(), (next[1] - last[1]) * img.height()).length();
        if gone > (stroke.radius * short * 0.12).max(1.5) {
            stroke.points.push(next);
            if let Some(trail) = &mut b.trail {
                trail.stamp(stroke, last, next);
            }
        }
    }
    if !down && let Some(stroke) = b.stroke.take() {
        out.push(act(Do::Paint(stroke)));
    }
    // The stroke stays on show until the outline has taken it in.
    if b.stroke.is_none() && b.trail.as_ref().is_some_and(|x| x.on != s.rev) {
        b.trail = None;
    }
    if let Some(trail) = &b.trail {
        p.image(trail.tex.id(), img, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    if let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|_| resp.contains_pointer() || b.stroke.is_some()) {
        let r = (b.radius * short).max(1.5);
        let add = b.stroke.as_ref().map_or(b.add != alt, |s| s.add);
        p.circle_stroke(at, r, Line::new(3.0, Color32::from_black_alpha(110)));
        p.circle_stroke(at, r, Line::new(1.5, Color32::WHITE));
        let inner = r * (1.0 - b.softness);
        if b.softness > 0.03 && inner > 3.0 {
            p.circle_stroke(at, inner, Line::new(1.0, theme::fade(Color32::WHITE, 0.35)));
        }
        let ink = if add { t.ok } else { t.danger };
        // Beside a small brush, inside a large one.
        let c = if r > 16.0 { at } else { at + Vec2::splat(r * 0.71 + 9.0) };
        p.circle_filled(c, 7.0, Color32::from_black_alpha(130));
        icons::paint(p, if add { Icon::Plus } else { Icon::Minus }, Rect::from_center_size(c, Vec2::splat(11.0)), ink);
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
}

/// Whether dragging moves the picture instead of painting.
pub fn is_hand(ui: &Ui) -> bool {
    ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().text_edit_focused()
}

/// What to say at the foot of the picture while the brush is out.
pub fn advice(view: &View<'_>) -> Option<String> {
    let s = view.subject;
    match s.known {
        _ if s.search.is_some() => Some(status(view)),
        Known::Nothing => Some(tr("Nothing stands out in this picture: paint over what should be the subject").to_owned()),
        _ if view.doc.painted.is_empty() => Some(tr("Paint over what is missing. Hold Alt to take something away.").to_owned()),
        _ => None,
    }
}

impl Trail {
    fn new(ui: &Ui, img: Rect, on: u64) -> Self {
        let k = TRAIL / img.width().max(img.height()).max(1.0);
        let size = [(img.width() * k).round().max(1.0) as usize, (img.height() * k).round().max(1.0) as usize];
        let clear = egui::ColorImage::filled(size, Color32::TRANSPARENT);
        let tex = ui.ctx().load_texture("stroke", clear, TextureOptions::LINEAR);
        Self { cover: vec![0; size[0] * size[1]], size, tex, on }
    }

    /// Lays the brush over the way from `a` to `b`.
    fn stamp(&mut self, s: &Stroke, a: [f32; 2], b: [f32; 2]) {
        let [w, h] = self.size;
        let at = |p: [f32; 2]| vec2(p[0] * w as f32, p[1] * h as f32);
        let (a, b) = (at(a), at(b));
        let r = (s.radius * w.min(h) as f32).max(0.8);
        let inner = r * (1.0 - s.softness);
        let span = |lo: f32, hi: f32, n: usize| (lo - r - 1.0).clamp(0.0, n as f32) as usize..(hi + r + 2.0).clamp(0.0, n as f32) as usize;
        let (xs, ys) = (span(a.x.min(b.x), a.x.max(b.x), w), span(a.y.min(b.y), a.y.max(b.y), h));
        if xs.is_empty() || ys.is_empty() {
            return;
        }
        let ink = if s.add { tokens().ok } else { tokens().danger };
        let d = b - a;
        let mut part = Vec::with_capacity(xs.len() * ys.len());
        for y in ys.clone() {
            for x in xs.clone() {
                let v = vec2(x as f32 + 0.5, y as f32 + 0.5) - a;
                let k = (v.dot(d) / d.length_sq().max(1e-6)).clamp(0.0, 1.0);
                let far = (v - d * k).length();
                let c = 1.0 - neofx::color::smoothstep(inner - 0.5, r + 0.5, far);
                let o = &mut self.cover[y * w + x];
                *o = (*o).max((c * 255.0) as u8);
                part.push(theme::fade(ink, f32::from(*o) / 255.0 * 0.5));
            }
        }
        let area = egui::ColorImage::new([xs.len(), ys.len()], part);
        self.tex.set_partial([xs.start, ys.start], area, TextureOptions::LINEAR);
    }
}

// ------------------------------------------------------------------------------------------------
// How it is found

/// The finders to choose from, what they are good at, and getting them.
pub fn finders(ui: &mut Ui, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let s = view.subject;
    let mut auto = s.auto;
    if ui
        .checkbox(&mut auto, tr("Find the subject by itself"))
        .on_hover_text(tr("Off: blocks that need a subject use the whole picture until you ask"))
        .changed()
    {
        out.push(act(Do::Auto(auto)));
    }
    ui.add_space(8.0);
    let rows = [
        (Method::Instant, tr("Built in. About a second. Good where the subject stands out clearly.")),
        (Method::Precise, tr("Sees people, animals and things, with hair, fur and thin parts. A few seconds for each picture.")),
        (Method::Finest, tr("The same with the finest edges. Slow, and needs about 5 GB of free memory.")),
    ];
    for (m, about) in rows {
        let ready = m.ready();
        let used = s.settled == m;
        let line = if used { Line::new(1.5, t.accent) } else { Line::new(1.0, t.card_border) };
        egui::Frame::new().fill(t.card).stroke(line).corner_radius(t.radius_lg).inner_margin(12.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr(method_label(m))).font(theme::semibold(13.5)));
                if used {
                    widgets::badge(ui, tr("In use"), t.accent);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| get(ui, m, ready, used, s, out));
            });
            ui.add(egui::Label::new(RichText::new(about).size(12.0).color(t.text_dim)).wrap());
            if let Some(c) = m.model().and_then(|model| s.downloads.iter().find(|c| c.model == model)) {
                ui.add_space(4.0);
                ui.add(egui::ProgressBar::new(c.share).desired_height(6.0).fill(t.accent));
                let of = c.model.bytes() as f64 / 1e6;
                let done = trf("{done} of {all} MB", &[("done", &format!("{:.0}", of * f64::from(c.share))), ("all", &format!("{of:.0}"))]);
                ui.label(RichText::new(done).size(11.0).color(t.text_dim));
            }
        });
        ui.add_space(6.0);
    }
    let key = if Model::ALL.iter().all(|m| m.built_in()) {
        "Precise and Finest are {credit}. They came with this copy of NeoSet and work without the internet: \
         your pictures never leave this computer."
    } else {
        "Precise and Finest are {credit}. They come once from their author's page on GitHub and then work without the internet: \
         your pictures never leave this computer."
    };
    let text = trf(key, &[("credit", Model::Precise.credit())]);
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(t.text_faint)).wrap());
}

/// What can be done about one finder.
fn get(ui: &mut Ui, m: Method, ready: bool, used: bool, s: &Subject, out: &mut Vec<Intent>) {
    if let Some(model) = m.model() {
        if s.downloads.iter().any(|c| c.model == model) {
            if widgets::pill(ui, tr("Stop")).on_hover_text(tr("What has arrived is kept for the next try")).clicked() {
                out.push(act(Do::Stop(model)));
            }
            return;
        }
        if !ready {
            let word = if model.part_done() > 0.0 { "Go On Downloading ({size})" } else { "Download ({size}, Free)" };
            if widgets::pill_primary(ui, trf(word, &[("size", &model.size_label())])).clicked() {
                out.push(act(Do::Get(model)));
            }
            return;
        }
        if model.built_in() {
            widgets::badge(ui, tr("Built in"), tokens().text_dim).on_hover_text(tr("It came with this copy of NeoSet"));
        } else {
            let bin = icons::button(ui, Icon::Trash, 22.0, tr("Delete it from this computer"), Weight::Faint);
            if bin.clicked() {
                out.push(act(Do::Remove(model)));
            }
        }
    }
    if !used && widgets::pill(ui, tr("Use This")).clicked() {
        out.push(act(Do::Use(m)));
    }
}

/// The bubble on a dark ground that says what is going on, at the foot of the picture.
pub fn note(p: &egui::Painter, vis: Rect, text: &str) {
    let at = vis.center_bottom() - vec2(0.0, 14.0);
    let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(12.5), Color32::WHITE);
    let r = Align2::CENTER_BOTTOM.anchor_size(at, g.size() + vec2(24.0, 12.0));
    p.rect_filled(r, 14.0, Color32::from_black_alpha(175));
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
}
