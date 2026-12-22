//! The bar on top (menus, workspaces, undo, save and export), the bar below (what to do next and
//! how things stand), and the notices.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, vec2};
use neodag::project::{LOOK, is_single, locate};

use super::tour::Spot;
use super::{Studio, Tone, view};
use crate::actions::Action;
use crate::agent::art;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::Intent;
use crate::samples::Sample;
use crate::theme::{self, tokens};
use crate::widgets;
use crate::workspace::{self, Pane, Workspace};

fn menu_item(ui: &mut egui::Ui, a: Action, enabled: bool, out: &mut Vec<Intent>) {
    labelled_item(ui, a, tr(a.info().label), enabled, out);
}

fn labelled_item(ui: &mut egui::Ui, a: Action, label: &str, enabled: bool, out: &mut Vec<Intent>) {
    let info = a.info();
    // The gap is what keeps the longest name of a menu apart from its shortcut.
    let mut b = egui::Button::new(label).gap(18.0);
    if let Some(s) = info.shortcut {
        b = b.shortcut_text(ui.ctx().format_shortcut(&s));
    }
    if ui.add_enabled(enabled, b).on_hover_text(tr(info.help)).clicked() {
        out.push(Intent::Act(a));
        ui.close();
    }
}

fn sample_items(ui: &mut egui::Ui, out: &mut Vec<Intent>) {
    for s in Sample::ALL {
        menu_item(ui, Action::Sample(s), true, out);
    }
}

/// The LINXEN mark: two offset rounded squares in cyan and magenta.
pub(super) fn brand_mark(p: &egui::Painter, r: egui::Rect) {
    let s = r.width() * 0.62;
    let a = egui::Rect::from_min_size(r.min, vec2(s, s));
    let b = egui::Rect::from_min_size(r.max - vec2(s, s), vec2(s, s));
    p.rect_filled(a, 3.0, theme::fade(tokens().accent, 0.9));
    p.rect_filled(b, 3.0, theme::fade(tokens().brand, 0.85));
    p.rect_filled(a.intersect(b), 1.0, Color32::WHITE);
}

/// The way to NeoAgent, in its colours.
fn agent_button(ui: &mut egui::Ui, busy: bool, on: bool) -> egui::Response {
    let t = tokens();
    let g = ui.painter().layout_no_wrap("NeoAgent".to_owned(), theme::semibold(12.5), t.text);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 38.0, 24.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Ask NeoAgent")));
    let k = if on || resp.hovered() || resp.has_focus() { 0.55 } else { 0.24 };
    art::fill(ui.painter(), r, 12.0, |x| theme::fade(art::hue(x), k));
    let turn = if busy { ui.input(|i| i.time) as f32 * 0.4 } else { 0.1 };
    art::ring(ui.painter(), r.shrink(0.5), 12.0, 1.0, turn, 0.9);
    art::star(ui, egui::pos2(r.left() + 15.0, r.center().y), 7.0, busy);
    ui.painter().galley(egui::pos2(r.left() + 27.0, r.center().y - g.size().y / 2.0), g, t.text);
    let info = Action::AskAgent.info();
    let key = info.shortcut.map(|s| ui.ctx().format_shortcut(&s)).unwrap_or_default();
    resp.on_hover_text(format!("{} ({key})", tr(info.help)))
}

impl Studio {
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui, out: &mut Vec<Intent>) {
        egui::MenuBar::new().ui(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
            brand_mark(ui.painter(), r);
            ui.add_space(2.0);
            self.menus(ui, out);
            widgets::bar_divider(ui);
            let mut w = self.workspace;
            let items = Workspace::ALL.map(|w| (w, tr(w.label()), tr(w.explain())));
            let moved = workspace::is_rearranged(self.workspace, &self.layout);
            let room = ui.available_width() - self.right_needs - if moved { 40.0 } else { 14.0 };
            let r = ui.scope(|ui| {
                if widgets::segmented_or_menu(ui, &items, &mut w, room) {
                    out.push(Intent::Act(Action::Switch(w)));
                }
            });
            self.spots.insert(Spot::Workspaces, r.response.rect.expand(4.0));
            if moved
                && icons::button(ui, Icon::Reset, 22.0, tr("Put the views of this workspace back where they were"), Weight::Normal)
                    .clicked()
            {
                out.push(Intent::Act(Action::ResetWorkspace));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.top_right(ui, out));
        });
    }

    fn top_right(&mut self, ui: &mut egui::Ui, out: &mut Vec<Intent>) {
        let t = tokens();
        ui.spacing_mut().item_spacing.x = 6.0;
        let export = widgets::pill_primary(ui, tr("Export Picture…")).on_hover_text(tr(Action::ExportPng.info().help));
        if export.clicked() {
            out.push(Intent::Act(Action::ExportPng));
        }
        let blank = self.doc.look().node(LOOK).is_none_or(|n| n.inputs().is_empty());
        let save = ui.add_enabled_ui(!blank, |ui| {
            if widgets::pill(ui, tr("Save as Preset…")).on_hover_text(tr(Action::SavePreset.info().help)).clicked() {
                out.push(Intent::Act(Action::SavePreset));
            }
        });
        let front = workspace::is_in_front(&self.layout, Pane::Agent);
        let agent = agent_button(ui, self.panels.agent.is_busy(), front);
        self.spots.insert(Spot::Agent, agent.rect.expand(4.0));
        if agent.clicked() {
            out.push(Intent::Act(Action::AskAgent));
        }
        self.spots.insert(Spot::Keep, export.rect.union(save.response.rect).expand(4.0));
        let k = Action::CommandPalette.info().shortcut.map(|s| ui.ctx().format_shortcut(&s)).unwrap_or_default();
        // What the box takes beyond the icon that stands in for it.
        let mut spare = 0.0;
        if ui.available_width() > 420.0 {
            ui.add_space(4.0);
            let r = widgets::search_button(ui, tr("Find anything"), &k);
            spare = r.rect.width() + 8.0 - 24.0;
            if r.on_hover_text(tr(Action::CommandPalette.info().help)).clicked() {
                out.push(Intent::Act(Action::CommandPalette));
            }
            ui.add_space(4.0);
        } else if icons::button(ui, Icon::Search, 24.0, &format!("{} ({k})", tr("Find anything")), Weight::Normal).clicked() {
            out.push(Intent::Act(Action::CommandPalette));
        }
        let step = |ui: &mut egui::Ui, icon: Icon, a: Action, what: Option<String>, out: &mut Vec<Intent>| {
            let key = a.info().shortcut.map(|s| ui.ctx().format_shortcut(&s)).unwrap_or_default();
            let name = tr(a.info().label);
            let tip = match &what {
                Some(w) if !w.is_empty() => format!("{name}: {w} ({key})"),
                _ => format!("{name} ({key})"),
            };
            ui.add_enabled_ui(what.is_some(), |ui| {
                if icons::button(ui, icon, 24.0, &tip, Weight::Normal).clicked() {
                    out.push(Intent::Act(a));
                }
            });
        };
        step(ui, Icon::Redo, Action::Redo, self.redo_label(), out);
        step(ui, Icon::Undo, Action::Undo, self.undo_label(), out);
        self.right_needs = ui.min_rect().width() - spare;
        if ui.available_width() > 200.0 {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                ui.menu_button(RichText::new(&self.panels.picture.name).color(t.text_dim), |ui| {
                    widgets::menu_room(ui);
                    menu_item(ui, Action::OpenImage, true, out);
                    ui.separator();
                    sample_items(ui, out);
                })
                .response
                .on_hover_text(tr("The picture you work on. Drop any picture on the window to change it."));
            });
        }
    }

    fn undo_label(&self) -> Option<String> {
        if self.is_brush_undo() { Some(tr("the last brush stroke").to_owned()) } else { self.doc.undo_label() }
    }

    fn redo_label(&self) -> Option<String> {
        if self.is_brush_redo() { Some(tr("the brush stroke").to_owned()) } else { self.doc.redo_label() }
    }

    /// Whether an action has something to work on right now.
    pub(super) fn can(&self, a: Action) -> bool {
        let block = || locate(self.doc.graph(), &self.sel.path);
        match a {
            Action::Undo => self.undo_label().is_some(),
            Action::Redo => self.redo_label().is_some(),
            Action::ExportBundle | Action::ExportPlugin | Action::Vary | Action::SavePreset | Action::NewControl | Action::TidyNodes => {
                !self.doc.is_blank()
            }
            Action::ToggleBlock
            | Action::Duplicate
            | Action::Group
            | Action::GroupParallel
            | Action::ResetBlock
            | Action::Delete
            | Action::KeepLit => block().is_some(),
            Action::Ungroup => block().is_some_and(|p| !is_single(self.doc.graph(), p.node)),
            Action::ResetLook => self.doc.origin().is_some(),
            Action::UpdatePreset => self.doc.preset().is_some() && self.doc.is_changed(),
            _ => true,
        }
    }

    fn menus(&self, ui: &mut egui::Ui, out: &mut Vec<Intent>) {
        let item = |ui: &mut egui::Ui, a: Action, out: &mut Vec<Intent>| menu_item(ui, a, self.can(a), out);
        ui.menu_button(tr("File"), |ui| {
            widgets::menu_room(ui);
            item(ui, Action::OpenImage, out);
            item(ui, Action::Open, out);
            ui.menu_button(tr("Built-in Pictures"), |ui| {
                widgets::menu_room(ui);
                sample_items(ui, out);
            });
            ui.separator();
            item(ui, Action::NewLook, out);
            item(ui, Action::SaveProject, out);
            item(ui, Action::SaveProjectAs, out);
            ui.separator();
            item(ui, Action::ExportPng, out);
            item(ui, Action::ExportBundle, out);
            item(ui, Action::ExportPlugin, out);
        });
        ui.menu_button(tr("Edit"), |ui| {
            widgets::menu_room(ui);
            let undo = self.undo_label().map_or_else(|| tr("Undo").to_owned(), |l| trf("Undo: {what}", &[("what", &l)]));
            let redo = self.redo_label().map_or_else(|| tr("Redo").to_owned(), |l| trf("Redo: {what}", &[("what", &l)]));
            labelled_item(ui, Action::Undo, undo.trim(), self.can(Action::Undo), out);
            labelled_item(ui, Action::Redo, redo.trim(), self.can(Action::Redo), out);
            ui.separator();
            item(ui, Action::AddBlock, out);
            for a in [Action::ToggleBlock, Action::Duplicate, Action::Group, Action::GroupParallel] {
                item(ui, a, out);
            }
            item(ui, Action::Ungroup, out);
            item(ui, Action::ResetBlock, out);
            item(ui, Action::Delete, out);
            ui.separator();
            item(ui, Action::AskAgent, out);
            item(ui, Action::ThreeDirections, out);
            ui.separator();
            item(ui, Action::Vary, out);
            item(ui, Action::ResetLook, out);
        });
        ui.menu_button(tr("Library"), |ui| {
            widgets::menu_room(ui);
            item(ui, Action::SavePreset, out);
            item(ui, Action::UpdatePreset, out);
            item(ui, Action::NewControl, out);
            ui.separator();
            item(ui, Action::FocusSearch, out);
            item(ui, Action::ImportPresets, out);
            item(ui, Action::ExportPresets, out);
            item(ui, Action::ResetLibrary, out);
            ui.separator();
            item(ui, Action::ExportPluginPack, out);
        });
        ui.menu_button(tr("View"), |ui| {
            widgets::menu_room(ui);
            item(ui, Action::ToggleCompare, out);
            item(ui, Action::KeepLit, out);
            item(ui, Action::FitView, out);
            item(ui, Action::ActualSize, out);
            item(ui, Action::TidyNodes, out);
            ui.separator();
            item(ui, Action::EditSubject, out);
            let mut find = self.prefs.find_subject;
            if ui.checkbox(&mut find, tr(Action::FindSubject.info().label)).on_hover_text(tr(Action::FindSubject.info().help)).changed() {
                out.push(Intent::Act(Action::FindSubject));
            }
            item(ui, Action::Finders, out);
            ui.separator();
            let mut live = self.prefs.live_hover;
            if ui.checkbox(&mut live, tr(Action::LiveHover.info().label)).on_hover_text(tr(Action::LiveHover.info().help)).changed() {
                out.push(Intent::Act(Action::LiveHover));
            }
            ui.menu_button(tr("Interface Brightness"), |ui| {
                widgets::menu_room(ui);
                let now = theme::brightness();
                for b in theme::Brightness::ALL {
                    if ui.radio(now == b, tr(b.label())).clicked() && now != b {
                        out.push(Intent::Act(Action::SwitchBrightness));
                        ui.close();
                    }
                }
            });
        });
        ui.menu_button(tr("Window"), |ui| {
            widgets::menu_room(ui);
            for p in Pane::ALL {
                let mut on = workspace::is_shown(&self.layout, p);
                let k = Action::Show(p).info().shortcut.map(|s| ui.ctx().format_shortcut(&s)).unwrap_or_default();
                let words = (tr(p.label()), egui::Atom::grow(), RichText::new(k).color(tokens().text_dim));
                let r = ui.checkbox(&mut on, words).on_hover_text(tr(p.explain()));
                if r.changed() {
                    out.push(if on { Intent::ShowPane(p) } else { Intent::HidePane(p) });
                }
            }
            ui.separator();
            for w in Workspace::ALL {
                if ui
                    .radio(self.workspace == w, trf("{name} workspace", &[("name", tr(w.label()))]))
                    .on_hover_text(tr(w.explain()))
                    .clicked()
                {
                    out.push(Intent::Act(Action::Switch(w)));
                    ui.close();
                }
            }
            item(ui, Action::ResetWorkspace, out);
        });
        ui.menu_button(tr("Help"), |ui| {
            widgets::menu_room(ui);
            for a in [Action::StartScreen, Action::Tour, Action::Shortcuts, Action::About] {
                item(ui, a, out);
            }
        });
    }

    /// One line on what can be done now.
    fn hint(&self) -> String {
        let name = |p: &[neodag::EdgeId]| crate::doc::block_title(self.doc.graph(), p);
        if self.subject.editing {
            tr("Paint what is missing, Alt paints away. [ and ] change the brush, Space moves the picture, Escape is done.").to_owned()
        } else if self.workspace == Workspace::Overview && self.panels.map.focus().is_some() {
            tr("Click a part to look into it. Escape goes one step back.").to_owned()
        } else if self.workspace == Workspace::Overview && self.sel.item.is_none() && self.sel.path.is_empty() {
            tr("Click a group to open it, and anything in it to see what it is made of.").to_owned()
        } else if self.sel.item.is_some() {
            tr("Looking inside a library item. Escape goes back to your look.").to_owned()
        } else if self.sel.all().len() > 1 {
            tr("Ctrl+G groups the chosen blocks. Delete takes them out.").to_owned()
        } else if !self.sel.path.is_empty() {
            trf("{name} is selected: its settings are in the Inspector. Escape lets it go.", &[("name", &name(&self.sel.path))])
        } else if self.workspace == Workspace::Explore {
            tr("Click the picture you like best, and eight more grow around it. The strip below leads back.").to_owned()
        } else if self.workspace == Workspace::Blend && !self.doc.is_blank() {
            tr("Drag the dot on the pad, or drop another preset on one of its sides.").to_owned()
        } else if self.workspace == Workspace::Watch && !self.doc.is_blank() {
            tr("Space plays and pauses. Click any step to stop there and change it.").to_owned()
        } else if self.doc.is_blank() {
            tr("Point at a preset to try it on your picture, click it to use it.").to_owned()
        } else {
            tr("Move the controls, or click a block to change it alone. Every step is on the timeline.").to_owned()
        }
    }

    pub(super) fn status_bar(&self, ui: &mut egui::Ui, out: &mut Vec<Intent>) {
        let t = tokens();
        ui.horizontal(|ui| {
            ui.set_min_height(20.0);
            let small = |s: String| RichText::new(s).size(11.0).color(t.text_dim);
            if let Some((m, _)) = self.subject.search
                && m != neosubject::Method::Instant
            {
                ui.spinner();
                ui.label(RichText::new(crate::panels::subject::status(&view!(self))).size(11.0));
                widgets::bar_divider(ui);
            }
            for c in &self.subject.downloads {
                let name = tr(crate::panels::subject::model_label(c.model));
                let pct = format!("{:.0}", c.share * 100.0);
                ui.spinner();
                ui.label(RichText::new(trf("Getting the {name} finder: {pct}%", &[("name", name), ("pct", &pct)])).size(11.0));
                widgets::bar_divider(ui);
            }
            for task in &self.tasks {
                ui.spinner();
                ui.label(RichText::new(&task.label).size(11.0));
                widgets::bar_divider(ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(trf("NeoSet {v}", &[("v", env!("CARGO_PKG_VERSION"))])).size(11.0).color(t.text_faint));
                let sun = if theme::brightness() == theme::Brightness::Dark { Icon::Sun } else { Icon::Moon };
                if icons::button(ui, sun, 18.0, tr(Action::SwitchBrightness.info().label), Weight::Faint).clicked() {
                    out.push(Intent::Act(Action::SwitchBrightness));
                }
                widgets::bar_divider(ui);
                ui.label(small(format!("{} × {} px", self.picture.width, self.picture.height)));
                if let Some(took) = self.panels.picture.took {
                    widgets::bar_divider(ui);
                    let text = trf("{ms} ms", &[("ms", &format!("{:.0}", took.as_secs_f64() * 1000.0))]);
                    ui.label(small(text));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(small(self.hint())).truncate());
                });
            });
        });
    }

    pub(super) fn notices(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.notices
            .retain(|n| now.duration_since(n.at) < if n.tone == Tone::Problem { Duration::from_secs(14) } else { Duration::from_secs(6) });
        if self.notices.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let t = tokens();
        let mut act = None;
        egui::Area::new(egui::Id::unique("notices")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -38.0)).show(ctx, |ui| {
            ui.set_max_width(520.0);
            for (i, n) in self.notices.iter().enumerate() {
                let color = match n.tone {
                    Tone::Info => t.text_faint,
                    Tone::Done => t.ok,
                    Tone::Problem => t.danger,
                };
                egui::Frame::new()
                    .fill(t.chrome)
                    .shadow(egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(120) })
                    .stroke(egui::Stroke::new(1.0, theme::fade(color, 0.7)))
                    .corner_radius(t.radius)
                    .inner_margin(egui::Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(&n.text).color(t.text)).wrap());
                            if n.undo && widgets::pill(ui, tr("Undo")).clicked() {
                                act = Some((i, true));
                            }
                            if icons::button(ui, Icon::Close, 18.0, tr("Close"), Weight::Faint).clicked() {
                                act = Some((i, false));
                            }
                        });
                    });
                ui.add_space(4.0);
            }
        });
        if let Some((i, undo)) = act {
            self.notices.remove(i);
            if undo {
                self.act(ctx, Action::Undo);
            }
        }
    }

    pub(super) fn update_title(&mut self, ctx: &egui::Context) {
        let title = format!("{} — NeoSet Studio", self.doc.look_name());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// For `--screenshot`: once everything has rendered, saves the window.
    pub(super) fn screenshot(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let Some(path) = self.screenshot.clone() else { return };
        if self.screenshot_done.load(Ordering::Acquire) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let elapsed = self.started.elapsed();
        let settled = self.is_settled() && elapsed > Duration::from_secs(3);
        if !(settled || elapsed > Duration::from_secs(150)) || self.screenshot_requested {
            return;
        }
        self.screenshot_requested = true;
        let (done, again) = (Arc::clone(&self.screenshot_done), ctx.clone());
        ctx.request_screenshot(move |img| {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            match image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                Some(buf) => {
                    if let Err(e) = buf.save(&path) {
                        eprintln!("neoset: could not save the screenshot: {e}");
                    }
                }
                None => eprintln!("neoset: the screenshot has the wrong size"),
            }
            done.store(true, Ordering::Release);
            again.request_repaint();
        });
    }
}
