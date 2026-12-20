//! The library: every node of the NeoDAG by level, searchable, with live thumbnails.

use eframe::egui::{self, Align2, FontId, Pos2, Rect, RichText, Sense, Ui, Vec2};
use neodag::{Command, Node, NodeId, Origin};

use super::{Intent, View, node_summary};
use crate::actions::Action;
use crate::i18n::{tr, trf};
use crate::theme::{self, tokens};

/// The library's own state.
#[derive(Debug)]
pub struct LibraryState {
    pub query: String,
    /// Shows one level only (5 means 5 and up).
    pub level: Option<u32>,
    pub thumbnails: bool,
    /// Moves keyboard focus to the search field on the next frame.
    pub focus_search: bool,
    /// Scrolls the selected row into view on the next frame.
    pub reveal: bool,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self { query: String::new(), level: None, thumbnails: true, focus_search: false, reveal: false }
    }
}

const THUMB: Vec2 = Vec2::new(60.0, 40.0);

/// Whether `n` matches every word of the search.
pub fn matches(n: &Node, query: &str) -> bool {
    let hay = format!("{} {} {} {} {}", n.name, n.id, n.family, n.tags.join(" "), n.description).to_lowercase();
    query.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

pub fn show(ui: &mut Ui, st: &mut LibraryState, view: &View<'_>, out: &mut Vec<Intent>) {
    let search = ui
        .horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let level = match st.level {
                    None => tr("All levels").to_owned(),
                    Some(4) => format!("{}+", theme::level_name(4)),
                    Some(l) => theme::level_name(l),
                };
                egui::ComboBox::from_id_salt("library-level").width(104.0).selected_text(level).show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.level, None, tr("All levels"));
                    for l in 0..=4u32 {
                        let name = if l == 4 { format!("{}+", theme::level_name(4)) } else { theme::level_name(l) };
                        ui.selectable_value(&mut st.level, Some(l), name);
                    }
                });
                ui.add(
                    egui::TextEdit::singleline(&mut st.query)
                        .hint_text(format!("🔍 {}", tr("Search names, tags, families…")))
                        .desired_width(f32::INFINITY),
                )
            })
            .inner
        })
        .inner;
    if std::mem::take(&mut st.focus_search) {
        search.request_focus();
    }
    if search.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.query.clear();
    }
    if !view.marked.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(trf("{n} marked", &[("n", &view.marked.len().to_string())])).color(tokens().agent));
            if ui.small_button(tr("Blend them")).clicked() {
                out.push(Intent::Act(Action::BlendMarked));
            }
            if ui.small_button(tr("Clear")).clicked() {
                out.push(Intent::Act(Action::ClearMarks));
            }
        });
    }
    ui.add_space(2.0);

    let query = st.query.trim().to_owned();
    let mut by_level: std::collections::BTreeMap<u32, Vec<&Node>> = std::collections::BTreeMap::new();
    for n in view.graph.nodes() {
        let level = view.facts.level(&n.id);
        let wanted = match st.level {
            None => true,
            Some(4) => level >= 4,
            Some(l) => level == l,
        };
        if wanted && (query.is_empty() || matches(n, &query)) {
            by_level.entry(level).or_default().push(n);
        }
    }
    // A node made this frame is not in the facts yet: reveal it once it is.
    let pending = view.selected.is_some_and(|s| !view.facts.levels.contains_key(s));
    let reveal = !pending && std::mem::take(&mut st.reveal);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if by_level.is_empty() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(tr("No node matches")).color(tokens().text_dim)));
            return;
        }
        for (level, mut nodes) in by_level.into_iter().rev() {
            nodes.sort_by(|a, b| a.family.cmp(&b.family).then_with(|| a.name.cmp(&b.name)));
            let title = format!("{}  ·  {}", theme::level_name(level), nodes.len());
            let open = !query.is_empty() || st.level.is_some() || level >= 3 || nodes.iter().any(|n| Some(n.id.as_str()) == view.selected);
            egui::CollapsingHeader::new(RichText::new(title).strong())
                .id_salt(("library-level", level))
                .default_open(open)
                .open(if reveal && nodes.iter().any(|n| Some(n.id.as_str()) == view.selected) { Some(true) } else { None })
                .show(ui, |ui| {
                    for n in nodes {
                        row(ui, st, view, n, reveal, out);
                    }
                });
        }
    });
}

fn row(ui: &mut Ui, st: &LibraryState, view: &View<'_>, n: &Node, reveal: bool, out: &mut Vec<Intent>) {
    let h = if st.thumbnails { THUMB.y + 8.0 } else { 30.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
    // Drag a row onto the stack, the paths of the inspector, the graph or the picture.
    resp.dnd_set_drag_payload(super::DragNode(n.id.clone()));
    let selected = view.selected == Some(n.id.as_str());
    let marked = view.marked.contains(&n.id);
    let pinned = view.pinned == Some(n.id.as_str());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &n.name));
    if selected && reveal {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let color = view.facts.color(&n.id);
        let bg = if selected {
            tokens().row_selected
        } else if resp.hovered() {
            tokens().hover
        } else {
            egui::Color32::TRANSPARENT
        };
        p.rect_filled(rect, tokens().radius_sm, bg);
        p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(0.0, 4.0), Vec2::new(3.0, rect.height() - 8.0)), 1.5, color);
        let mut x = rect.min.x + 10.0;
        if st.thumbnails {
            let r = Rect::from_min_size(Pos2::new(x, rect.center().y - THUMB.y / 2.0), THUMB);
            match view.thumbs.get(&n.id) {
                Some(t) => {
                    p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
                }
                None => {
                    p.rect_filled(r, 3.0, theme::fade(color, 0.12));
                }
            }
            p.rect_stroke(r, 3.0, egui::Stroke::new(1.0, tokens().field_border), egui::StrokeKind::Inside);
            x = r.max.x + 8.0;
            out.push(Intent::WantThumb(n.id.clone()));
        }
        let name_pos = if st.thumbnails { Pos2::new(x, rect.center().y - 8.0) } else { Pos2::new(x, rect.center().y) };
        let right = rect.max.x - 6.0;
        let name_font = FontId::proportional(13.5);
        let name = p.layout(n.name.clone(), name_font, tokens().text, (right - x - 40.0).max(20.0));
        p.galley(Pos2::new(name_pos.x, name_pos.y - name.size().y / 2.0), name, tokens().text);
        if st.thumbnails {
            let summary = node_summary(view, &n.id);
            p.text(Pos2::new(x, rect.center().y + 9.0), Align2::LEFT_CENTER, summary, FontId::proportional(11.0), tokens().text_dim);
        }
        let mut bx = right;
        let mut mark = |text: &str, c: egui::Color32| {
            let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(10.5), c);
            let w = g.size().x + 8.0;
            let r = Rect::from_min_size(Pos2::new(bx - w, rect.min.y + 5.0), Vec2::new(w, 15.0));
            p.rect_filled(r, 4.0, theme::fade(c, 0.16));
            p.galley(r.center() - g.size() / 2.0, g, c);
            bx -= w + 4.0;
        };
        match n.origin {
            Origin::Agent => mark(tr("NeoAgent"), tokens().agent),
            Origin::User => mark(tr("Yours"), tokens().ok),
            Origin::Stock if super::edited_stock(n).is_some() => mark(tr("Edited"), tokens().warning),
            Origin::Genesis | Origin::Stock => {}
        }
        if pinned {
            mark(tr("Pinned"), tokens().accent);
        }
        if marked {
            mark("✔", tokens().agent);
        }
    }
    if resp.clicked() {
        if ui.input(|i| i.modifiers.command) {
            out.push(Intent::Mark(n.id.clone()));
        } else {
            out.push(Intent::Select(n.id.clone()));
        }
    }
    if resp.double_clicked() {
        out.push(Intent::Pin(Some(n.id.clone())));
    }
    let hint = tr("Drag onto the stack, the paths or the graph to use it; onto the picture to preview it");
    let tip = if n.description.is_empty() { format!("{}\n{hint}", n.name) } else { format!("{}\n{}\n{hint}", n.name, n.description) };
    let resp = resp.on_hover_text(tip);
    resp.context_menu(|ui| node_menu(ui, view, &n.id, out));
}

/// The menu of a node, shared by the library, the graph and the stack.
pub fn node_menu(ui: &mut Ui, view: &View<'_>, id: &NodeId, out: &mut Vec<Intent>) {
    let Some(n) = view.graph.node(id) else { return };
    ui.label(RichText::new(&n.name).strong());
    if ui.button(tr("Select")).clicked() {
        out.push(Intent::Select(id.clone()));
        ui.close();
    }
    if ui.button(tr("Preview this while editing others")).clicked() {
        out.push(Intent::Pin(Some(id.clone())));
        ui.close();
    }
    let mark = if view.marked.contains(id) { tr("Unmark") } else { tr("Mark for blending") };
    if ui.button(mark).clicked() {
        out.push(Intent::Mark(id.clone()));
        ui.close();
    }
    if let Some(sel) = view.selected.filter(|s| *s != id.as_str()).and_then(|s| view.graph.node(s)) {
        let usable = !sel.is_genesis() && !view.graph.depends_on(id, &sel.id);
        let label = trf("Use in {name}", &[("name", &sel.name)]);
        if ui
            .add_enabled(usable, egui::Button::new(label))
            .on_disabled_hover_text(tr("It would make a loop, or the selected node is a genesis node"))
            .clicked()
        {
            out.push(Intent::Run {
                cmd: Command::PathConnect {
                    parent: sel.id.clone(),
                    source: id.clone(),
                    index: None,
                    values: Default::default(),
                    opacity: None,
                    blend: None,
                },
                merge: None,
            });
            ui.close();
        }
    }
    ui.separator();
    if ui.button(tr("Duplicate")).clicked() {
        out.push(Intent::Group {
            label: format!("{} {}", tr("Duplicate"), n.name),
            cmds: vec![Command::NodeDuplicate { id: id.clone(), new_id: None }],
        });
        ui.close();
    }
    if let Some(stock) = super::edited_stock(n)
        && ui.button(format!("↺ {}", tr("Revert to Stock"))).clicked()
    {
        out.push(super::revert_to_stock(stock));
        ui.close();
    }
    if !n.is_genesis() && ui.button(tr("Delete")).clicked() {
        out.push(Intent::Run { cmd: Command::NodeDelete { id: id.clone() }, merge: None });
        ui.close();
    }
}
