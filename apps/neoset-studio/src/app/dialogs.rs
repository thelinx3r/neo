//! What opens over the views: the start screen, finding anything, adding a block, saving a
//! preset, making a control, and the few small questions.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use neodag::project::{self, LOOK, VIA};
use neodag::search::folded;
use neodag::{Command, Node, NodeId, controls};

use super::bars::brand_mark;
use super::{Studio, Tone, view};
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::face::Face;
use crate::panels::inspector::MINE;
use crate::panels::library::{Order, grid, shelve};
use crate::panels::{Ask, Intent, Path, ThumbKey, View, want_thumb};
use crate::samples::Sample;
use crate::shelves::{self, Sort};
use crate::theme::{self, tokens};
use crate::widgets;

#[derive(Debug, Default)]
pub(super) struct Palette {
    query: String,
    index: usize,
}

/// Choosing something to add, or to put in a block's place.
#[derive(Debug)]
struct Adding {
    parent: NodeId,
    index: Option<usize>,
    pos: Option<[f32; 2]>,
    replace: Option<Path>,
    query: String,
    sort: Option<Sort>,
    fresh: bool,
}

/// Saving the look, or a block, as a preset.
#[derive(Debug)]
struct Saving {
    path: Path,
    name: String,
    description: String,
    tags: String,
    /// The person's own preset to update instead of making a new one.
    into: Option<(NodeId, String)>,
    update: bool,
    fresh: bool,
}

#[derive(Debug, Default)]
pub(super) struct Dialogs {
    pub(super) welcome: bool,
    start: Welcome,
    pub(super) palette: Option<Palette>,
    pub(super) shortcuts: bool,
    pub(super) about: bool,
    /// Choosing how the subject is found.
    pub(super) subject: bool,
    adding: Option<Adding>,
    saving: Option<Saving>,
    control: Option<String>,
    version: Option<(u32, String)>,
    delete: Option<NodeId>,
}

impl Dialogs {
    /// Whether the start screen is still showing its looks one by one.
    pub(super) fn is_moving(&self) -> bool {
        self.welcome && self.start.moving
    }

    pub(super) fn is_open(&self) -> bool {
        self.welcome
            || self.palette.is_some()
            || self.shortcuts
            || self.about
            || self.subject
            || self.adding.is_some()
            || self.saving.is_some()
            || self.control.is_some()
            || self.version.is_some()
            || self.delete.is_some()
    }
}

/// The presets the start screen shows: one of each world.
const HERO: [&str; 10] = [
    "s.neon_noir",
    "l.watercolour_journal",
    "l.gallery_screenprint",
    "l.golden_seams",
    "l.silk_embroidery",
    "l.swirling_night",
    "l.hero_entrance",
    "l.torn_collage",
    "l.boulevard_sunset",
    "l.sticker_pop",
];
/// On the start screen each look sweeps over the picture, one card after the other.
const SWEEP: f32 = 0.9;
const STAGGER: f32 = 0.09;

/// The start screen while it is open.
#[derive(Debug, Default)]
pub(super) struct Welcome {
    /// Since when each card's look has been there to show.
    shown: HashMap<NodeId, Instant>,
    /// The picture they are shown on.
    picture: u64,
    /// Whether anything still sweeps.
    moving: bool,
}

/// A dialog's window: its title, a way out, and its content. Returns whether to close it.
pub(super) fn modal(ctx: &egui::Context, id: &str, title: &str, width: f32, body: impl FnOnce(&mut Ui) -> bool) -> bool {
    let t = tokens();
    let mut close = false;
    let frame = egui::Frame::new()
        .fill(t.chrome)
        .stroke(Stroke::new(1.0, t.field_border))
        .corner_radius(12)
        .inner_margin(18.0)
        .shadow(egui::Shadow { offset: [0, 14], blur: 50, spread: 0, color: Color32::from_black_alpha(170) });
    let m = egui::Modal::new(egui::Id::unique(id)).frame(frame).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
        let width = width.min(ctx.content_rect().width() - 80.0);
        ui.set_width(width);
        if !title.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(theme::semibold(16.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = icons::button(ui, Icon::Close, 22.0, tr("Close"), Weight::Normal).clicked();
                });
            });
            ui.add_space(6.0);
        }
        body(ui)
    });
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    close || m.inner || esc || m.should_close()
}

impl Studio {
    /// Opens the dialog something asked for.
    pub(super) fn ask(&mut self, a: Ask) {
        match a {
            Ask::Save(path) => {
                let g = self.doc.graph();
                let Some(n) = project::node_at(g, &path) else { return };
                if n.inputs().is_empty() && !n.is_genesis() {
                    self.notify(Tone::Info, tr("Open a preset or build a look first"));
                    return;
                }
                let base =
                    n.based_on.as_deref().and_then(|b| project::public(g, b)).or_else(|| self.doc.origin().filter(|_| path.is_empty()));
                let into = if path.is_empty() { self.doc.preset().map(|p| (p.id.clone(), p.name.clone())) } else { None };
                let mut name = crate::doc::block_title(g, &path);
                // A changed copy of a preset needs a name of its own.
                if path.is_empty() && (name == tr("New look") || base.is_some_and(|b| tr(&b.name) == name || b.name == name)) {
                    name = base.map_or_else(|| tr("My look").to_owned(), |b| trf("My {name}", &[("name", tr(&b.name))]));
                }
                self.dialogs.saving = Some(Saving {
                    path,
                    name,
                    description: base.map(|b| b.description.clone()).unwrap_or_default(),
                    tags: base.map(|b| b.tags.join(", ")).unwrap_or_default(),
                    update: into.is_some(),
                    into,
                    fresh: true,
                });
            }
            Ask::Add { parent, index, pos } => {
                self.dialogs.adding = Some(Adding { parent, index, pos, replace: None, query: String::new(), sort: None, fresh: true });
            }
            Ask::Replace(path) => {
                let Some((parent, _)) = project::edge_at(self.doc.graph(), &path) else { return };
                self.dialogs.adding =
                    Some(Adding { parent, index: None, pos: None, replace: Some(path), query: String::new(), sort: None, fresh: true });
            }
            Ask::Control => self.dialogs.control = Some(String::new()),
            Ask::Version(v) => {
                let name = self.doc.history.get(v).and_then(|x| x.name.clone()).unwrap_or_default();
                self.dialogs.version = Some((v, name));
            }
            Ask::Delete(id) => self.dialogs.delete = Some(id),
            Ask::Subject => self.dialogs.subject = true,
        }
    }

    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        if self.dialogs.welcome {
            self.welcome(ctx, out);
        }
        self.palette(ctx, out);
        self.adding(ctx, out);
        self.saving(ctx, out);
        self.new_control(ctx, out);
        self.name_version(ctx);
        self.confirm_delete(ctx);
        if self.dialogs.subject {
            let view = view!(self);
            let close = modal(ctx, "subject", tr("Finding the subject"), 520.0, |ui| {
                crate::panels::subject::finders(ui, &view, out);
                false
            });
            self.dialogs.subject = !close;
        }
        if self.dialogs.shortcuts {
            self.dialogs.shortcuts = !shortcuts(ctx);
        }
        if self.dialogs.about {
            self.dialogs.about = !about(ctx);
        }
    }

    /// The first thing a new person sees: a picture becoming ten others. Another picture, one of
    /// their own or one that comes along, changes all of them.
    fn welcome(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let t = tokens();
        self.samples.poll(ctx);
        let session = self.home.session().filter(|p| p.exists() && self.doc.is_blank());
        let mut resume = false;
        let mut explore = false;
        let mut again = self.prefs.welcome;
        let mut start = std::mem::take(&mut self.dialogs.start);
        if start.picture != self.picture.pixels() {
            start = Welcome { picture: self.picture.pixels(), ..Welcome::default() };
        }
        let view = view!(self);
        let ids = hero(&view);
        // A look of the picture before this one does not count.
        for (i, id) in ids.iter().enumerate() {
            if !start.shown.contains_key(id) && self.is_fresh(&ThumbKey::Big(id.clone())) {
                start.shown.insert(id.clone(), Instant::now() + Duration::from_secs_f32(STAGGER * i as f32));
            }
        }
        let sample = self.picture_file.as_deref().and_then(Sample::from_file);
        let screen = ctx.content_rect();
        let frame = egui::Frame::new().fill(t.dock);
        let area = egui::Modal::default_area(egui::Id::unique("welcome")).order(egui::Order::Middle);
        let m =
            egui::Modal::new(egui::Id::unique("welcome")).area(area).frame(frame).backdrop_color(Color32::TRANSPARENT).show(ctx, |ui| {
                let mut done = false;
                let (full, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
                let p = ui.painter().clone();
                // The room takes on the colours of the picture.
                if let Some(tex) = view.thumb(&ThumbKey::Block(Path::new())).or(self.panels.picture.original.as_ref()) {
                    widgets::cover(&p, tex, full, 0, Color32::from_white_alpha(26));
                }
                widgets::scrim(&p, full, 0.55);
                let wide = (full.width() - 96.0).min(1500.0);
                let columns = 5;
                let gap = 14.0;
                let rows = ids.len().div_ceil(columns);
                let w = (wide - gap * (columns - 1) as f32) / columns as f32;
                // What stands above and below the cards.
                let (head, foot) = (150.0, 76.0);
                let h = (w * 0.8).min((full.height() - 2.0 * 26.0 - head - foot) / rows as f32 - gap).max(70.0);
                let tall = head + rows as f32 * (h + gap) + foot;
                let at = full.center() - vec2(wide, tall) / 2.0;
                let top = Rect::from_min_size(at, vec2(wide, head));

                // Words on the left, the picture to start from on the right.
                let mark = Rect::from_min_size(top.min + vec2(0.0, 2.0), Vec2::splat(26.0));
                brand_mark(&p, mark);
                p.text(mark.right_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "NeoSet Studio", theme::semibold(14.0), t.text_dim);
                p.text(
                    top.min + vec2(0.0, 46.0),
                    Align2::LEFT_TOP,
                    tr("What will your picture become?"),
                    theme::semibold(34.0),
                    Color32::WHITE,
                );
                let line = tr("Choose a look to start with. You can change every part of it, and always go back.");
                p.text(top.min + vec2(1.0, 96.0), Align2::LEFT_TOP, line, FontId::proportional(14.0), t.text_dim);
                let close = Rect::from_center_size(pos2(full.right() - 28.0, full.top() + 28.0), Vec2::splat(28.0));
                done |= icons::button_at(ui, ui.scope_id().with("close"), Icon::Close, close, tr("Close"), Weight::Normal).clicked();
                // Beside the words, or smaller above them in a narrow window.
                let beside = wide > 1060.0;
                let (tile, y) = if beside { (vec2(92.0, 62.0), top.top() + 50.0) } else { (vec2(62.0, 42.0), top.top() - 4.0) };
                let mut x = top.right() - (tile.x + 8.0) * 5.0 + 8.0;
                if beside {
                    p.text(pos2(x, y - 12.0), Align2::LEFT_CENTER, tr("On this picture"), FontId::proportional(12.0), t.text_dim);
                }
                for s in Sample::PHOTOS {
                    let r = Rect::from_min_size(pos2(x, y), tile);
                    let resp = ui.interact(r, ui.scope_id().with(("sample", s)), Sense::click());
                    let label = trf("Show the looks on the {name} photo", &[("name", tr(s.label()))]);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, sample == Some(s), &label));
                    widgets::thumb(ui, self.samples.get(s), r, 7, false);
                    let line = match (sample == Some(s), resp.hovered()) {
                        (true, _) => Stroke::new(2.5, t.accent),
                        (_, true) => Stroke::new(1.5, Color32::WHITE),
                        _ => Stroke::new(1.0, theme::fade(Color32::WHITE, 0.12)),
                    };
                    p.rect_stroke(r, 7.0, line, StrokeKind::Outside);
                    if resp.on_hover_text(&label).clicked() {
                        out.push(Intent::Act(Action::Sample(s)));
                    }
                    x += tile.x + 8.0;
                }
                let r = Rect::from_min_size(pos2(x, y), tile);
                let resp = ui.interact(r, ui.scope_id().with("yours"), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Show the looks on your own picture")));
                let own = sample.is_none();
                if own && let Some(tex) = &self.panels.picture.original {
                    widgets::cover(&p, tex, r, 7, Color32::WHITE);
                    p.rect_stroke(r, 7.0, Stroke::new(2.5, t.accent), StrokeKind::Outside);
                } else {
                    p.rect_filled(r, 7.0, theme::fade(t.accent, if resp.hovered() { 0.45 } else { 0.25 }));
                    p.rect_stroke(r, 7.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
                    icons::paint(
                        &p,
                        Icon::Plus,
                        Rect::from_center_size(r.center() - vec2(0.0, tile.y * 0.15), Vec2::splat(tile.y * 0.29)),
                        Color32::WHITE,
                    );
                    p.text(
                        r.center() + vec2(0.0, tile.y * 0.21),
                        Align2::CENTER_CENTER,
                        tr("Yours…"),
                        theme::semibold(tile.y * 0.194),
                        Color32::WHITE,
                    );
                }
                if resp.on_hover_text(tr("Open a picture of your own, or drop one on the window")).clicked() {
                    out.push(Intent::Act(Action::OpenImage));
                }

                // The cards.
                let mut moving = false;
                for (i, id) in ids.iter().enumerate() {
                    let Some(n) = view.node(id) else { continue };
                    let at = pos2(top.left() + (i % columns) as f32 * (w + gap), top.bottom() + (i / columns) as f32 * (h + gap));
                    let r = Rect::from_min_size(at, vec2(w, h));
                    let resp = ui.interact(r, ui.scope_id().with(("hero", id)), Sense::click());
                    let name = tr(&n.name);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Start with {name}", &[("name", name)])));
                    let hot = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
                    let r = r.expand(5.0 * widgets::ease(hot));
                    let tex = want_thumb(&view, ThumbKey::Big(id.clone()), out);
                    let since = start.shown.get(id).map_or(0.0, |s| Instant::now().saturating_duration_since(*s).as_secs_f32());
                    let k = widgets::ease(since / SWEEP);
                    moving |= k < 1.0;
                    match (&self.panels.picture.original, tex) {
                        (Some(before), Some(after)) => widgets::reveal(&p, before, after, r, 10, k),
                        (Some(before), None) => widgets::cover(&p, before, r, 10, Color32::from_white_alpha(150)),
                        _ => {
                            p.rect_filled(r, 10.0, t.card);
                        }
                    }
                    if k > 0.35 {
                        let a = ((k - 0.35) / 0.65).clamp(0.0, 1.0);
                        let low = Rect::from_min_max(pos2(r.left(), r.bottom() - 58.0), r.max);
                        widgets::scrim_round(&p, low, 0.72 * a, 10);
                        p.text(
                            r.left_bottom() + vec2(13.0, -12.0),
                            Align2::LEFT_BOTTOM,
                            name,
                            theme::semibold(14.5),
                            theme::fade(Color32::WHITE, a),
                        );
                    }
                    let edge = theme::fade(Color32::WHITE, 0.10 + 0.8 * hot);
                    p.rect_stroke(r, 10.0, Stroke::new(1.0 + 1.5 * hot, edge), StrokeKind::Outside);
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        out.push(Intent::Open(id.clone()));
                        done = true;
                    }
                }
                start.moving = moving;
                if moving {
                    ui.ctx().request_repaint();
                }

                // Other ways to begin.
                let low = Rect::from_min_size(pos2(top.left(), top.bottom() + rows as f32 * (h + gap) + 12.0), vec2(wide, 40.0));
                let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(low).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let ui = &mut bar;
                ui.spacing_mut().item_spacing.x = 10.0;
                let count = view.doc.library().nodes().filter(|n| crate::panels::sort_of(&view, &n.id) == Sort::Preset).count();
                if widgets::pill_primary(ui, trf("See All {n} Presets", &[("n", &count.to_string())])).clicked() {
                    done = true;
                }
                if session.is_some() && widgets::pill(ui, tr("Carry On Where You Left Off")).clicked() {
                    resume = true;
                    done = true;
                }
                if widgets::pill(ui, tr("Explore by Picture"))
                    .on_hover_text(tr("Click the best of nine pictures, and eight more grow around it"))
                    .clicked()
                {
                    out.push(Intent::Act(Action::Switch(crate::workspace::Workspace::Explore)));
                    explore = true;
                    done = true;
                }
                if widgets::pill(ui, tr("Start from Scratch"))
                    .on_hover_text(tr("An empty look, and everything to build one with"))
                    .clicked()
                {
                    out.push(Intent::Act(Action::Switch(crate::workspace::Workspace::Build)));
                    done = true;
                }
                if widgets::pill(ui, tr("Open a Project…")).clicked() {
                    out.push(Intent::Act(Action::Open));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut again, tr("Show this at start"));
                });
                done
            });
        let close = m.inner || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        self.dialogs.start = start;
        if again != self.prefs.welcome {
            self.prefs.welcome = again;
            self.prefs_changed = true;
        }
        if close {
            self.dialogs.welcome = false;
            self.dialogs.start = Welcome::default();
            // The first time, someone shows them around, unless they came to explore: that view explains itself.
            if !self.prefs.toured && !resume && !explore {
                self.show_around();
            }
        }
        if resume {
            self.resume();
        }
    }

    /// Everything by typing: actions, and anything in the library.
    fn palette(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let Some(mut p) = self.dialogs.palette.take() else { return };
        let t = tokens();
        let q = folded(p.query.trim());
        let view = view!(self);
        let mut items: Vec<(Option<NodeId>, String, String, Intent)> = Vec::new();
        // What has nothing to work on right now stays findable, at the end and greyed.
        let can = |i: &Intent| !matches!(i, Intent::Act(a) if !self.can(*a));
        let actions = Action::ALL.iter().filter(|a| **a != Action::CommandPalette).filter(|a| {
            let i = a.info();
            q.is_empty() || q.split_whitespace().all(|w| folded(tr(i.label)).contains(w) || folded(tr(i.help)).contains(w))
        });
        let mut found: Vec<&Node> = if q.is_empty() {
            Vec::new()
        } else {
            view.doc.library().nodes().filter(|n| n.part_of.is_none() && shelves::matches(n, &q)).collect()
        };
        found.sort_by_cached_key(|n| {
            let name = n.name.to_lowercase();
            (name != q, name.find(&q).unwrap_or(99), crate::panels::sort_of(&view, &n.id), name)
        });
        for n in found.into_iter().take(24) {
            let sort = crate::panels::sort_of(&view, &n.id);
            let i = if sort == Sort::Preset { Intent::Open(n.id.clone()) } else { Intent::Use(n.id.clone()) };
            let what = if sort == Sort::Preset { tr("open this preset") } else { tr("add to your look") };
            items.push((Some(n.id.clone()), tr(&n.name).to_owned(), what.to_owned(), i));
        }
        let first_action = items.len();
        items.extend(actions.map(|a| {
            let i = a.info();
            (None, tr(i.label).to_owned(), i.shortcut.map(|s| ctx.format_shortcut(&s)).unwrap_or_default(), Intent::Act(*a))
        }));
        items[first_action..].sort_by_key(|(_, _, _, i)| !can(i));
        // Something named exactly as typed is what was meant.
        if let Some(i) = items.iter().skip(first_action).position(|(_, l, _, _)| l.to_lowercase().starts_with(&q)).filter(|_| q.len() > 2) {
            let hit = items.remove(first_action + i);
            items.insert(0, hit);
        }
        let mut close = modal(ctx, "command-palette", "", 560.0, |ui| {
            let r =
                widgets::search(ui, &mut p.query, tr("Type what you want: a look, an effect, or something to do"), ui.available_width());
            r.request_focus();
            if r.changed() {
                p.index = 0;
            }
            let (down, up, enter) =
                ui.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Enter)));
            if down {
                p.index = (p.index + 1).min(items.len().saturating_sub(1));
            }
            if up {
                p.index = p.index.saturating_sub(1);
            }
            ui.add_space(6.0);
            let mut done = false;
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, (id, label, note, intent)) in items.iter().enumerate() {
                    let chosen = i == p.index;
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, label));
                    if chosen || resp.hovered() {
                        ui.painter().rect_filled(r, t.radius, if chosen { theme::fade(t.accent, 0.35) } else { t.hover });
                    }
                    let mut x = r.left() + 8.0;
                    if let Some(id) = id {
                        let pic = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(40.0, 26.0));
                        if ui.is_rect_visible(r) {
                            Face::item(&view, id).paint(ui, &view, pic, 4, 0.0, out);
                        }
                        x = pic.right() + 9.0;
                    }
                    let note_w = widgets::fit_text(ui, note, FontId::proportional(11.0), t.text_faint, 160.0);
                    let nx = r.right() - note_w.size().x - 10.0;
                    ui.painter().galley(pos2(nx, r.center().y - note_w.size().y / 2.0), note_w, t.text_faint);
                    widgets::text_at(
                        ui,
                        pos2(x, r.center().y),
                        label,
                        FontId::proportional(13.0),
                        if can(intent) { t.text } else { t.text_faint },
                        nx - x - 8.0,
                    );
                    if chosen && (down || up) {
                        resp.scroll_to_me(None);
                    }
                    if resp.clicked() || (chosen && enter) {
                        out.push(intent.clone());
                        done = true;
                    }
                }
                if items.is_empty() {
                    ui.label(RichText::new(tr("Nothing by that name")).color(t.text_dim));
                }
            });
            done
        });
        close |= self.dialogs.palette.is_some();
        if !close {
            self.dialogs.palette = Some(p);
        }
    }

    fn adding(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let Some(mut a) = self.dialogs.adding.take() else { return };
        let view = view!(self);
        let place = match (&a.replace, a.parent.as_str()) {
            (Some(p), _) => trf("Swap {name} for…", &[("name", &view.title(p))]),
            (None, LOOK) => tr("Add to your look").to_owned(),
            (None, p) => trf("Add to {name}", &[("name", view.node(p).map_or("", |n| tr(&n.name)))]),
        };
        let mut picked = None;
        let height = (ctx.content_rect().height() - 260.0).clamp(240.0, 560.0);
        let close = modal(ctx, "add-block", &place, 720.0, |ui| {
            let t = tokens();
            ui.horizontal(|ui| {
                let r = widgets::search(ui, &mut a.query, tr("What should it do? Try “glow”, “grain”, “neon”…"), 330.0);
                if std::mem::take(&mut a.fresh) {
                    r.request_focus();
                }
                let items = [
                    (None, tr("All"), ""),
                    (Some(Sort::Effect), tr("Effects"), tr(Sort::Effect.explain())),
                    (Some(Sort::Block), tr("Blocks"), tr(Sort::Block.explain())),
                    (Some(Sort::Preset), tr("Presets"), tr("A whole look as one block")),
                    (Some(Sort::Basic), tr("Basics"), tr(Sort::Basic.explain())),
                ];
                widgets::segmented(ui, &items, &mut a.sort);
            });
            ui.add_space(6.0);
            let shelves = match a.sort {
                // Effects first: what most people add one at a time.
                None => [Sort::Effect, Sort::Block, Sort::Preset, Sort::Basic]
                    .into_iter()
                    .filter_map(|s| {
                        let mut ids: Vec<NodeId> =
                            shelve(&view, Some(s), &a.query, Order::Used, false).into_iter().flat_map(|(_, v)| v).collect();
                        if a.query.trim().is_empty() {
                            ids.truncate(10);
                        }
                        (!ids.is_empty()).then(|| (tr(s.plural()).to_owned(), ids))
                    })
                    .collect(),
                Some(s) => shelve(&view, Some(s), &a.query, Order::Shelves, false),
            };
            let mut mine = Vec::new();
            egui::ScrollArea::vertical().id_salt("add").max_height(height).min_scrolled_height(height).auto_shrink([false; 2]).show(
                ui,
                |ui| {
                    for (name, ids) in &shelves {
                        ui.add_space(2.0);
                        ui.label(RichText::new(tr(name)).font(theme::semibold(12.0)).color(t.text_dim));
                        grid(ui, &view, ids, 116.0, &mut mine);
                        ui.add_space(6.0);
                    }
                    if shelves.is_empty() {
                        widgets::empty(ui, tr("Nothing by that name"), tr("Try another word: a mood, a color, a material."));
                    }
                },
            );
            for i in mine {
                match i {
                    Intent::Use(id) | Intent::Open(id) => picked = Some(id),
                    Intent::WantThumb(_) | Intent::Favourite(_) => out.push(i),
                    _ => {}
                }
            }
            // Enter takes the first one found.
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !a.query.trim().is_empty() {
                picked = picked.take().or_else(|| shelves.first().and_then(|(_, v)| v.first().cloned()));
            }
            picked.is_some()
        });
        if let Some(source) = picked {
            let cmd = match &a.replace {
                Some(path) => project::edge_at(self.doc.graph(), path).map(|(parent, edge)| Command::BlockReplace { parent, edge, source }),
                None => Some(Command::BlockAdd { source, parent: a.parent.clone(), index: a.index, pos: a.pos }),
            };
            out.extend(cmd.map(|cmd| Intent::Run { cmd, merge: None }));
        } else if !close {
            self.dialogs.adding = Some(a);
        }
    }

    fn saving(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let Some(mut s) = self.dialogs.saving.take() else { return };
        let whole = s.path.is_empty();
        let title = if whole { tr("Save as a preset") } else { tr("Save as a block of your own") };
        let view = view!(self);
        let origin = if whole {
            view.doc.origin()
        } else {
            view.node_at(&s.path).and_then(|n| project::public(view.graph(), n.based_on.as_deref()?))
        };
        let origin = origin.map(|o| tr(&o.name).to_owned());
        let mut go = false;
        let close = modal(ctx, "save-preset", title, 460.0, |ui| {
            let t = tokens();
            let w = ui.available_width();
            let (pic, _) = ui.allocate_exact_size(vec2(w, w * 0.58), Sense::hover());
            widgets::thumb(ui, want_thumb(&view, ThumbKey::Block(s.path.clone()), out), pic, 8, false);
            if let Some(o) = &origin {
                widgets::caption(
                    ui.painter(),
                    pic.left_bottom() + vec2(15.0, -12.0),
                    Align2::LEFT_BOTTOM,
                    &trf("from {name}", &[("name", o)]),
                );
            }
            ui.add_space(8.0);
            if let Some((_, name)) = &s.into {
                let update = trf("Update “{name}”", &[("name", name)]);
                let items = [(true, update.as_str(), tr("Put the changes into this preset of yours")), (false, tr("A new preset"), "")];
                widgets::segmented(ui, &items, &mut s.update);
                ui.add_space(6.0);
            }
            if !(s.update && s.into.is_some()) {
                ui.label(RichText::new(tr("Name")).size(11.0).color(t.text_dim));
                let r = ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Preset name")));
                widgets::edit_menu(ui, &r, &mut s.name, false);
                if std::mem::take(&mut s.fresh) {
                    r.request_focus();
                    select_all(ui, r.id, &s.name);
                }
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(4.0);
            }
            ui.label(RichText::new(tr("What it looks like (optional)")).size(11.0).color(t.text_dim));
            let r = ui.add(
                egui::TextEdit::multiline(&mut s.description)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(8, 6)),
            );
            widgets::edit_menu(ui, &r, &mut s.description, false);
            ui.add_space(4.0);
            ui.label(RichText::new(tr("Words to find it by, with commas between")).size(11.0).color(t.text_dim));
            let r = ui.add(egui::TextEdit::singleline(&mut s.tags).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
            widgets::edit_menu(ui, &r, &mut s.tags, false);
            ui.add_space(12.0);
            let mut cancel = false;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(s.update || !s.name.trim().is_empty(), |ui| {
                    go |= widgets::pill_primary(ui, tr("Save")).clicked();
                });
                cancel = widgets::pill(ui, tr("Cancel")).clicked();
            });
            cancel
        });
        if !go {
            if !close {
                self.dialogs.saving = Some(s);
            }
            return;
        }
        let (id, name) = match s.into.filter(|_| s.update) {
            Some((id, name)) => (Some(id), name),
            None => (None, s.name.trim().to_owned()),
        };
        let family = view.doc.origin().map(|o| o.family.clone()).unwrap_or_default();
        let tags = s.tags.split(',').map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).collect();
        let cmd = Command::LookSave { name: name.clone(), id, path: s.path, family, tags, description: s.description.trim().to_owned() };
        if self.run(&cmd, None).is_some() {
            // Show it where it now stands.
            self.panels.library.sort = if whole { Sort::Preset } else { self.panels.library.sort };
            self.panels.library.query.clear();
            self.notify(Tone::Done, trf("“{name}” is in your library now, under Yours", &[("name", &name)]));
        }
    }

    /// Choosing the setting a new control moves.
    fn new_control(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let Some(mut query) = self.dialogs.control.take() else { return };
        let view = view!(self);
        let mut picked = None;
        let height = (ctx.content_rect().height() - 280.0).clamp(220.0, 520.0);
        let close = modal(ctx, "new-control", tr("What should the new control move?"), 520.0, |ui| {
            let t = tokens();
            widgets::search(ui, &mut query, tr("Find a block or a setting"), ui.available_width()).request_focus();
            ui.add_space(6.0);
            let q = folded(query.trim());
            egui::ScrollArea::vertical().id_salt("settings").max_height(height).min_scrolled_height(height).auto_shrink([false; 2]).show(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // An effect passes some settings on to its raw tool under the same name: once is enough.
                    let mut listed: BTreeSet<String> = BTreeSet::new();
                    for path in project::places(view.graph(), LOOK) {
                        let Some(p) = view.place(&path) else { continue };
                        let block = view.title(&path);
                        // The raw tool inside a ready-made effect goes under the effect's name.
                        let inner = path.len() > 1
                            && view.place(&path[..path.len() - 1]).is_some_and(|o| project::wrapped_effect(view.graph(), o.node).is_some());
                        let mut rows: Vec<(Option<&str>, &str)> = Vec::new();
                        if !inner {
                            rows.push((None, tr("Strength")));
                        }
                        rows.extend(
                            p.node.settings().iter().filter(|s| !s.key.starts_with(VIA)).map(|s| (Some(s.key.as_str()), tr(&s.name))),
                        );
                        if !inner {
                            listed.clear();
                        }
                        rows.retain(|(_, n)| listed.insert((*n).to_owned()));
                        rows.retain(|(_, n)| q.split_whitespace().all(|w| folded(&block).contains(w) || folded(n).contains(w)));
                        if rows.is_empty() {
                            continue;
                        }
                        if !inner {
                            ui.add_space(6.0);
                            let indent = (path.len() - 1) as f32 * 14.0;
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                            let tile = Rect::from_center_size(pos2(r.left() + indent + 9.0, r.center().y), Vec2::splat(18.0));
                            crate::glyphs::tile(ui.painter(), &Face::block(&view, &path).sign, tile, 5.0.into(), t.chrome, 0.0);
                            widgets::text_at(
                                ui,
                                pos2(r.left() + indent + 25.0, r.center().y),
                                &block,
                                theme::semibold(12.0),
                                t.text,
                                300.0,
                            );
                        }
                        for (key, name) in rows {
                            let taken = controls::trace(view.graph(), &path, key).is_some();
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 23.0), Sense::click());
                            let label = format!("{block}: {name}");
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !taken, &label));
                            if resp.hovered() && !taken {
                                ui.painter().rect_filled(r, t.radius, t.hover);
                            }
                            let x = r.left() + (path.len() - usize::from(inner)) as f32 * 14.0 + 10.0;
                            let icon = Rect::from_center_size(pos2(x, r.center().y), Vec2::splat(12.0));
                            icons::paint(
                                ui.painter(),
                                if taken { Icon::DiamondFull } else { Icon::Diamond },
                                icon,
                                if taken { t.accent } else { t.text_faint },
                            );
                            widgets::text_at(
                                ui,
                                pos2(x + 13.0, r.center().y),
                                name,
                                FontId::proportional(12.0),
                                if taken { t.text_faint } else { t.text },
                                260.0,
                            );
                            let note = if taken { tr("has a control") } else { "" };
                            widgets::text_at(
                                ui,
                                pos2(r.right() - 90.0, r.center().y),
                                note,
                                FontId::proportional(10.5),
                                t.text_faint,
                                90.0,
                            );
                            if resp.clicked() && !taken {
                                let name = if key.is_none() { block.clone() } else { format!("{block} {}", name.to_lowercase()) };
                                picked = Some(Command::ControlAdd {
                                    path: path.clone(),
                                    setting: key.map(str::to_owned),
                                    name,
                                    group: MINE.into(),
                                });
                            }
                        }
                    }
                },
            );
            picked.is_some()
        });
        if let Some(cmd) = picked {
            out.push(Intent::Run { cmd, merge: None });
            out.push(Intent::ShowPane(crate::workspace::Pane::Controls));
        } else if !close {
            self.dialogs.control = Some(query);
        }
    }

    fn name_version(&mut self, ctx: &egui::Context) {
        let Some((id, mut name)) = self.dialogs.version.take() else { return };
        let mut save = false;
        let close = modal(ctx, "name-version", tr("Name this version"), 340.0, |ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut name)
                    .hint_text(tr("For example: warmer, before the grain"))
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(8, 6)),
            );
            widgets::edit_menu(ui, &r, &mut name, false);
            save |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !save {
                r.request_focus();
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                save |= widgets::pill_primary(ui, tr("Save")).clicked();
            });
            false
        });
        if save {
            if let Some(v) = self.doc.history.get_mut(id) {
                let n = name.trim();
                v.name = (!n.is_empty()).then(|| n.to_owned());
            }
            self.saver.touch_session();
        } else if !close {
            self.dialogs.version = Some((id, name));
        }
    }

    fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(id) = self.dialogs.delete.take() else { return };
        let Some(n) = self.doc.graph().node(&id).filter(|_| !Self::is_built_in(&id)) else { return };
        let users: Vec<&str> =
            self.library_facts.1.users_of(&id).iter().filter_map(|(u, _)| self.doc.graph().node(u)).map(|u| u.name.as_str()).collect();
        let mut go = false;
        let close = modal(ctx, "delete-preset", &trf("Delete “{name}”?", &[("name", &n.name)]), 360.0, |ui| {
            let text = if users.is_empty() {
                tr("It goes from your library. Looks already made with it stay as they are.").to_owned()
            } else {
                trf("It is also used in {names}, and would go from there too.", &[("names", &users.join(", "))])
            };
            ui.add(egui::Label::new(RichText::new(text).color(tokens().text_dim)).wrap());
            ui.add_space(12.0);
            let mut cancel = false;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                go = widgets::pill_primary(ui, tr("Delete")).clicked();
                cancel = widgets::pill(ui, tr("Keep It")).clicked();
            });
            cancel
        });
        if go {
            self.run(&Command::NodeDelete { id }, None);
        } else if !close {
            self.dialogs.delete = Some(id);
        }
    }
}

/// The start screen's presets: the hand-picked ones there are, topped up from the shelves.
fn hero(view: &View<'_>) -> Vec<NodeId> {
    let mut ids: Vec<NodeId> = HERO.iter().filter(|id| view.node(id).is_some()).map(|s| (*s).to_owned()).collect();
    if ids.len() < HERO.len() {
        for (_, shelf) in shelve(view, Some(Sort::Preset), "", Order::Shelves, false) {
            if let Some(id) = shelf.iter().find(|id| !ids.contains(id)) {
                ids.push(id.clone());
            }
        }
    }
    ids.truncate(HERO.len());
    ids
}

fn select_all(ui: &Ui, id: egui::Id, text: &str) {
    let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
    st.cursor.set_char_range(Some(all));
    st.store(ui.ctx(), id);
}

/// Every shortcut, and what the mouse does.
fn shortcuts(ctx: &egui::Context) -> bool {
    modal(ctx, "shortcuts", tr("Keyboard and mouse"), 640.0, |ui| {
        let t = tokens();
        let mouse = [
            (tr("Point at a preset"), tr("try it on your picture")),
            (tr("Point at an eye"), tr("the picture without that block")),
            (tr("Point at a light"), tr("light up what that block changes")),
            (tr("Double-click a slider"), tr("put it back")),
            (tr("Ctrl + click blocks"), tr("choose more than one")),
            (tr("Ctrl + scroll"), tr("zoom the picture or a diagram")),
            (tr("Drag a tab"), tr("move its view anywhere")),
        ];
        let height = (ctx.content_rect().height() - 220.0).clamp(240.0, 620.0);
        egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 40.0;
            ui.columns(2, |c| {
                for (i, (what, does)) in mouse.iter().enumerate() {
                    let ui = &mut c[i % 2];
                    ui.label(RichText::new(*what).font(theme::semibold(12.0)));
                    ui.label(RichText::new(*does).color(t.text_dim));
                    ui.add_space(4.0);
                }
            });
            ui.separator();
            ui.columns(2, |c| {
                let keys: Vec<_> = Action::ALL.iter().filter_map(|a| a.info().shortcut.map(|s| (a.info(), s))).collect();
                let half = keys.len().div_ceil(2);
                for (i, (info, s)) in keys.iter().enumerate() {
                    c[i / half].horizontal(|ui| {
                        ui.label(tr(info.label));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(ctx.format_shortcut(s)).monospace().size(11.0).color(t.text_dim));
                        });
                    });
                }
            });
        });
        false
    })
}

fn about(ctx: &egui::Context) -> bool {
    modal(ctx, "about", tr("About"), 420.0, |ui| {
        let t = tokens();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            brand_mark(ui.painter(), r);
            ui.vertical(|ui| {
                ui.label(RichText::new(format!("NeoSet {}", env!("CARGO_PKG_VERSION"))).font(theme::semibold(16.0)));
                ui.label(RichText::new(tr("LINXENCraft plug-in set · #1")).color(t.text_dim));
            });
        });
        ui.add_space(6.0);
        ui.label(tr("Looks for pictures, made of parts you can see, move and change. Everything runs on your own computer."));
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(
                "The one exception is NeoAgent, and only if you connect it with a key of your own: then your words, the settings of your look and, once you allow it, a small copy of the photo go to the AI service you chose. The key stays in your computer's password store.",
            ))
            .color(t.text_dim),
        );
        ui.add_space(4.0);
        ui.label(RichText::new(tr("By LINXEN. Dual-licensed MIT or Apache-2.0.")).small().color(t.text_dim));
        false
    })
}
