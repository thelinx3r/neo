//! "Show Me Around": a short tour in the real window. Every stop lights up one part of it, says
//! what it is for, and has something small to try. Nothing is locked meanwhile.

use std::collections::HashMap;
use std::time::Instant;

use eframe::egui::{self, Color32, Rect, RichText, Stroke, StrokeKind, Vec2, pos2, vec2};

use super::Studio;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::Peek;
use crate::theme::{self, tokens};
use crate::widgets;
use crate::workspace::{self, Pane};

/// A part of the window a stop can point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Spot {
    Pane(Pane),
    Workspaces,
    /// The way to NeoAgent.
    Agent,
    /// The buttons that save and export.
    Keep,
}

/// One stop of the tour.
struct Stop {
    at: Spot,
    title: &'static str,
    text: &'static str,
    /// What to try.
    task: &'static str,
}

const STOPS: [Stop; 7] = [
    Stop {
        at: Spot::Pane(Pane::Library),
        title: "Pick any look",
        text: "Every preset is shown on your own picture. Pointing tries it, a click opens it as your own copy.",
        task: "Click a preset you like",
    },
    Stop {
        at: Spot::Pane(Pane::Controls),
        title: "Make it yours",
        text: "These sliders change the look the most, whatever preset it came from. A double click puts one back.",
        task: "Move a slider",
    },
    Stop {
        at: Spot::Pane(Pane::Steps),
        title: "See what it is made of",
        text: "A look is a list of steps. The eye shows your picture without one, the light shows what it changes, and the bar how much it matters. Click a step to change it alone.",
        task: "Point at an eye",
    },
    Stop {
        at: Spot::Pane(Pane::Timeline),
        title: "Nothing gets lost",
        text: "Every change is kept here with a small picture, so you can try anything and go back to any moment.",
        task: "Click an earlier moment",
    },
    Stop {
        at: Spot::Workspaces,
        title: "More ways to work",
        text: "Explore grows nine pictures around the one you click. Blend mixes two looks. Build shows nodes and blocks to drag and connect, Watch plays the look back, and Overview is a map of everything.",
        task: "Have a look at one of them",
    },
    Stop {
        at: Spot::Agent,
        title: "Or just say it",
        text: "Tell NeoAgent what your picture should become, or press the star on any block. It comes back with pictures to choose from and controls made for your words. It thinks with an AI service through a key of your own; everything else works without one.",
        task: "",
    },
    Stop {
        at: Spot::Keep,
        title: "Keep what you made",
        text: "Save your look as a preset for other pictures, or export this picture. What you do is also saved by itself, for the next time.",
        task: "",
    },
];

/// The tour while it is on.
#[derive(Debug)]
pub(super) struct Tour {
    stop: usize,
    since: Instant,
    /// What the task is measured against: the look and the version once the stop stands there
    /// (what led to it is still being carried out before).
    from: Option<(u64, Option<u32>)>,
    drawn: u32,
    tried: bool,
}

/// Where the parts of the window are, as last drawn.
pub(super) type Spots = HashMap<Spot, Rect>;

impl Studio {
    /// Starts the tour from its first stop.
    pub(super) fn show_around(&mut self) {
        self.go_to_stop(0);
    }

    /// Whether the tour is on, and at which stop.
    pub fn tour_stop(&self) -> Option<usize> {
        self.tour.as_ref().map(|t| t.stop)
    }

    fn go_to_stop(&mut self, stop: usize) {
        let Some(s) = STOPS.get(stop) else {
            self.end_tour();
            return;
        };
        if let Spot::Pane(p) = s.at {
            workspace::show(&mut self.layout, p);
        }
        self.tour = Some(Tour { stop, since: Instant::now(), from: None, drawn: 0, tried: false });
    }

    fn end_tour(&mut self) {
        self.tour = None;
        if !self.prefs.toured {
            self.prefs.toured = true;
            self.prefs_changed = true;
        }
    }

    pub(super) fn tour(&mut self, ctx: &egui::Context) {
        // It waits behind the start screen and dialogs.
        if self.dialogs.is_open() {
            return;
        }
        let version = self.doc.history.current().map(|v| v.id);
        let look = self.doc.look_rev();
        let Some(t) = &mut self.tour else { return };
        t.drawn += 1;
        if t.drawn == 2 {
            t.from = Some((look, version));
        }
        let (index, stop, from) = (t.stop, &STOPS[t.stop], t.from);
        let tried = t.tried
            || match stop.at {
                Spot::Pane(Pane::Steps) => matches!(self.peek, Some(Peek::Without(_) | Peek::Lit(_))) || !self.sel.path.is_empty(),
                Spot::Pane(Pane::Timeline) => from.is_some_and(|f| version < f.1),
                Spot::Pane(_) => from.is_some_and(|f| look != f.0),
                Spot::Workspaces => self.workspace != workspace::Workspace::Simple,
                Spot::Agent | Spot::Keep => false,
            };
        let age = t.since.elapsed().as_secs_f32();
        if let Some(t) = &mut self.tour {
            t.tried = tried;
        }
        let Some(target) = self.spots.get(&stop.at).copied() else { return };
        let k = tokens();
        let come = widgets::ease(age / 0.35);

        // The part it is about, lit up: strongly at first, then calmly.
        let over = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("tour-light"));
        let p = ctx.layer_painter(over);
        let pulse = (1.0 - age / 2.4).clamp(0.0, 1.0) * (0.5 + 0.5 * (age * 5.0).sin());
        let ring = target.shrink(1.0).expand(10.0 * (1.0 - come));
        for (i, a) in [0.30, 0.16, 0.08].into_iter().enumerate() {
            let grow = i as f32 * 2.0 + 1.0;
            p.rect_stroke(
                ring.expand(grow),
                6.0,
                Stroke::new(2.0, theme::fade(k.accent, (a + 0.4 * pulse * a) * come)),
                StrokeKind::Outside,
            );
        }
        p.rect_stroke(ring, 5.0, Stroke::new(2.0, theme::fade(k.accent, come)), StrokeKind::Inside);
        if age < 2.4 {
            ctx.request_repaint();
        }

        // The card stands beside it, on the side with the most room, with its beak to it.
        let screen = ctx.content_rect();
        let size = vec2(320.0, ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("tour-height"))).unwrap_or(190.0));
        let gap = 18.0;
        let (left, right) = (target.left() - screen.left(), screen.right() - target.right());
        let bar = target.height() < 60.0;
        let (at, beak) = if bar {
            let x = (target.center().x - size.x / 2.0).clamp(screen.left() + 12.0, screen.right() - size.x - 12.0);
            (pos2(x, target.bottom() + gap), [vec2(-9.0, 10.0), vec2(9.0, 10.0)])
        } else {
            let y = (target.top() + 70.0)
                .min(target.center().y - size.y / 2.0 + 40.0)
                .clamp(screen.top() + 12.0, screen.bottom() - size.y - 12.0);
            if right > left {
                (pos2(target.right() + gap, y), [vec2(10.0, -9.0), vec2(10.0, 9.0)])
            } else {
                (pos2(target.left() - gap - size.x, y), [vec2(-10.0, -9.0), vec2(-10.0, 9.0)])
            }
        };
        let tip = if bar {
            pos2(target.center().x.clamp(at.x + 24.0, at.x + size.x - 24.0), at.y - 10.0)
        } else if right > left {
            pos2(at.x - 10.0, at.y + 34.0)
        } else {
            pos2(at.x + size.x + 10.0, at.y + 34.0)
        };
        let mut next = None;
        let mut end = false;
        let card = egui::Area::new(egui::Id::unique("tour")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(k.chrome)
                .stroke(Stroke::new(1.0, theme::fade(k.accent, 0.8)))
                .corner_radius(12)
                .inner_margin(16.0)
                .shadow(egui::Shadow { offset: [0, 10], blur: 36, spread: 0, color: Color32::from_black_alpha(150) });
            frame.show(ui, |ui| {
                ui.set_width(size.x - 34.0);
                ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr(stop.title)).font(theme::semibold(16.0)).color(k.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        end = icons::button(ui, Icon::Close, 20.0, tr("End the tour"), Weight::Normal).clicked();
                    });
                });
                ui.label(RichText::new(tr(stop.text)).size(12.5).color(theme::fade(k.text, 0.88)));
                if !stop.task.is_empty() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                        if tried {
                            ui.painter().circle_filled(r.center(), 8.5, k.ok);
                            icons::paint(ui.painter(), Icon::Check, Rect::from_center_size(r.center(), Vec2::splat(11.0)), Color32::WHITE);
                        } else {
                            ui.painter().circle_stroke(r.center(), 7.5, Stroke::new(1.5, k.accent));
                        }
                        let words = RichText::new(tr(stop.task)).font(theme::semibold(12.5));
                        ui.label(words.color(if tried { k.text_dim } else { k.text }));
                    });
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(STOPS.len() as f32 * 12.0, 24.0), egui::Sense::hover());
                    let place = trf("Stop {n} of {all}", &[("n", &(index + 1).to_string()), ("all", &STOPS.len().to_string())]);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &place));
                    for i in 0..STOPS.len() {
                        let c = pos2(r.left() + 5.0 + i as f32 * 12.0, r.center().y);
                        ui.painter().circle_filled(
                            c,
                            if i == index { 4.0 } else { 3.0 },
                            if i <= index { k.accent } else { k.field_border },
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let last = index + 1 == STOPS.len();
                        if widgets::pill_primary(ui, if last { tr("Start Creating") } else { tr("Next") }).clicked() {
                            next = Some(index + 1);
                        }
                        if index > 0 && widgets::pill(ui, tr("Back")).clicked() {
                            next = Some(index - 1);
                        }
                    });
                });
            });
        });
        let h = card.response.rect.height();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("tour-height"), h));
        let p = ctx.layer_painter(card.response.layer_id);
        let points = vec![tip, tip + beak[0], tip + beak[1]];
        p.add(egui::Shape::convex_polygon(points, theme::fade(k.accent, 0.9), Stroke::NONE));
        if end {
            self.end_tour();
        } else if let Some(n) = next {
            self.go_to_stop(n);
        }
    }
}
