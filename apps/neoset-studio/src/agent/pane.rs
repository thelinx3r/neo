//! The NeoAgent view: a box to ask in, the way in without words, and a card for each result.

use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use neoagent::connect::Provider;
use neoagent::cost;

use super::{Act, AgentState, Form, Link, Want, art, cards, ideas, popup};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::panels::{Intent, ThumbKey, View, want_thumb};
use crate::theme::{self, tokens};
use crate::widgets;

pub fn show(ui: &mut Ui, st: &mut AgentState, view: &View<'_>, out: &mut Vec<Intent>) {
    if st.link != Link::Ready {
        egui::ScrollArea::vertical().id_salt("agent-connect").auto_shrink([false; 2]).show(ui, |ui| connect(ui, st, view, out));
        return;
    }
    header(ui, st);
    if st.settings {
        egui::ScrollArea::vertical().id_salt("agent-settings").auto_shrink([false; 2]).show(ui, |ui| settings(ui, st, out));
        return;
    }
    composer(ui, st, view, out);
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("agent-cards").auto_shrink([false; 2]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        if let Some(run) = st.run.as_ref().filter(|r| !r.want.popup) {
            working(ui, run, out);
        }
        let mut entries = std::mem::take(&mut st.entries);
        for e in &mut entries {
            st.drawn = Some((e.id, e.want.clone()));
            ui.push_id(("agent-card", e.id), |ui| cards::entry(ui, st, e, view, out));
        }
        st.drawn = None;
        st.entries = entries;
        if st.entries.is_empty() && st.run.is_none() {
            welcome(ui, st, view, out);
        }
        ui.add_space(12.0);
    });
}

/// The model, what was spent, and the settings.
fn header(ui: &mut Ui, st: &mut AgentState) {
    let t = tokens();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::hover());
        art::star(ui, r.center(), 8.0, st.is_busy());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let weight = if st.settings { Weight::On } else { Weight::Normal };
            if icons::button(ui, Icon::Cog, 22.0, tr("NeoAgent settings: model, spending, what it remembers"), weight).clicked() {
                st.settings = !st.settings;
            }
            let spent = st.store.spent();
            let text = match st.store.ledger.limit {
                Some(l) => trf("{spent} of {limit}", &[("spent", &cost::dollars(spent)), ("limit", &cost::dollars(l))]),
                None => cost::dollars(spent),
            };
            let tight = st.store.ledger.limit.is_some_and(|l| spent > l * 0.85);
            let r = ui.label(RichText::new(text).size(11.5).color(if tight { t.warning } else { t.text_dim }));
            r.on_hover_text(tr(
                "About what NeoAgent has cost you this month, reckoned from the service's public prices. The service's own bill is what counts.",
            ));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let name = RichText::new(st.store.model_name()).size(11.5).color(t.text_dim);
                ui.add(egui::Label::new(name).truncate()).on_hover_text(tr("The model NeoAgent thinks with"));
            });
        });
    });
}

/// The box, and what it is about.
fn composer(ui: &mut Ui, st: &mut AgentState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let block = (!view.sel.path.is_empty() && view.sel.more.is_empty() && !st.whole).then(|| view.sel.path.clone());
    ui.add_enabled_ui(!st.is_busy(), |ui| {
        let w = ui.available_width();
        if art::button(ui, tr("Show Me Three Directions"), Some(w), !st.is_busy())
            .on_hover_text(tr("NeoAgent reads your photo and makes three quite different looks for it"))
            .clicked()
        {
            let hint = std::mem::take(&mut st.text);
            out.push(Intent::Agent(Act::Ask(Want::directions(&hint))));
        }
        ui.add_space(1.0);
        let hint = match &block {
            Some(p) => trf("What should {block} be like?", &[("block", &view.title(p))]),
            None if view.doc.is_blank() => tr("Or say what you are after: a mood, a place, a memory").to_owned(),
            None => tr("Say what to change, or ask why").to_owned(),
        };
        let focus = std::mem::take(&mut st.focus);
        if let Some(text) = popup::ask_box(ui, &mut st.text, &hint, focus) {
            out.push(Intent::Agent(Act::Ask(Want::change(&text, block.clone()))));
        }
        // In a narrow view the reference picture gets a line of its own.
        let narrow = ui.available_width() < 300.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            if view.sel.path.is_empty() || !view.sel.more.is_empty() {
                ui.label(RichText::new(tr("About the whole picture")).size(11.0).color(t.text_faint));
            } else {
                let name = view.title(&view.sel.path);
                if widgets::chip(ui, &name, !st.whole, None).on_hover_text(tr("Ask about this block alone")).clicked() {
                    st.whole = false;
                }
                if widgets::chip(ui, tr("Whole picture"), st.whole, None).on_hover_text(tr("Ask about the look as a whole")).clicked() {
                    st.whole = true;
                }
            }
            if !narrow {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| reference(ui, st, out));
            }
        });
        if narrow {
            ui.horizontal(|ui| reference(ui, st, out));
        }
    });
}

/// The picture whose style it should go by, or the way to give it one.
fn reference(ui: &mut Ui, st: &mut AgentState, out: &mut Vec<Intent>) {
    let Some((name, _, pic)) = &st.reference else {
        let tip = tr("Give it a picture whose colors, light and mood you like");
        if icons::worded(ui, Icon::Picture, tr("Like this picture"), tip, false).clicked() {
            out.push(Intent::Agent(Act::PickReference));
        }
        return;
    };
    let away = icons::button(ui, Icon::Close, 18.0, tr("Take the reference picture away"), Weight::Normal).clicked();
    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 22.0), Sense::hover());
    widgets::cover(ui.painter(), pic.tex(ui.ctx()), r, 4, Color32::WHITE);
    art::ring(ui.painter(), r, 4.0, 1.0, 0.1, 1.0);
    resp.on_hover_text(trf("In the style of {name}: its colors, light and mood, not what is in it", &[("name", name)]));
    if away {
        st.reference = None;
    }
}

/// While it works, for those who look here rather than at the picture.
fn working(ui: &mut Ui, run: &super::Run, out: &mut Vec<Intent>) {
    let t = tokens();
    let frame = egui::Frame::new().fill(theme::shade(t.chrome, 1.12)).corner_radius(10).inner_margin(12.0);
    let r = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (s, _) = ui.allocate_exact_size(vec2(20.0, 24.0), Sense::hover());
            art::star(ui, s.center(), 9.0, true);
            let w = ui.available_width() - 62.0;
            ui.allocate_ui(vec2(w, 24.0), |ui| {
                ui.set_width(w);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(RichText::new(&run.doing).font(theme::semibold(12.5))).truncate());
                    ui.add(egui::Label::new(RichText::new(run.want.said()).size(11.0).color(t.text_faint)).truncate());
                });
            });
            if widgets::pill(ui, tr("Stop")).clicked() {
                out.push(Intent::Agent(Act::Stop));
            }
        });
    });
    art::ring(ui.painter(), r.response.rect.shrink(0.5), 10.0, 1.5, ui.input(|i| i.time) as f32 * 0.35, 1.0);
    ui.ctx().request_repaint();
}

/// Before the first request: things to try.
fn welcome(ui: &mut Ui, st: &AgentState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.add_space(4.0);
    let title = if view.doc.is_blank() { tr("Ideas for this photo") } else { tr("Ideas for this look") };
    ui.label(RichText::new(title).font(theme::semibold(12.0)).color(t.text_dim));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for idea in ideas(&st.photo.readings, view.doc.is_blank()) {
            if art::idea(ui, idea).clicked() {
                out.push(Intent::Agent(Act::Ask(Want::change(idea, None))));
            }
        }
    });
    ui.add_space(6.0);
    for (icon, text) in [
        (Icon::Light, tr("Every block has a star as well: ask for “softer” or three alternatives right there.")),
        (Icon::Undo, tr("Whatever it changes comes as a card with its own Undo.")),
        (Icon::Star, tr("It learns what you like from what you choose.")),
    ] {
        point(ui, icon, text);
    }
    let (each, measured) = st.store.per_request();
    let known = st.store.known_price().is_some();
    let text = if !known {
        tr("The price of this model is not known here. The service shows what it costs.").to_owned()
    } else if measured {
        trf("Your requests have cost about {cost} each this month.", &[("cost", &cost::dollars(each))])
    } else {
        trf("Three directions cost roughly {cost} with this model.", &[("cost", &cost::dollars(each))])
    };
    point(ui, Icon::Flag, &text);
}

fn point(ui: &mut Ui, icon: Icon, text: &str) {
    let t = tokens();
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(20.0, 16.0), Sense::hover());
        icons::paint(ui.painter(), icon, Rect::from_center_size(r.center(), Vec2::splat(13.0)), theme::shade(art::hue(0.4), 1.4));
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(t.text_dim)).wrap());
    });
}

// ------------------------------------------------------------------------------------------------
// Before there is a key

/// Presets that show, without any model, what three directions look like: by how light the photo is.
const DARK: [&str; 3] = ["s.neon_noir", "l.watercolour_journal", "l.swirling_night"];
const LIGHT: [&str; 3] = ["l.travel_poster", "l.golden_seams", "l.vapor_dream"];

fn connect(ui: &mut Ui, st: &mut AgentState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
        art::star(ui, r.center(), 11.0, st.link == Link::Checking);
        // Wrapped: a line that does not would make the whole view wider than its place, and put the
        // ends of everything below it out of sight.
        ui.add(egui::Label::new(RichText::new(tr("Tell your photo what to become")).font(theme::semibold(16.0))).wrap());
    });
    ui.add(
        egui::Label::new(
            RichText::new(tr(
                "NeoAgent studies your photo, tries dozens of effects on it and comes back with pictures to choose from and controls made for \
                 your wish.",
            ))
            .color(t.text_dim),
        )
        .wrap(),
    );
    // In a low view the way in comes first, so that all of it can be seen at once.
    let low = ui.clip_rect().height() < 540.0;
    if !low {
        example(ui, st, view, out);
        ui.add_space(2.0);
    }
    ui.add(egui::Label::new(RichText::new(tr("It thinks with an AI service of your choice")).font(theme::semibold(13.0))).wrap());
    let busy = st.link == Link::Checking;
    ui.add_enabled_ui(!busy, |ui| form(ui, st, out));
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.add(egui::Label::new(RichText::new(tr("Checking the key and what it can use…")).color(t.text_dim)).truncate());
        });
    }
    if low {
        ui.add_space(8.0);
        example(ui, st, view, out);
    }
    ui.add_space(12.0);
}

/// Three looks on the person's own photo, so the view shows what it is about.
fn example(ui: &mut Ui, st: &AgentState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let ids = if st.photo.readings.light < 0.5 { DARK } else { LIGHT };
    let there: Vec<&str> = ids.into_iter().filter(|id| view.node(id).is_some()).collect();
    if there.is_empty() {
        return;
    }
    let gap = 6.0;
    let w = (ui.available_width() - gap * (there.len() as f32 - 1.0)) / there.len() as f32;
    let h = (w / st.photo.pic.as_ref().map_or(1.5, |p| p.aspect()).clamp(0.8, 1.9)).min(110.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    for (i, id) in there.iter().enumerate() {
        let r = Rect::from_min_size(row.min + vec2(i as f32 * (w + gap), 0.0), vec2(w, h));
        let tex = want_thumb(view, ThumbKey::Big((*id).to_owned()), out);
        let resp = ui.interact(r, ui.scope_id().with(("agent-example", i)), Sense::click());
        let name = view.node(id).map(|n| tr(&n.name).to_owned()).unwrap_or_default();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf("Open {name}", &[("name", &name)])));
        widgets::thumb(ui, tex, r, 6, false);
        let low = r.with_min_y(r.bottom() - 34.0);
        widgets::scrim_round(ui.painter(), low, 0.75, 6);
        let g = widgets::fit_text(ui, &name, theme::semibold(11.0), Color32::WHITE, w - 12.0);
        ui.painter().galley(pos2(r.left() + 7.0, r.bottom() - 6.0 - g.size().y), g, Color32::WHITE);
        if resp.hovered() {
            art::ring(ui.painter(), r.shrink(1.0), 6.0, 2.0, 0.1, 1.0);
        }
        if resp.on_hover_text(tr("One of your presets, on your photo. Click to open it.")).clicked() {
            out.push(Intent::Open((*id).to_owned()));
        }
    }
    let text = tr("Three presets that suit this photo, to give you the idea. NeoAgent makes new ones.");
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(t.text_faint)).wrap());
}

/// How many frames the clipboard gets to answer the Paste button.
const PATIENCE: u8 = 20;

/// What was pasted for the key field: with the Paste button, or with the keys while the cursor is
/// in no text field at all, as there is only one thing here to paste.
fn pasted(ui: &Ui, f: &mut Form) {
    let asked = f.pasting.is_some();
    if ui.is_enabled() && (asked || !ui.ctx().text_edit_focused()) {
        let text = ui.input_mut(|i| {
            let at = i.events.iter().position(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)))?;
            Some(if let egui::Event::Paste(text) = i.events.remove(at) { text } else { String::new() })
        });
        if let Some(text) = text {
            f.paste(&text);
        }
    }
    if let Some(n) = f.pasting {
        f.pasting = Some(n + 1);
        if n >= PATIENCE {
            f.paste("");
        }
        ui.ctx().request_repaint();
    }
}

fn form(ui: &mut Ui, st: &mut AgentState, out: &mut Vec<Intent>) {
    let t = tokens();
    let f = &mut st.form;
    pasted(ui, f);
    let items = [
        (Provider::Claude, tr("Claude"), tr("Anthropic's models")),
        (Provider::Gemini, tr("Gemini"), tr("Google's models")),
        (Provider::Other, tr("Other"), tr("Any service with a chat completions address")),
    ];
    if widgets::segmented(ui, &items, &mut f.provider) {
        f.problem = None;
    }
    let about = match f.provider {
        Provider::Claude => tr("Paid by use: you add credit to your own account with Anthropic and pay only for what you ask."),
        Provider::Gemini => tr(
            "Has a free allowance per day. With a free key, Google may use what you send, photos too, to improve its products; with a paid key it \
             does not.",
        ),
        Provider::Other => tr("For any service or company server that speaks the common “chat completions” language and can see pictures."),
    };
    ui.add(egui::Label::new(RichText::new(about).size(12.0).color(t.text_dim)).wrap());
    if let Some(page) = f.provider.keys_page() {
        ui.horizontal(|ui| {
            step(ui, 1);
            if widgets::pill(ui, tr("Get a Key…")).on_hover_text(page).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(page));
            }
            ui.add(egui::Label::new(RichText::new(tr("opens in your browser")).size(11.0).color(t.text_faint)).truncate());
        });
    } else {
        ui.horizontal(|ui| {
            step(ui, 1);
            field(ui, &mut f.url, tr("Address, like https://example.com/v1"), false);
        });
    }
    let mut enter = false;
    ui.horizontal(|ui| {
        step(ui, 2);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::pill(ui, tr("Paste")).on_hover_text(tr("Put in the key you copied")).clicked() {
                f.pasting = Some(0);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            let before = f.key.len();
            enter = field(ui, &mut f.key, tr("Paste the key here"), true);
            if f.key.len() != before {
                f.changed();
            }
        });
    });
    if f.provider == Provider::Other {
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            field(ui, &mut f.model, tr("Model (leave empty to choose from a list)"), false);
        });
    }
    ui.horizontal(|ui| {
        ui.add_space(26.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let mut keep = !f.forget;
        let tip = tr("In this computer's own password store. It is never written into your projects, presets or settings.");
        if ui.checkbox(&mut keep, tr("Keep the key on this computer")).on_hover_text(tip).changed() {
            f.forget = !keep;
        }
    });
    if let Some(p) = &f.problem {
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 16.0), Sense::hover());
            ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(3.0, 14.0)), 1.5, t.danger);
            ui.add(egui::Label::new(RichText::new(p).color(t.text)).wrap());
        });
    }
    let ready = !f.key.trim().is_empty();
    let w = ui.available_width();
    if art::button(ui, tr("Connect"), Some(w), ready).clicked() || enter && ready {
        out.push(Intent::Agent(Act::Connect));
    }
    let text = tr("The key goes to that service and nobody else. You pay the service; NeoSet takes nothing.");
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(t.text_faint)).wrap());
}

fn step(ui: &mut Ui, n: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(20.0, 26.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 9.5, theme::fade(art::hue(0.4), 0.5));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, n.to_string(), theme::semibold(11.0), Color32::WHITE);
}

/// A field that takes the rest of the line. Returns whether Enter was pressed in it.
fn field(ui: &mut Ui, text: &mut String, hint: &str, secret: bool) -> bool {
    let edit = egui::TextEdit::singleline(text)
        .password(secret)
        .hint_text(RichText::new(hint).color(tokens().text_faint))
        .margin(egui::Margin::symmetric(8, 5));
    let r = ui.add_sized([ui.available_width(), 26.0], edit);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, hint));
    widgets::edit_menu(ui, &r, text, secret);
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

// ------------------------------------------------------------------------------------------------
// Settings

fn settings(ui: &mut Ui, st: &mut AgentState, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.spacing_mut().item_spacing.y = 6.0;
    let quiet = |ui: &mut Ui, text: &str| {
        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(t.text_dim)).wrap());
    };
    widgets::heading(ui, tr("Model"));
    egui::ComboBox::from_id_salt("agent-model").width(ui.available_width() - 8.0).selected_text(st.store.model_name()).show_ui(ui, |ui| {
        widgets::menu_room(ui);
        for o in &st.store.offers {
            let mut text = o.name.clone();
            if o.rank == Some(0) {
                text = trf("{name}  (recommended)", &[("name", &text)]);
            }
            let r = ui.selectable_label(o.id == st.store.model, text);
            let r = match cost::price_of(&o.id) {
                Some(p) => r.on_hover_text(trf(
                    "${input} per million tokens read and ${output} per million written; a token is a little less than a word",
                    &[("input", &format!("{:.2}", p.input)), ("output", &format!("{:.2}", p.output))],
                )),
                None => r,
            };
            if r.clicked() {
                out.push(Intent::Agent(Act::UseModel(o.id.clone())));
            }
        }
    });
    let (each, measured) = st.store.per_request();
    let text = if st.store.known_price().is_none() {
        tr("The price of this model is not known here, so NeoAgent reckons with a high one.").to_owned()
    } else if measured {
        trf("Your requests have cost about {cost} each this month.", &[("cost", &cost::dollars(each))])
    } else {
        trf("Three directions cost roughly {cost} with it.", &[("cost", &cost::dollars(each))])
    };
    quiet(ui, &text);

    ui.add_space(8.0);
    widgets::heading(ui, tr("Spending"));
    let month = super::store::this_month();
    let n = st.store.ledger.requests.get(&month).copied().unwrap_or(0);
    quiet(ui, &trf("About {cost} this month, for {n} requests", &[("cost", &cost::dollars(st.store.spent())), ("n", &n.to_string())]));
    let mut limited = st.store.ledger.limit.is_some();
    ui.horizontal_wrapped(|ui| {
        if widgets::switch(ui, &mut limited, tr("Monthly limit")).changed() {
            st.store.ledger.limit = limited.then_some(5.0);
            st.changed = true;
        }
        ui.label(tr("Stop at a monthly limit"));
        if let Some(l) = &mut st.store.ledger.limit {
            let drag = egui::DragValue::new(l).range(0.5..=500.0).speed(0.25).prefix("$").fixed_decimals(2);
            if ui.add(drag).changed() {
                st.changed = true;
            }
        }
    });

    ui.add_space(8.0);
    widgets::heading(ui, tr("How it behaves"));
    ui.horizontal_wrapped(|ui| {
        if widgets::switch(ui, &mut st.store.suggests, tr("Suggest things by itself")).changed() {
            st.changed = true;
        }
        ui.label(tr("Suggest things by itself"));
    });
    quiet(
        ui,
        tr("After you have changed a few things and paused, it looks at the picture and offers one idea. Each costs a small request."),
    );
    ui.horizontal_wrapped(|ui| {
        if widgets::switch(ui, &mut st.store.photos, tr("Always show it my photos")).changed() {
            st.changed = true;
        }
        ui.label(tr("Always show it my photos"));
    });
    quiet(ui, tr("Otherwise it asks once for each photo. It gets a small copy, never the file itself."));

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        widgets::heading(ui, tr("What it knows of your taste"));
        if !st.store.taste.is_empty() && widgets::pill(ui, tr("Forget All")).clicked() {
            st.store.taste.clear();
            st.changed = true;
        }
    });
    if st.store.taste.is_empty() {
        quiet(ui, tr("Nothing yet. It notes what you choose and what you take back, on this computer only."));
    }
    let mut gone = None;
    for (i, note) in st.store.taste.iter().enumerate() {
        ui.horizontal(|ui| {
            if icons::button(ui, Icon::Close, 18.0, &trf("Forget “{what}”", &[("what", note)]), Weight::Normal).clicked() {
                gone = Some(i);
            }
            ui.add(egui::Label::new(RichText::new(note).size(12.0)).wrap());
        });
    }
    if let Some(i) = gone {
        st.store.taste.remove(i);
        st.changed = true;
    }

    ui.add_space(8.0);
    widgets::heading(ui, tr("Connection"));
    let who = match st.store.provider {
        Some(Provider::Claude) => tr("Connected to Claude with your key.").to_owned(),
        Some(Provider::Gemini) => tr("Connected to Gemini with your key.").to_owned(),
        Some(Provider::Other) => trf("Connected to {url} with your key.", &[("url", &st.store.url)]),
        None => tr("A demonstration, without a service.").to_owned(),
    };
    quiet(ui, &who);
    if widgets::pill(ui, tr("Forget This Key")).on_hover_text(tr("Disconnects NeoAgent and takes the key off this computer")).clicked() {
        out.push(Intent::Agent(Act::Disconnect));
    }
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, t.separator));
    ui.label(RichText::new(tr("All of this is kept on this computer.")).font(FontId::proportional(11.0)).color(t.text_faint));
    ui.add_space(12.0);
}
