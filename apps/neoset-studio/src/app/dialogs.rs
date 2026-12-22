//! What opens over the views: the start screen, finding anything, adding a block, saving a
//! preset, making a control, and the few small questions.

use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use neodag::project::{self, LOOK, VIA};
use neodag::{Command, Node, NodeId, controls};

use super::bars::brand_mark;
use super::{Studio, Tone, view};
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::inspector::MINE;
use crate::panels::library::{Order, grid, shelve};
use crate::panels::{Ask, Intent, Path, ThumbKey, View, want_thumb};
use crate::prefs;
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
    pub(super) palette: Option<Palette>,
    pub(super) shortcuts: bool,
    pub(super) about: bool,
    adding: Option<Adding>,
    saving: Option<Saving>,
    control: Option<String>,
    version: Option<(u32, String)>,
    delete: Option<NodeId>,
}

impl Dialogs {
    pub(super) fn is_open(&self) -> bool {
        self.welcome
            || self.palette.is_some()
            || self.shortcuts
            || self.about
            || self.adding.is_some()
            || self.saving.is_some()
            || self.control.is_some()
            || self.version.is_some()
            || self.delete.is_some()
    }
}

/// The presets the start screen shows: one of each world.
const HERO: [&str; 10] = [
    "l.cyber_neon",
    "l.oil_painting",
    "l.risograph",
    "l.stained_glass",
    "l.detective_noir",
    "l.liquid_chrome",
    "l.vhs_night",
    "l.woodcut",
    "l.dreamscape",
    "l.halftone_pop",
];

/// A dialog's window: its title, a way out, and its content. Returns whether to close it.
fn modal(ctx: &egui::Context, id: &str, title: &str, width: f32, body: impl FnOnce(&mut Ui) -> bool) -> bool {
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
        }
    }

    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        if self.dialogs.welcome {
            self.welcome(ctx, out);
        }
        self.palette(ctx, out);
        self.adding(ctx, out);
        self.saving(ctx);
        self.new_control(ctx, out);
        self.name_version(ctx);
        self.confirm_delete(ctx);
        if self.dialogs.shortcuts {
            self.dialogs.shortcuts = !shortcuts(ctx);
        }
        if self.dialogs.about {
            self.dialogs.about = !about(ctx);
        }
    }

    /// The first thing a new person sees: their picture in ten worlds, and three ways to begin.
    fn welcome(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let t = tokens();
        let session = prefs::session_file().filter(|p| p.exists() && self.doc.is_blank());
        let mut resume = false;
        let mut again = self.prefs.welcome;
        let view = view!(self);
        let close = modal(ctx, "welcome", "", 940.0, |ui| {
            let mut done = false;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                brand_mark(ui.painter(), r);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr("What will your picture become?")).font(theme::semibold(22.0)));
                    ui.label(
                        RichText::new(tr("Open one of yours, or start with a look below. Everything can be changed later."))
                            .color(t.text_dim),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    done |= icons::button(ui, Icon::Close, 24.0, tr("Close"), Weight::Normal).clicked();
                });
            });
            ui.add_space(14.0);
            let gap = 12.0;
            let columns = 5;
            let w = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
            let size = vec2(w, w * 0.74);
            let ids: Vec<NodeId> = hero(&view);
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y * 2.0 + gap), Sense::hover());
            for (i, id) in ids.iter().enumerate() {
                let Some(n) = view.node(id) else { continue };
                let at = area.min + vec2((i % columns) as f32 * (w + gap), (i / columns) as f32 * (size.y + gap));
                let r = Rect::from_min_size(at, size);
                let resp = ui.interact(r, ui.scope_id().with(("hero", id)), Sense::click());
                let name = tr(&n.name);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Start with {name}", &[("name", name)])));
                let hot = ui.ctx().animate_bool(resp.id, resp.hovered());
                let tex = want_thumb(&view, ThumbKey::Item(id.clone()), out);
                widgets::thumb(ui, tex, r.expand(3.0 * hot), 9, false);
                let low = Rect::from_min_max(pos2(r.left(), r.bottom() - 52.0), r.max).expand2(vec2(3.0 * hot, 3.0 * hot));
                widgets::scrim(ui.painter(), low, 0.75);
                widgets::text_at(ui, r.left_bottom() + vec2(11.0, -14.0), name, theme::semibold(13.0), Color32::WHITE, w - 20.0);
                if hot > 0.0 {
                    ui.painter().rect_stroke(r.expand(3.0 * hot), 10.0, Stroke::new(2.0, theme::fade(t.accent, hot)), StrokeKind::Outside);
                }
                if resp.clicked() {
                    out.push(Intent::Open(id.clone()));
                    done = true;
                }
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::pill_primary(ui, tr("Open Your Picture…")).clicked() {
                    out.push(Intent::Act(Action::OpenImage));
                    done = true;
                }
                if session.is_some() && widgets::pill(ui, tr("Carry On Where You Left Off")).clicked() {
                    resume = true;
                    done = true;
                }
                if widgets::pill(ui, tr("Start from Scratch")).clicked() {
                    out.push(Intent::Act(Action::Switch(crate::workspace::Workspace::Build)));
                    done = true;
                }
                if widgets::pill(ui, tr("Open a Project…")).clicked() {
                    out.push(Intent::Act(Action::Open));
                    done = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut again, tr("Show this at start"));
                });
            });
            done
        });
        if again != self.prefs.welcome {
            self.prefs.welcome = again;
            self.prefs_changed = true;
        }
        if close {
            self.dialogs.welcome = false;
        }
        if resume {
            self.resume();
        }
    }

    /// Everything by typing: actions, and anything in the library.
    fn palette(&mut self, ctx: &egui::Context, out: &mut Vec<Intent>) {
        let Some(mut p) = self.dialogs.palette.take() else { return };
        let t = tokens();
        let q = p.query.trim().to_lowercase();
        let view = view!(self);
        let mut items: Vec<(Option<NodeId>, String, String, Intent)> = Vec::new();
        let actions = Action::ALL.iter().filter(|a| **a != Action::CommandPalette).filter(|a| {
            let i = a.info();
            q.is_empty() || q.split_whitespace().all(|w| tr(i.label).to_lowercase().contains(w) || tr(i.help).to_lowercase().contains(w))
        });
        let mut found: Vec<&Node> = if q.is_empty() {
            Vec::new()
        } else {
            view.doc.library().nodes().filter(|n| n.part_of.is_none() && shelves::matches(n, &q)).collect()
        };
        found.sort_by_cached_key(|n| {
            let name = n.name.to_lowercase();
            (name.find(&q).unwrap_or(99), crate::panels::sort_of(&view, &n.id), name)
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
                        let pic = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(38.0, 26.0));
                        if ui.is_rect_visible(r) {
                            widgets::thumb(ui, want_thumb(&view, ThumbKey::Item(id.clone()), out), pic, 3, false);
                        }
                        x = pic.right() + 9.0;
                    }
                    let note_w = widgets::fit_text(ui, note, FontId::proportional(11.0), t.text_faint, 160.0);
                    let nx = r.right() - note_w.size().x - 10.0;
                    ui.painter().galley(pos2(nx, r.center().y - note_w.size().y / 2.0), note_w, t.text_faint);
                    widgets::text_at(ui, pos2(x, r.center().y), label, FontId::proportional(13.0), t.text, nx - x - 8.0);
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
                let r = widgets::search(ui, &mut a.query, tr("What should it do? Try “glow”, “grain”, “neon”…"), 300.0);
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
                        widgets::empty(ui, tr("Nothing by that name"), tr("Try another word: a mood, a colour, a material."));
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

    fn saving(&mut self, ctx: &egui::Context) {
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
            let mut none = Vec::new();
            let w = ui.available_width();
            let (pic, _) = ui.allocate_exact_size(vec2(w, w * 0.46), Sense::hover());
            widgets::thumb(ui, want_thumb(&view, ThumbKey::Block(s.path.clone()), &mut none), pic, 8, false);
            if let Some(o) = &origin {
                widgets::caption(
                    ui.painter(),
                    pic.left_bottom() + vec2(8.0, -8.0),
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
                if std::mem::take(&mut s.fresh) {
                    r.request_focus();
                    select_all(ui, r.id, &s.name);
                }
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(4.0);
            }
            ui.label(RichText::new(tr("What it looks like (optional)")).size(11.0).color(t.text_dim));
            ui.add(
                egui::TextEdit::multiline(&mut s.description)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(8, 6)),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(tr("Words to find it by, with commas between")).size(11.0).color(t.text_dim));
            ui.add(egui::TextEdit::singleline(&mut s.tags).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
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
            let q = query.trim().to_lowercase();
            egui::ScrollArea::vertical().id_salt("settings").max_height(height).min_scrolled_height(height).auto_shrink([false; 2]).show(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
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
                        rows.retain(|(_, n)| {
                            q.split_whitespace().all(|w| block.to_lowercase().contains(w) || n.to_lowercase().contains(w))
                        });
                        if rows.is_empty() {
                            continue;
                        }
                        if !inner {
                            ui.add_space(6.0);
                            let indent = (path.len() - 1) as f32 * 14.0;
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                            ui.painter().circle_filled(pos2(r.left() + indent + 6.0, r.center().y), 3.5, view.color(&p.node.id));
                            widgets::text_at(
                                ui,
                                pos2(r.left() + indent + 16.0, r.center().y),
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
            (tr("Point at a lamp"), tr("light up what that block changes")),
            (tr("Double-click a slider"), tr("put it back")),
            (tr("Ctrl + click blocks"), tr("choose more than one")),
            (tr("Ctrl + scroll"), tr("zoom the picture or a diagram")),
            (tr("Drag a tab"), tr("move its view anywhere")),
        ];
        egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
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
        ui.label(RichText::new(tr("By LINXEN. Dual-licensed MIT or Apache-2.0.")).small().color(t.text_dim));
        false
    })
}
