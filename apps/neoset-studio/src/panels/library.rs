//! The library: every preset, block, effect and basic tool, on shelves, shown on the person's own
//! picture. Pointing at one tries it on; clicking a preset opens it; anything can be dragged.

use std::collections::BTreeMap;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use neodag::{Node, NodeId, Origin};

use super::face::Face;
use super::{Dragged, Intent, Peek, ThumbKey, View, want_thumb};
use crate::doc::same_node;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::shelves::{self, Sort};
use crate::theme::{self, tokens};
use crate::widgets;

/// How the cards are ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Shelves,
    Name,
    /// What other things are made of most often comes first.
    Used,
}

impl Order {
    const ALL: [Order; 3] = [Order::Shelves, Order::Name, Order::Used];

    fn label(self) -> &'static str {
        match self {
            Order::Shelves => "By kind",
            Order::Name => "By name",
            Order::Used => "Most used first",
        }
    }
}

#[derive(Debug, Default)]
pub struct LibraryState {
    pub sort: Sort,
    pub query: String,
    pub focus_search: bool,
    order: Order,
    /// Only what is marked with a star.
    starred: bool,
    cache: Cache,
}

/// The cards to show, kept until something they depend on changes.
#[derive(Debug, Default)]
struct Cache {
    key: Option<(u64, Sort, String, Order, Option<usize>)>,
    shelves: Vec<(String, Vec<NodeId>)>,
    /// How many a search finds among the other kinds.
    elsewhere: Vec<(Sort, usize)>,
}

/// Library items of a kind that match, on their shelves.
pub fn shelve(view: &View<'_>, sort: Option<Sort>, query: &str, order: Order, starred: bool) -> Vec<(String, Vec<NodeId>)> {
    let q = query.trim().to_lowercase();
    let mut groups: BTreeMap<(usize, String), Vec<&Node>> = BTreeMap::new();
    for n in view.doc.library().nodes() {
        // Parts belong to their preset and are shown inside it.
        if n.part_of.is_some()
            || sort.is_some_and(|s| super::sort_of(view, &n.id) != s)
            || (starred && !view.favourites.contains(&n.id))
            || !shelves::matches(n, &q)
        {
            continue;
        }
        let shelf = match order {
            Order::Shelves => shelves::shelf(n, view.library),
            _ => "",
        };
        groups.entry((shelves::shelf_order(shelf), shelf.to_owned())).or_default().push(n);
    }
    groups
        .into_iter()
        .map(|((_, name), mut nodes)| {
            nodes.sort_by_cached_key(|n| {
                let used = if order == Order::Used { view.library.users_of(&n.id).len() } else { 0 };
                // A search puts names that start with it first.
                let hit = if q.is_empty() { 0 } else { n.name.to_lowercase().find(&q).unwrap_or(99) };
                (std::cmp::Reverse(used), hit, n.name.to_lowercase())
            });
            (name, nodes.into_iter().map(|n| n.id.clone()).collect())
        })
        .collect()
}

pub fn show(ui: &mut Ui, st: &mut LibraryState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    let items = Sort::ALL.map(|s| (s, tr(s.plural()), tr(s.explain())));
    widgets::segmented(ui, &items, &mut st.sort);
    ui.add_space(2.0);
    ui.add(egui::Label::new(RichText::new(tr(st.sort.explain())).size(11.0).color(t.text_dim)).wrap());
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let r = widgets::search(ui, &mut st.query, tr("Search"), (ui.available_width() - 58.0).max(60.0));
        if std::mem::take(&mut st.focus_search) {
            r.request_focus();
        }
        let star = if st.starred { Icon::StarFull } else { Icon::Star };
        let weight = if st.starred { Weight::On } else { Weight::Normal };
        if icons::button(ui, star, 24.0, tr("Only favorites"), weight).clicked() {
            st.starred = !st.starred;
        }
        let sort = icons::button(
            ui,
            Icon::Filter,
            24.0,
            tr("Sort the library"),
            if st.order == Order::Shelves { Weight::Normal } else { Weight::On },
        );
        egui::Popup::menu(&sort).show(|ui| {
            widgets::menu_room(ui);
            for o in Order::ALL {
                if ui.selectable_label(st.order == o, tr(o.label())).clicked() {
                    st.order = o;
                    ui.close();
                }
            }
        });
    });
    ui.add_space(4.0);
    let key = (view.doc.library_rev(), st.sort, st.query.clone(), st.order, st.starred.then_some(view.favourites.len()));
    if st.cache.key.as_ref() != Some(&key) {
        st.cache.shelves = shelve(view, Some(st.sort), &st.query, st.order, st.starred);
        let count = |s| shelve(view, Some(s), &st.query, Order::Name, st.starred).iter().map(|(_, v)| v.len()).sum();
        let others = Sort::ALL.into_iter().filter(|s| *s != st.sort && !st.query.trim().is_empty());
        st.cache.elsewhere = others.map(|s| (s, count(s))).filter(|(_, n)| *n > 0).collect();
        st.cache.key = Some(key);
    }
    if st.cache.shelves.is_empty() {
        nothing_found(ui, st);
        return;
    }
    if !st.cache.elsewhere.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new(tr("Also")).size(11.0).color(t.text_dim));
            elsewhere(ui, st);
        });
        ui.add_space(4.0);
    }
    let shelves = &st.cache.shelves;
    let searching = !st.query.trim().is_empty() || st.starred;
    egui::ScrollArea::vertical().id_salt(("library", st.sort.label())).auto_shrink([false; 2]).show(ui, |ui| {
        for (name, ids) in shelves {
            // Found things show whatever was closed.
            let open = name.is_empty()
                || searching && {
                    widgets::heading(ui, tr(name));
                    true
                }
                || !searching && widgets::section(ui, tr(name), &ids.len().to_string(), true);
            if open {
                grid(ui, view, ids, 104.0, out);
                ui.add_space(6.0);
            }
        }
    });
}

fn nothing_found(ui: &mut Ui, st: &mut LibraryState) {
    let title = if st.starred { tr("No favorites here yet") } else { tr("Nothing by that name") };
    let text = if !st.cache.elsewhere.is_empty() {
        tr("There is among the others:")
    } else if st.starred {
        tr("Mark presets with the star and they gather here.")
    } else {
        tr("Try another word: a mood, a color, a material.")
    };
    widgets::empty(ui, title, text);
    ui.vertical_centered(|ui| elsewhere(ui, st));
}

/// What a search finds among the other kinds, each a button that goes there.
fn elsewhere(ui: &mut Ui, st: &mut LibraryState) {
    for (s, n) in &st.cache.elsewhere {
        let text = trf("{n} in {tab}", &[("n", &n.to_string()), ("tab", tr(s.plural()))]);
        if widgets::pill(ui, text).clicked() {
            st.sort = *s;
        }
    }
}

/// Cards in as many columns as fit, each at least `min` wide.
pub fn grid(ui: &mut Ui, view: &View<'_>, ids: &[NodeId], min: f32, out: &mut Vec<Intent>) {
    let gap = 8.0;
    let width = ui.available_width();
    let columns = (((width + gap) / (min + gap)).floor() as usize).max(1);
    let w = (width - gap * (columns - 1) as f32) / columns as f32;
    // Signs need less room than pictures.
    let high = w * if ids.iter().all(|id| super::sort_of(view, id) >= Sort::Effect) { 0.46 } else { 0.7 };
    let size = vec2(w, high + words(ids, view));
    let rows = ids.len().div_ceil(columns);
    let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (size.y + gap)), Sense::hover());
    let clip = ui.clip_rect();
    for (i, id) in ids.iter().enumerate() {
        let at = area.min + vec2((i % columns) as f32 * (w + gap), (i / columns) as f32 * (size.y + gap));
        let r = Rect::from_min_size(at, size);
        // Cards out of sight still take part in the keyboard order and in tests; they just are
        // not drawn or rendered.
        card(ui, view, id, r, high, clip.intersects(r), out);
    }
}

/// Room under the pictures: one line for names, two where there is more to say.
fn words(ids: &[NodeId], view: &View<'_>) -> f32 {
    if ids.iter().all(|id| more(view, id).is_empty()) { 20.0 } else { 32.0 }
}

/// What a card says under the name: whose it is, when not built in.
fn more(view: &View<'_>, id: &str) -> String {
    let Some(n) = view.node(id).filter(|n| !n.is_genesis()) else { return String::new() };
    if n.origin != Origin::Stock {
        super::origin_line(view, n).unwrap_or_else(|| tr("made by you").to_owned())
    } else if super::stock().node(id).is_some_and(|s| same_node(Some(s), n)) {
        String::new()
    } else {
        tr("changed by you").to_owned()
    }
}

/// One library item: its sign, or how it looks on the picture (`high`), and its name.
fn card(ui: &mut Ui, view: &View<'_>, id: &NodeId, rect: Rect, high: f32, seen: bool, out: &mut Vec<Intent>) -> Option<Response> {
    let t = tokens();
    let n = view.node(id)?;
    let sort = super::sort_of(view, id);
    let rid = ui.scope_id().with(("card", id));
    let resp = ui.interact(rect, rid, Sense::click_and_drag());
    let chosen = view.sel.item.as_deref() == Some(id.as_str());
    let name = tr(&n.name);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
    if seen {
        let pic = Rect::from_min_size(rect.min, vec2(rect.width(), high));
        Face::item(view, id).paint(ui, view, pic, 6, 0.0, out);
        // The preset the look came from.
        let open = view.doc.preset().or_else(|| view.doc.origin()).is_some_and(|o| o.id == *id);
        let hot = ui.rect_contains_pointer(rect);
        let line = if chosen || open {
            Stroke::new(2.0, t.accent)
        } else if hot {
            Stroke::new(1.5, theme::fade(Color32::WHITE, 0.7))
        } else {
            Stroke::new(1.0, theme::fade(Color32::WHITE, 0.08))
        };
        ui.painter().rect_stroke(pic, CornerRadius::same(6), line, StrokeKind::Inside);
        let sub = more(view, id);
        let y = pic.bottom() + 10.0;
        let ink = if hot || open { t.text } else { theme::fade(t.text, 0.92) };
        let x = rect.left() + 1.0;
        widgets::text_at(ui, pos2(x, y), name, theme::semibold(11.5), ink, rect.right() - x);
        if !sub.is_empty() {
            widgets::text_at(ui, pos2(rect.left() + 1.0, y + 13.0), &sub, FontId::proportional(10.0), t.text_faint, rect.width());
        }
        let starred = view.favourites.contains(id);
        if hot || starred {
            let r = Rect::from_min_size(pos2(pic.right() - 24.0, pic.top() + 3.0), Vec2::splat(21.0));
            if hot {
                ui.painter().circle_filled(r.center(), 11.0, theme::fade(Color32::BLACK, 0.55));
            }
            let (icon, tip) = if starred { (Icon::StarFull, tr("Remove from favorites")) } else { (Icon::Star, tr("Add to favorites")) };
            if icons::button_at(ui, rid.with("star"), icon, r, &format!("{tip}: {name}"), if starred { Weight::On } else { Weight::Normal })
                .clicked()
            {
                out.push(Intent::Favourite(id.clone()));
            }
        }
        // A preset takes the place of the look, everything else joins it: that is what pointing shows.
        let mut joins = sort != Sort::Preset;
        if hot && !super::is_dragging(ui) {
            let r = Rect::from_min_size(pos2(pic.right() - 24.0, pic.bottom() - 24.0), Vec2::splat(21.0));
            joins |= ui.rect_contains_pointer(r);
            ui.painter().circle_filled(r.center(), 11.0, theme::fade(Color32::BLACK, 0.55));
            if icons::button_at(ui, rid.with("add"), Icon::Plus, r, &trf("Add {name} to your look", &[("name", name)]), Weight::Normal)
                .clicked()
            {
                out.push(Intent::Use(id.clone()));
            }
        }
        if open {
            let c = pos2(pic.left() + 13.0, pic.top() + 13.0);
            ui.painter().circle_filled(c, 9.0, t.accent);
            icons::paint(ui.painter(), Icon::Check, Rect::from_center_size(c, Vec2::splat(12.0)), Color32::WHITE);
        }
        if hot && !super::is_dragging(ui) {
            out.push(Intent::Peek(if joins && !view.doc.is_blank() { Peek::Adding(id.clone()) } else { Peek::Item(id.clone()) }));
        }
    }
    interact(ui, view, id, &resp, sort, out);
    drag_ghost(ui, view, &resp, id);
    Some(resp)
}

/// Click, drag, right-click and the tooltip of a library item.
pub fn interact(ui: &Ui, view: &View<'_>, id: &NodeId, resp: &Response, sort: Sort, out: &mut Vec<Intent>) {
    if resp.clicked() {
        if ui.input(|i| i.modifiers.command) {
            out.push(Intent::Item(id.clone(), None));
        } else {
            out.push(if sort == Sort::Preset { Intent::Open(id.clone()) } else { Intent::Use(id.clone()) });
        }
    }
    resp.context_menu(|ui| super::item_menu(ui, view, id, out));
    if let Some(n) = view.node(id)
        && !resp.dragged()
    {
        resp.clone().on_hover_ui(|ui| {
            ui.set_max_width(236.0);
            if Face::item(view, id).picture.is_none() {
                // The card has the sign: here is what it does.
                let (r, _) = ui.allocate_exact_size(vec2(236.0, 150.0), Sense::hover());
                widgets::thumb(ui, want_thumb(view, ThumbKey::Item(id.clone()), out), r, 5, false);
            }
            ui.label(RichText::new(tr(&n.name)).font(theme::semibold(12.5)));
            if !n.description.is_empty() {
                ui.label(RichText::new(tr(&n.description)).color(tokens().text_dim));
            }
            let what = match sort {
                Sort::Preset => tr("Click to put it on your picture. Drag it to use it as a part of your look."),
                _ => tr("Click to add it to your look, or drag it where you want it."),
            };
            ui.label(RichText::new(what).small().color(tokens().text_faint));
        });
    }
}

/// While a library item is dragged, what stands for it follows the pointer.
pub fn drag_ghost(ui: &Ui, view: &View<'_>, resp: &Response, id: &NodeId) {
    resp.dnd_set_drag_payload(Dragged::Item(id.clone()));
    if resp.dragged()
        && let Some(n) = view.node(id)
    {
        ghost(ui, view, &Face::item(view, id), tr(&n.name));
    }
}

/// A small picture or sign with a name under the pointer.
pub fn ghost(ui: &Ui, view: &View<'_>, face: &Face, name: &str) {
    let Some(at) = ui.ctx().pointer_latest_pos() else { return };
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag-ghost")));
    let r = Rect::from_min_size(at + vec2(14.0, 10.0), vec2(92.0, 62.0));
    p.rect_filled(r.expand(1.5), 7.0, tokens().accent);
    match face.picture.as_ref().and_then(|key| view.thumb(key)) {
        Some(tex) => widgets::cover(&p, tex, r, 6, Color32::WHITE),
        None => crate::glyphs::tile(&p, &face.sign, r, CornerRadius::same(6), tokens().canvas, 0.0),
    }
    widgets::caption(&p, pos2(r.left() + 4.0, r.bottom() + 6.0), Align2::LEFT_TOP, name);
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
}
