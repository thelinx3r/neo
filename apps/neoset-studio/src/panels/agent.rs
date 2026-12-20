//! NeoAgent: describe a look in words, or show a reference picture, and get stacks built from
//! the nodes of your own NeoDAG, ready to preview and add.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, RichText, Ui};
use neoagent::{Proposal, Source, Variant};
use neodag::NodeId;
use neofx::Image;

use super::{Intent, View, badge, heading};
use crate::i18n::{tr, trf};
use crate::jobs::{AgentAsk, AgentStatus};
use crate::theme::{self, tokens};
use crate::widgets;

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

/// Pictures of the proposals, by index.
#[derive(Default)]
pub struct ProposalThumbs(std::collections::BTreeMap<usize, egui::TextureHandle>);

impl ProposalThumbs {
    pub fn get(&self, i: &usize) -> Option<&egui::TextureHandle> {
        self.0.get(i)
    }

    pub fn insert(&mut self, i: usize, t: egui::TextureHandle) {
        self.0.insert(i, t);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl std::fmt::Debug for ProposalThumbs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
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
    /// Pictures of the proposals, by index, as they finish.
    pub thumbs: ProposalThumbs,
    /// Proposals already added to the NeoDAG, by index, with the node each became.
    pub added: std::collections::BTreeMap<usize, NodeId>,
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
    ui.label(RichText::new(tr("Describe a look, or show a reference picture. NeoAgent builds it as a stack of your own nodes, which you can then edit like any other.")).color(tokens().text_dim));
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
        if ui.add_enabled_ui(can, |ui| widgets::pill_primary(ui, format!("✨ {}", tr("Build Stacks")))).inner.clicked() || (enter && can) {
            out.push(Intent::AgentAsk(AgentAsk::Prompt(st.prompt.trim().to_owned())));
        }
        if widgets::pill(ui, format!("🖼 {}", tr("Reference Picture…")))
            .on_hover_text(tr("Match the look of another picture (you can also drop one here)"))
            .clicked()
        {
            out.push(Intent::AgentPickReference);
        }
        if status.thinking {
            ui.spinner();
            ui.label(RichText::new(tr("Thinking…")).color(tokens().text_dim));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for e in EXAMPLES {
            if ui
                .add(
                    egui::Button::new(RichText::new(tr(e)).small().color(tokens().text_dim))
                        .corner_radius(255)
                        .fill(egui::Color32::TRANSPARENT),
                )
                .clicked()
            {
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
                    if ui.add_enabled_ui(!status.thinking, |ui| widgets::pill(ui, tr("Match This Picture"))).inner.clicked() {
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
        ui.colored_label(tokens().warning, e);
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
                    .color(tokens().text_dim),
            );
        }
    });
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (i, p) in st.proposals.iter().enumerate() {
            card(ui, st, view, p, i, out);
        }
    });
}

fn card(ui: &mut Ui, st: &AgentState, view: &View<'_>, p: &Proposal, i: usize, out: &mut Vec<Intent>) {
    let t = tokens();
    let previewing = st.previewing == Some(i);
    let stroke = if previewing { egui::Stroke::new(1.5, t.agent) } else { egui::Stroke::new(1.0, t.card_border) };
    egui::Frame::new().fill(t.card).stroke(stroke).corner_radius(t.radius).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            // The proposal on your picture: click it to preview it large.
            let side = egui::vec2(112.0, 72.0);
            let (r, resp) = ui.allocate_exact_size(side, egui::Sense::click());
            match st.thumbs.get(&i) {
                Some(tex) => {
                    let size = tex.size_vec2();
                    let k = (side.x / size.x).min(side.y / size.y);
                    let img = egui::Rect::from_center_size(r.center(), size * k);
                    ui.painter().rect_filled(r, t.radius_sm, t.canvas);
                    ui.painter().image(
                        tex.id(),
                        img,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                None => {
                    ui.painter().rect_filled(r, t.radius_sm, t.canvas);
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(14.0), t.text_faint);
                }
            }
            if resp.hovered() {
                ui.painter().rect_stroke(r, t.radius_sm, egui::Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
            }
            let tip = if previewing { tr("Stop previewing") } else { tr("Preview it on the whole picture") };
            if resp.on_hover_text(tip).clicked() {
                out.push(Intent::AgentPreview(if previewing { None } else { Some(i) }));
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(&p.name).font(theme::semibold(13.0)));
                ui.horizontal(|ui| {
                    badge(ui, tr(p.variant.label()), t.accent);
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(54.0, 5.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 2.5, t.field_border);
                    let fill = egui::Rect::from_min_size(r.min, egui::vec2(r.width() * p.confidence.clamp(0.0, 1.0), r.height()));
                    ui.painter().rect_filled(fill, 2.5, t.ok);
                    ui.label(
                        RichText::new(trf("{pct}% match", &[("pct", &format!("{:.0}", p.confidence * 100.0))])).small().color(t.text_dim),
                    );
                    resp.on_hover_text(tr("How well NeoAgent thinks this answers you"));
                });
                for b in &p.blocks {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let color = match &b.source {
                            Source::Existing(id) => view.facts.color(id),
                            Source::Helper(_) => t.agent,
                        };
                        let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, color);
                        let name = ui.label(RichText::new(&b.name).small());
                        if !b.reason.is_empty() {
                            name.on_hover_text(&b.reason);
                        }
                        ui.label(RichText::new(format!("{:.0}%", b.strength * 100.0)).monospace().small().color(t.text_faint));
                    });
                }
            });
        });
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
                    badge(ui, &text, t.text_dim);
                }
            });
        }
        if !p.similar.is_empty() {
            let names: Vec<String> = p.similar.iter().take(3).map(|(id, s)| format!("{} ({:.0}%)", view.name_of(id), s * 100.0)).collect();
            ui.label(RichText::new(trf("Close to: {list}", &[("list", &names.join(", "))])).small().color(t.text_dim));
        }
        if !p.notes.is_empty() {
            ui.label(RichText::new(p.notes.join(" ")).small().color(t.text_dim));
        }
        ui.horizontal(|ui| {
            let label = if previewing { tr("Stop Preview") } else { tr("Preview") };
            if widgets::pill(ui, label).clicked() {
                out.push(Intent::AgentPreview(if previewing { None } else { Some(i) }));
            }
            match st.added.get(&i).filter(|id| view.graph.node(id).is_some()) {
                Some(id) => {
                    ui.label(RichText::new(format!("✔ {}", tr("Added"))).color(t.ok));
                    if widgets::pill(ui, tr("Open")).on_hover_text(tr("Select the node it became")).clicked() {
                        out.push(Intent::Select(id.clone()));
                    }
                }
                None => {
                    if widgets::pill_primary(ui, format!("+ {}", tr("Add to NeoDAG")))
                        .on_hover_text(tr("Add it to your NeoDAG as a node you can edit, with paths to the nodes it uses"))
                        .clicked()
                    {
                        out.push(Intent::AgentAccept(i));
                    }
                }
            }
        });
    });
    ui.add_space(4.0);
}
