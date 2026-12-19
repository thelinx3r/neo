//! NeoAgent: describe a look in words, or show a reference picture, and get stacks built from
//! the nodes of your own NeoDAG, ready to preview and add.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, RichText, Ui};
use neoagent::{Proposal, Source, Variant};
use neofx::Image;

use super::{Intent, View, badge, heading};
use crate::i18n::{tr, trf};
use crate::jobs::{AgentAsk, AgentStatus};
use crate::theme::{self, TOKENS};

/// A reference picture.
pub struct Reference {
    pub image: Arc<Image>,
    pub texture: egui::TextureHandle,
    pub name: String,
}

impl std::fmt::Debug for Reference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reference").field("name", &self.name).finish_non_exhaustive()
    }
}

/// The agent panel's state.
#[derive(Debug, Default)]
pub struct AgentState {
    pub prompt: String,
    pub reference: Option<Reference>,
    pub proposals: Vec<Proposal>,
    /// What the proposals answer.
    pub asked: String,
    pub error: Option<String>,
    pub took: Option<Duration>,
    pub previewing: Option<usize>,
    pub focus_prompt: bool,
}

const EXAMPLES: [&str; 8] = [
    "warm faded film with heavy grain",
    "cyberpunk night city",
    "dreamy pastel haze",
    "broken VHS tape",
    "moody teal and orange cinema",
    "crisp black and white with strong contrast",
    "less contrast, slightly cooler",
    "glitchy neon poster",
];

pub fn show(ui: &mut Ui, st: &mut AgentState, status: &AgentStatus, view: &View<'_>, out: &mut Vec<Intent>) {
    ui.label(RichText::new(tr("Describe a look, or show a reference picture. NeoAgent builds it as a stack of your own nodes, which you can then edit like any other.")).color(TOKENS.text_weak));
    if status.total > 0 && status.measured < status.total {
        ui.add(
            egui::ProgressBar::new(status.measured as f32 / status.total as f32)
                .text(trf("Learning your library… {a} of {b}", &[("a", &status.measured.to_string()), ("b", &status.total.to_string())])),
        );
    }
    let prompt = ui.add(
        egui::TextEdit::multiline(&mut st.prompt)
            .hint_text(tr("e.g. warm faded film with heavy grain"))
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .return_key(Some(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter))),
    );
    if std::mem::take(&mut st.focus_prompt) {
        prompt.request_focus();
    }
    let enter = prompt.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
    ui.horizontal(|ui| {
        let can = !st.prompt.trim().is_empty() && !status.thinking;
        if ui.add_enabled(can, egui::Button::new(RichText::new(format!("✨ {}", tr("Build stacks"))).strong())).clicked() || (enter && can)
        {
            out.push(Intent::AgentAsk(AgentAsk::Prompt(st.prompt.trim().to_owned())));
        }
        if ui.button(format!("🖼 {}", tr("Reference picture…"))).clicked() {
            out.push(Intent::AgentPickReference);
        }
        if status.thinking {
            ui.spinner();
            ui.label(RichText::new(tr("Thinking…")).color(TOKENS.text_weak));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for e in EXAMPLES {
            if ui.add(egui::Button::new(RichText::new(tr(e)).small()).corner_radius(10.0)).clicked() {
                st.prompt = tr(e).to_owned();
                out.push(Intent::AgentAsk(AgentAsk::Prompt(st.prompt.clone())));
            }
        }
    });
    if let Some(r) = &st.reference {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let size = r.texture.size_vec2();
            let k = 72.0 / size.y.max(1.0);
            ui.image((r.texture.id(), size * k));
            ui.vertical(|ui| {
                ui.label(RichText::new(&r.name).strong());
                ui.horizontal(|ui| {
                    if ui.add_enabled(!status.thinking, egui::Button::new(tr("Match this picture"))).clicked() {
                        out.push(Intent::AgentAsk(AgentAsk::Reference(Arc::clone(&r.image))));
                    }
                    if ui.small_button("×").on_hover_text(tr("Forget the reference")).clicked() {
                        out.push(Intent::AgentClearReference);
                    }
                });
            });
        });
    }
    if let Some(e) = &st.error {
        ui.colored_label(TOKENS.warn, e);
    }
    if st.proposals.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        heading(ui, "Proposals");
        if let Some(t) = st.took {
            ui.label(
                RichText::new(trf("for “{q}” in {ms} ms", &[("q", &st.asked), ("ms", &format!("{:.0}", t.as_secs_f64() * 1000.0))]))
                    .small()
                    .color(TOKENS.text_weak),
            );
        }
    });
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (i, p) in st.proposals.iter().enumerate() {
            card(ui, view, p, i, st.previewing == Some(i), out);
        }
    });
}

fn card(ui: &mut Ui, view: &View<'_>, p: &Proposal, i: usize, previewing: bool, out: &mut Vec<Intent>) {
    let stroke = if previewing { egui::Stroke::new(1.5, TOKENS.accent_alt) } else { egui::Stroke::new(1.0, TOKENS.line) };
    egui::Frame::new().fill(TOKENS.card).stroke(stroke).corner_radius(TOKENS.radius).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(&p.name).strong().size(14.0));
        ui.horizontal(|ui| {
            badge(ui, tr(p.variant.label()), TOKENS.accent);
            let (r, resp) = ui.allocate_exact_size(egui::vec2(70.0, 6.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 3.0, TOKENS.line);
            let fill = egui::Rect::from_min_size(r.min, egui::vec2(r.width() * p.confidence.clamp(0.0, 1.0), r.height()));
            ui.painter().rect_filled(fill, 3.0, TOKENS.ok);
            ui.label(
                RichText::new(trf("{pct}% match", &[("pct", &format!("{:.0}", p.confidence * 100.0))])).small().color(TOKENS.text_weak),
            );
            resp.on_hover_text(tr("How well NeoAgent thinks this answers you"));
        });
        for b in &p.blocks {
            ui.horizontal(|ui| {
                let color = match &b.source {
                    Source::Existing(id) => view.facts.color(id),
                    Source::Helper(_) => TOKENS.accent_alt,
                };
                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 2.0, color);
                let name = ui.label(&b.name);
                if !b.reason.is_empty() {
                    name.on_hover_text(&b.reason);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{:.0}%", b.strength * 100.0)).monospace().small().color(TOKENS.text_weak));
                });
            });
        }
        if !p.concepts.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // From a prompt the weights are emphasis (“heavy grain” is grain ×1.6); from a
                // reference they are the share of the change each concept explains.
                let shares = matches!(p.variant, Variant::Matched | Variant::ClosestLook | Variant::FromLibrary);
                for (c, w) in p.concepts.iter().take(6) {
                    let text = if shares {
                        format!("{c} {:.0}%", w * 100.0)
                    } else if (w - 1.0).abs() < 0.05 {
                        c.clone()
                    } else {
                        format!("{c} ×{w:.1}")
                    };
                    badge(ui, &text, theme::shade(TOKENS.text_weak, 1.2));
                }
            });
        }
        if !p.similar.is_empty() {
            let names: Vec<String> = p.similar.iter().take(3).map(|(id, s)| format!("{} ({:.0}%)", view.name_of(id), s * 100.0)).collect();
            ui.label(RichText::new(trf("Close to: {list}", &[("list", &names.join(", "))])).small().color(TOKENS.text_weak));
        }
        if !p.notes.is_empty() {
            ui.label(RichText::new(p.notes.join(" ")).small().color(TOKENS.text_weak));
        }
        ui.horizontal(|ui| {
            let label = if previewing { tr("Previewing") } else { tr("Preview") };
            if ui.selectable_label(previewing, format!("👁 {label}")).clicked() {
                out.push(Intent::AgentPreview(if previewing { None } else { Some(i) }));
            }
            if ui.button(RichText::new(format!("+ {}", tr("Add to NeoDAG"))).color(TOKENS.ok)).clicked() {
                out.push(Intent::AgentAccept(i));
            }
        });
    });
    ui.add_space(4.0);
}
