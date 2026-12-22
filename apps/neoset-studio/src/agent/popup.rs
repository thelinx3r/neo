//! NeoAgent at one block: ask for "softer" or three alternatives right where the block is, and
//! see what comes of it there.

use eframe::egui::{self, Color32, Key, Rect, RichText, Sense, Stroke, Vec2, vec2};

use super::{Act, AgentState, Link, Want, art, cards};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::face::{self, Face};
use crate::panels::{Intent, View};
use crate::theme::{self, tokens};
use crate::widgets;
use crate::workspace::Pane;

const WIDTH: f32 = 340.0;

pub fn show(ctx: &egui::Context, st: &mut AgentState, view: &View<'_>, out: &mut Vec<Intent>) {
    let Some(mut popup) = st.popup.take() else { return };
    let Some(place) = view.place(&popup.path) else { return };
    let t = tokens();
    let mut close = false;
    let screen = ctx.content_rect().shrink(10.0);
    // Beside the pointer, and on the side with room.
    let x = if popup.at.x + WIDTH + 30.0 > screen.right() { popup.at.x - WIDTH - 40.0 } else { popup.at.x + 12.0 };
    let at = egui::pos2(x.max(screen.left()), popup.at.y - 20.0);
    let area = egui::Area::new(egui::Id::unique("agent-popup")).order(egui::Order::Foreground).current_pos(at).constrain_to(screen).show(
        ctx,
        |ui| {
            let frame = egui::Frame::new().fill(t.chrome).corner_radius(12).inner_margin(12.0).shadow(egui::Shadow {
                offset: [0, 10],
                blur: 36,
                spread: 0,
                color: Color32::from_black_alpha(150),
            });
            let r = frame.show(ui, |ui| {
                ui.set_width(WIDTH - 24.0);
                ui.spacing_mut().item_spacing = vec2(6.0, 7.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(44.0, 30.0), Sense::hover());
                    Face::block(view, &popup.path).paint(ui, view, r, 5, face::faint(place.edge.enabled), out);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_width(ui.available_width() - 30.0);
                        let name = view.title(&popup.path);
                        ui.add(egui::Label::new(RichText::new(name).font(theme::semibold(13.0))).truncate());
                        ui.label(RichText::new(tr("Ask NeoAgent about this block")).size(10.5).color(t.text_faint));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = icons::button(ui, Icon::Close, 20.0, tr("Close"), Weight::Normal).clicked();
                    });
                });
                if st.link != Link::Ready {
                    ui.label(RichText::new(tr("NeoAgent works with an AI service of your choice and your own key.")).color(t.text_dim));
                    if widgets::pill_primary(ui, tr("Connect…")).clicked() {
                        out.push(Intent::ShowPane(Pane::Agent));
                        close = true;
                    }
                    return;
                }
                let busy = st.is_busy();
                let here = |w: Want| Intent::Agent(Act::Ask(w.at_block()));
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for word in [tr("Softer"), tr("Bolder")] {
                            if art::idea(ui, word).clicked() {
                                out.push(here(Want::change(word, Some(popup.path.clone()))));
                            }
                        }
                        if art::idea(ui, tr("Three Alternatives")).clicked() {
                            out.push(here(Want::alternatives("", Some(popup.path.clone()))));
                        }
                    });
                    let hint = tr("Or say what you would like");
                    if let Some(text) = ask_box(ui, &mut popup.text, hint, std::mem::take(&mut popup.fresh)) {
                        out.push(here(Want::change(&text, Some(popup.path.clone()))));
                    }
                });
                if let Some(run) = st.run.as_ref().filter(|r| r.want.popup) {
                    progress(ui, run, out);
                }
                if let Some(id) = popup.entry
                    && let Some(i) = st.entries.iter().position(|e| e.id == id)
                {
                    ui.separator();
                    let mut e = st.entries.remove(i);
                    st.drawn = Some((id, e.want.clone()));
                    let most = (screen.height() * 0.6).max(200.0);
                    egui::ScrollArea::vertical().max_height(most).min_scrolled_height(most).auto_shrink([false, true]).show(ui, |ui| {
                        cards::body(ui, st, &mut e, view, true, out);
                    });
                    st.drawn = None;
                    st.entries.insert(i.min(st.entries.len()), e);
                }
            });
            art::ring(ui.painter(), r.response.rect.shrink(0.5), 12.0, 1.0, 0.1, 0.9);
        },
    );
    // A menu over it (of its text box) takes the next press or Escape for itself.
    let menu = egui::Popup::is_any_open(ctx);
    let esc = !menu && !ctx.text_edit_focused() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    // A press anywhere else puts it away, unless it is still at work.
    let press = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
    let away = press.is_some_and(|p| !area.response.rect.contains(p)) && popup.age > 6 && st.run.is_none() && !menu;
    popup.age = popup.age.saturating_add(1);
    if !(close || esc || away) {
        st.popup = Some(popup);
    }
}

/// What it is doing, in one line, with the last pictures it tried.
fn progress(ui: &mut egui::Ui, run: &super::Run, out: &mut Vec<Intent>) {
    let t = tokens();
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.5), Sense::hover());
    art::running(ui, line);
    ui.horizontal(|ui| {
        let w = ui.available_width() - 62.0;
        ui.allocate_ui(vec2(w, 20.0), |ui| {
            ui.set_width(w);
            ui.add(egui::Label::new(RichText::new(&run.doing).size(12.0).color(t.text)).truncate());
        });
        if widgets::pill(ui, tr("Stop")).clicked() {
            out.push(Intent::Agent(Act::Stop));
        }
    });
    let pics: Vec<_> = run.drafts.iter().map(|(_, p, _)| p).chain(run.tried.iter().rev().map(|(_, p)| p)).take(5).collect();
    if !pics.is_empty() {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let w = (row.width() - 4.0 * 5.0) / 5.0;
        for (i, p) in pics.into_iter().enumerate() {
            let r = Rect::from_min_size(row.min + vec2(i as f32 * (w + 5.0), 0.0), vec2(w, 38.0));
            widgets::cover(ui.painter(), p.tex(ui.ctx()), r, 4, Color32::WHITE);
        }
    }
}

/// One line to write in, with a button to send it. Returns what was sent.
pub fn ask_box(ui: &mut egui::Ui, text: &mut String, hint: &str, focus: bool) -> Option<String> {
    let t = tokens();
    let w = ui.available_width();
    let r = ui
        .scope(|ui| {
            let v = ui.visuals_mut();
            v.text_edit_bg_color = Some(t.field);
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.field_border);
            for x in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                x.corner_radius = egui::CornerRadius::same(15);
            }
            let edit = egui::TextEdit::singleline(text)
                .hint_text(RichText::new(hint).color(t.text_faint))
                .margin(egui::Margin { left: 13, right: 36, top: 7, bottom: 7 })
                .char_limit(1200);
            ui.add_sized([w, 30.0], edit)
        })
        .inner;
    widgets::edit_menu(ui, &r, text, false);
    if focus {
        r.request_focus();
    }
    let ready = !text.trim().is_empty() && ui.is_enabled();
    let b = Rect::from_center_size(r.rect.right_center() - vec2(16.0, 0.0), Vec2::splat(23.0));
    let send = ui.interact(b, r.id.with("send"), if ready { Sense::click() } else { Sense::hover() });
    send.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready, tr("Ask")));
    if ready {
        art::fill(ui.painter(), b, 11.5, art::hue);
    } else {
        ui.painter().rect_filled(b, 11.5, theme::fade(Color32::WHITE, 0.08));
    }
    icons::paint(ui.painter(), Icon::Send, b.shrink(5.5), if ready { Color32::WHITE } else { t.text_faint });
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if ready && (enter || send.on_hover_text(trf("Ask ({key})", &[("key", "Enter")])).clicked()) {
        return Some(std::mem::take(text));
    }
    None
}
