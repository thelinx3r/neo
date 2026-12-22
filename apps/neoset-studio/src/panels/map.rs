//! The map: the whole NeoDAG. Every preset, block, effect and basic tool, and what is made of
//! what, as wires or as a wall of pictures; filtered, sorted and arranged as the person likes.

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui::epaint::CubicBezierShape;
use neodag::{Category, Command, Node, NodeId, Origin};

use super::{Intent, ThumbKey, View, want_thumb};
use crate::doc::same_node;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::shelves::{self, Sort};
use crate::theme::{self, tokens};
use crate::widgets;

/// A node: its picture, and its name below.
const NODE: Vec2 = vec2(132.0, 114.0);
const PICTURE: f32 = 88.0;
const COLUMN: f32 = 172.0;
const ROW: f32 = 126.0;

/// What stands next to what.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrange {
    /// By family of effect, then by name.
    #[default]
    Kind,
    Name,
    /// What is used most comes first.
    Used,
    /// What is made of most comes first.
    Parts,
    /// Where the person put things.
    Mine,
}

impl Arrange {
    const ALL: [Arrange; 5] = [Arrange::Kind, Arrange::Name, Arrange::Used, Arrange::Parts, Arrange::Mine];

    fn label(self) -> &'static str {
        match self {
            Arrange::Kind => "By kind",
            Arrange::Name => "By name",
            Arrange::Used => "Most used first",
            Arrange::Parts => "Most complex first",
            Arrange::Mine => "My own arrangement",
        }
    }
}

/// Whose items to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Whose {
    #[default]
    All,
    BuiltIn,
    Mine,
    /// Built in, but changed by the person.
    Changed,
    Favourites,
    /// What the look being worked on is made of.
    InLook,
}

impl Whose {
    const ALL: [Whose; 6] = [Whose::All, Whose::BuiltIn, Whose::Mine, Whose::Changed, Whose::Favourites, Whose::InLook];

    fn label(self) -> &'static str {
        match self {
            Whose::All => "Everything",
            Whose::BuiltIn => "Built in",
            Whose::Mine => "Made by me",
            Whose::Changed => "Built in, changed by me",
            Whose::Favourites => "Favorites",
            Whose::InLook => "Used in my look",
        }
    }
}

#[derive(Debug)]
pub struct MapState {
    pub scene: Rect,
    pub fit: bool,
    /// Pictures on a wall instead of nodes and wires.
    pub wall: bool,
    pub query: String,
    /// The kinds shown.
    sorts: BTreeSet<Sort>,
    /// The families of effect shown (all when empty).
    families: BTreeSet<Category>,
    whose: Whose,
    pub arrange: Arrange,
    /// Only this item, what it is made of and what uses it.
    pub focus: Option<NodeId>,
    /// Since when the pointer has been on this item.
    resting: Option<(NodeId, f64)>,
    key: Option<Key>,
    at: BTreeMap<NodeId, Pos2>,
    /// The heads of the columns.
    heads: Vec<(Pos2, Sort, usize)>,
}

#[derive(Debug, PartialEq)]
struct Key {
    rev: (u64, u64),
    query: String,
    sorts: BTreeSet<Sort>,
    families: BTreeSet<Category>,
    whose: Whose,
    arrange: Arrange,
    focus: Option<NodeId>,
    stars: usize,
}

impl Default for MapState {
    fn default() -> Self {
        Self {
            scene: Rect::ZERO,
            fit: true,
            wall: false,
            query: String::new(),
            sorts: Sort::ALL.into_iter().collect(),
            families: BTreeSet::new(),
            whose: Whose::default(),
            arrange: Arrange::default(),
            focus: None,
            resting: None,
            key: None,
            at: BTreeMap::new(),
            heads: Vec::new(),
        }
    }
}

impl MapState {
    /// Whether anything is left out.
    fn is_filtered(&self) -> bool {
        self.sorts.len() < Sort::ALL.len()
            || !self.families.is_empty()
            || self.whose != Whose::All
            || self.focus.is_some()
            || !self.query.trim().is_empty()
    }

    fn show_all(&mut self) {
        *self = Self { scene: self.scene, wall: self.wall, arrange: self.arrange, ..Self::default() };
    }

    /// How many items are shown.
    pub fn count(&self) -> usize {
        self.at.len()
    }
}

/// `id`, everything it is made of, and everything that uses it.
fn lineage(view: &View<'_>, id: &str) -> BTreeSet<NodeId> {
    let lib = view.doc.library();
    let mut set = lib.descendants(id);
    set.extend(lib.ancestors(id));
    set.insert(id.to_owned());
    set
}

/// The library items the look was made from, at any depth.
fn in_look(view: &View<'_>) -> BTreeSet<NodeId> {
    let mut set = BTreeSet::new();
    for n in neodag::project::nodes(view.graph()) {
        set.extend(n.based_on.clone());
        set.extend(n.inputs().iter().map(|e| e.source.clone()).filter(|s| !neodag::project::is_project(s)));
    }
    set
}

fn chosen<'a>(st: &MapState, view: &View<'a>) -> Vec<&'a Node> {
    let q = st.query.trim().to_lowercase();
    let line = st.focus.as_ref().map(|f| lineage(view, f));
    let used = if st.whose == Whose::InLook { in_look(view) } else { BTreeSet::new() };
    let lib: &'a neodag::Graph = view.doc.library();
    lib.nodes()
        .filter(|n| line.as_ref().is_none_or(|l| l.contains(&n.id)))
        .filter(|n| st.sorts.contains(&super::sort_of(view, &n.id)))
        .filter(|n| st.families.is_empty() || view.library.category.get(&n.id).copied().flatten().is_some_and(|c| st.families.contains(&c)))
        .filter(|n| match st.whose {
            Whose::All => true,
            Whose::BuiltIn => n.is_genesis() || n.origin == Origin::Stock,
            Whose::Mine => !n.is_genesis() && n.origin != Origin::Stock,
            Whose::Changed => n.origin == Origin::Stock && super::stock().node(&n.id).is_some_and(|s| !same_node(Some(s), n)),
            Whose::Favourites => view.favourites.contains(&n.id),
            Whose::InLook => used.contains(&n.id),
        })
        .filter(|n| shelves::matches(n, &q))
        .collect()
}

fn family_rank(view: &View<'_>, id: &str) -> usize {
    view.library.category.get(id).copied().flatten().and_then(|c| Category::ALL.iter().position(|k| *k == c)).unwrap_or(99)
}

fn sorted(view: &View<'_>, arrange: Arrange, nodes: &mut [&Node]) {
    nodes.sort_by_cached_key(|n| {
        let name = n.name.to_lowercase();
        match arrange {
            Arrange::Kind | Arrange::Mine => (family_rank(view, &n.id), name),
            Arrange::Name => (0, name),
            Arrange::Used => (usize::MAX - view.library.users_of(&n.id).len(), name),
            Arrange::Parts => (usize::MAX - view.doc.library().descendants(&n.id).len(), name),
        }
    });
}

/// Basics on the left, presets on the right: every wire runs from a part to what it is part of.
fn arrange(st: &mut MapState, view: &View<'_>, aspect: f32) {
    let nodes = chosen(st, view);
    st.at.clear();
    st.heads.clear();
    // As many rows as make the map as wide, for its height, as the view it stands in.
    let counts: Vec<usize> =
        Sort::ALL.iter().map(|s| nodes.iter().filter(|n| super::sort_of(view, &n.id) == *s).count()).filter(|n| *n > 0).collect();
    let shape = |rows: usize| {
        let columns: usize = counts.iter().map(|n| n.div_ceil(rows)).sum();
        let wide = columns as f32 * COLUMN + counts.len() as f32 * 90.0;
        wide / (rows as f32 * ROW + 160.0)
    };
    let rows = (3..=60).min_by(|a, b| f32::total_cmp(&(shape(*a) / aspect).ln().abs(), &(shape(*b) / aspect).ln().abs())).unwrap_or(12);
    let mut x = 0.0;
    for sort in [Sort::Basic, Sort::Effect, Sort::Block, Sort::Preset] {
        let mut mine: Vec<&Node> = nodes.iter().copied().filter(|n| super::sort_of(view, &n.id) == sort).collect();
        if mine.is_empty() {
            continue;
        }
        sorted(view, st.arrange, &mut mine);
        st.heads.push((pos2(x, -18.0), sort, mine.len()));
        for chunk in mine.chunks(rows) {
            for (i, n) in chunk.iter().enumerate() {
                let auto = pos2(x, i as f32 * ROW);
                let at = n.ui.pos.filter(|_| st.arrange == Arrange::Mine).map_or(auto, |p| pos2(p[0], p[1]));
                st.at.insert(n.id.clone(), at);
            }
            x += COLUMN;
        }
        x += 90.0;
    }
}

pub fn show(ui: &mut Ui, st: &mut MapState, view: &View<'_>, out: &mut Vec<Intent>) {
    filters(ui, st, view);
    let key = Key {
        rev: (view.doc.library_rev(), if st.whose == Whose::InLook { view.doc.look_rev() } else { 0 }),
        query: st.query.trim().to_lowercase(),
        sorts: st.sorts.clone(),
        families: st.families.clone(),
        whose: st.whose,
        arrange: st.arrange,
        focus: st.focus.clone(),
        stars: if st.whose == Whose::Favourites { view.favourites.len() } else { 0 },
    };
    if st.key.as_ref() != Some(&key) {
        // A change to an item must not throw the view around; a change of what is shown fits it.
        st.fit |= st.key.as_ref().is_none_or(|k| Key { rev: key.rev, ..key_like(k) } != key);
        let room = ui.available_size();
        arrange(st, view, room.x / room.y.max(1.0));
        st.key = Some(key);
    }
    if st.at.is_empty() {
        widgets::empty(ui, tr("Nothing matches"), tr("Loosen the filters above, or search for something else."));
        ui.vertical_centered(|ui| {
            if widgets::pill(ui, tr("Show everything")).clicked() {
                st.show_all();
            }
        });
        return;
    }
    if st.wall { wall(ui, st, view, out) } else { wires(ui, st, view, out) }
}

fn key_like(k: &Key) -> Key {
    Key {
        rev: k.rev,
        query: k.query.clone(),
        sorts: k.sorts.clone(),
        families: k.families.clone(),
        whose: k.whose,
        arrange: k.arrange,
        focus: k.focus.clone(),
        stars: k.stars,
    }
}

fn filters(ui: &mut Ui, st: &mut MapState, view: &View<'_>) {
    let t = tokens();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
        widgets::search(ui, &mut st.query, tr("Search everything"), 170.0);
        ui.scope(|ui| {
            ui.set_max_width(150.0);
            let items = [
                (false, tr("Wires"), tr("Nodes, with a wire from each part to what it is part of")),
                (true, tr("Blocks"), tr("A wall of pictures: how everything looks on your picture")),
            ];
            widgets::segmented(ui, &items, &mut st.wall);
        });
        for s in Sort::ALL {
            let on = st.sorts.contains(&s);
            let r = widgets::chip(ui, tr(s.plural()), on, None).on_hover_text(tr(s.explain()));
            if r.clicked() {
                if on && st.sorts.len() == Sort::ALL.len() {
                    // The first click picks this kind out of all of them.
                    st.sorts = [s].into();
                } else if !on {
                    st.sorts.insert(s);
                } else {
                    st.sorts.remove(&s);
                    if st.sorts.is_empty() {
                        st.sorts = Sort::ALL.into_iter().collect();
                    }
                }
            }
        }
        ui.menu_button(
            match st.families.len() {
                0 => tr("Every family").to_owned(),
                1 => st.families.first().map(|c| tr(c.label()).to_owned()).unwrap_or_default(),
                n => trf("{n} families", &[("n", &n.to_string())]),
            },
            |ui| {
                for c in Category::ALL {
                    let mut on = st.families.contains(&c);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, theme::category_color(Some(c)));
                        if ui.checkbox(&mut on, tr(c.label())).changed() {
                            if on {
                                st.families.insert(c)
                            } else {
                                st.families.remove(&c)
                            };
                        }
                    });
                }
                if !st.families.is_empty() && ui.button(tr("Every family")).clicked() {
                    st.families.clear();
                    ui.close();
                }
            },
        )
        .response
        .on_hover_text(tr("Show only some families of effect"));
        egui::ComboBox::from_id_salt("whose").width(130.0).selected_text(tr(st.whose.label())).show_ui(ui, |ui| {
            for w in Whose::ALL {
                ui.selectable_value(&mut st.whose, w, tr(w.label()));
            }
        });
        egui::ComboBox::from_id_salt("arrange").width(130.0).selected_text(tr(st.arrange.label())).show_ui(ui, |ui| {
            for a in Arrange::ALL {
                ui.selectable_value(&mut st.arrange, a, tr(a.label()));
            }
        });
        if !st.wall && icons::button(ui, Icon::Compare, 22.0, tr("Fit the map in view"), Weight::Normal).clicked() {
            st.fit = true;
        }
        if let Some(f) = st.focus.clone() {
            let name = view.node(&f).map_or(f.as_str(), |n| tr(&n.name));
            if widgets::chip(ui, &format!("{}  ×", trf("Around {name}", &[("name", name)])), true, None).clicked() {
                st.focus = None;
            }
        }
        if st.is_filtered() && widgets::pill(ui, tr("Show everything")).clicked() {
            st.show_all();
        }
        ui.label(RichText::new(trf("{n} shown", &[("n", &st.at.len().to_string())])).size(11.0).color(t.text_faint));
    });
}

/// The big block view: everything that matches as pictures, on shelves by kind.
fn wall(ui: &mut Ui, st: &MapState, view: &View<'_>, out: &mut Vec<Intent>) {
    let mut nodes = chosen(st, view);
    sorted(view, st.arrange, &mut nodes);
    egui::ScrollArea::vertical().id_salt("wall").auto_shrink([false; 2]).show(ui, |ui| {
        for sort in Sort::ALL {
            let mine: Vec<NodeId> = nodes.iter().filter(|n| super::sort_of(view, &n.id) == sort).map(|n| n.id.clone()).collect();
            if mine.is_empty() || !widgets::section(ui, tr(sort.plural()), &mine.len().to_string(), true) {
                continue;
            }
            super::library::grid(ui, view, &mine, 128.0, out);
            ui.add_space(8.0);
        }
    });
}

fn wires(ui: &mut Ui, st: &mut MapState, view: &View<'_>, out: &mut Vec<Intent>) {
    let t = tokens();
    if std::mem::take(&mut st.fit) || st.scene.size() == Vec2::ZERO {
        let b = st.at.values().fold(Rect::NOTHING, |b, p| b.union(Rect::from_min_size(*p, NODE)));
        st.scene = Rect::from_min_max(b.min - vec2(40.0, 120.0), b.max + Vec2::splat(40.0));
    }
    // The wires of the item pointed at stand out, else those of the selected one.
    let mut hot: Option<NodeId> = None;
    let mut moved = None;
    egui::Frame::new().fill(t.canvas).show(ui, |ui| {
        let mut scene = st.scene;
        egui::Scene::new().zoom_range(0.04..=1.6).show(ui, &mut scene, |ui| {
            let clip = ui.clip_rect();
            if let Some(at) = ui.input(|i| i.pointer.hover_pos()) {
                let to = ui.ctx().layer_transform_from_global(ui.layer_id()).unwrap_or_default();
                let at = to * at;
                hot =
                    st.at.iter().find(|(_, p)| clip.contains(at) && Rect::from_min_size(**p, NODE).contains(at)).map(|(id, _)| id.clone());
            }
            // Passing over things on the way must not make the whole map blink.
            let now = ui.input(|i| i.time);
            if hot.as_ref() != st.resting.as_ref().map(|(id, _)| id) {
                st.resting = hot.clone().map(|id| (id, now));
            }
            if st.resting.as_ref().is_some_and(|(_, t)| now - t < 0.18) {
                hot = None;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
            let of = hot.as_deref().or(view.sel.item.as_deref()).filter(|id| st.at.contains_key(*id));
            let line = of.map(|id| lineage(view, id));
            edges(ui, st, view, line.as_ref());
            let zoom = ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(1.0, |x| x.scaling);
            // Titles stay readable from afar.
            let size = (15.0 / zoom / 4.0).round().clamp(5.0, 20.0) * 4.0;
            for (p, sort, n) in &st.heads {
                let r = ui.painter().text(*p, egui::Align2::LEFT_BOTTOM, tr(sort.plural()), theme::semibold(size), t.text);
                let at = r.right_bottom() + vec2(size * 0.5, -size * 0.12);
                ui.painter().text(at, egui::Align2::LEFT_BOTTOM, n.to_string(), FontId::proportional(size * 0.75), t.text_faint);
            }
            for (id, p) in &st.at {
                let r = Rect::from_min_size(*p, NODE);
                let faint = line.as_ref().is_some_and(|l| !l.contains(id));
                if let Some(d) = item(ui, view, id, r, clip.intersects(r), zoom, faint, out) {
                    moved = Some((id.clone(), *p + d));
                }
            }
        });
        st.scene = scene;
    });
    if let Some((id, p)) = moved {
        if st.arrange != Arrange::Mine {
            // From here on things stay where they are put: all of them, as they stand now.
            let cmds: Vec<Command> = st.at.iter().map(|(id, p)| Command::NodeMove { id: id.clone(), pos: [p.x, p.y] }).collect();
            out.push(Intent::Group { label: tr("Arranged the map").to_owned(), cmds, merge: None });
            st.arrange = Arrange::Mine;
            if let Some(k) = &mut st.key {
                k.arrange = Arrange::Mine;
            }
        }
        st.at.insert(id.clone(), p);
        out.push(Intent::Run { cmd: Command::NodeMove { id: id.clone(), pos: [p.x, p.y] }, merge: Some(format!("move:{id}")) });
    }
}

fn edges(ui: &Ui, st: &MapState, view: &View<'_>, line: Option<&BTreeSet<NodeId>>) {
    let clip = ui.clip_rect();
    let many = st.at.len() > 160;
    // Lines stay visible from afar: never thinner than on the screen at full size.
    let zoom = ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(1.0, |t| t.scaling).clamp(0.05, 1.0);
    for lit in [false, true] {
        for (id, p) in &st.at {
            let Some(n) = view.node(id) else { continue };
            let to = pos2(p.x, p.y + PICTURE / 2.0);
            for e in n.inputs() {
                let Some(s) = st.at.get(&e.source) else { continue };
                let on = line.is_some_and(|l| l.contains(id) && l.contains(&e.source));
                if on != lit {
                    continue;
                }
                let from = pos2(s.x + NODE.x, s.y + PICTURE / 2.0);
                if !clip.intersects(Rect::from_two_pos(from, to).expand(60.0)) {
                    continue;
                }
                let base = view.library.color(&e.source);
                let (w, k) = match (lit, line.is_some()) {
                    (true, _) => (2.4, 0.95),
                    (false, true) => (1.0, 0.06),
                    (false, false) if many => (1.0, 0.16),
                    (false, false) => (1.4, 0.45),
                };
                let d = vec2(((to.x - from.x).abs() * 0.45).max(40.0), 0.0);
                ui.painter().add(CubicBezierShape::from_points_stroke(
                    [from, from + d, to - d, to],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(w / zoom, theme::fade(base, k)),
                ));
            }
        }
    }
}

/// One node of the map; returns how far it was dragged.
fn item(ui: &mut Ui, view: &View<'_>, id: &NodeId, r: Rect, seen: bool, zoom: f32, faint: bool, out: &mut Vec<Intent>) -> Option<Vec2> {
    let t = tokens();
    let n = view.node(id)?;
    let sort = super::sort_of(view, id);
    let rid = ui.scope_id().with(("map", id));
    let resp = ui.interact(r, rid, Sense::click_and_drag());
    let name = tr(&n.name);
    let chosen = view.sel.item.as_deref() == Some(id.as_str());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, trf("On the map: {name}", &[("name", name)])));
    if seen {
        let hot = resp.hovered();
        let k = if faint { 0.22 } else { 1.0 };
        let p = ui.painter();
        let color = view.library.color(id);
        p.rect_filled(r, 9.0, theme::fade(if hot { t.hover } else { t.card }, if faint { 0.4 } else { 1.0 }));
        let pic = Rect::from_min_size(r.min, vec2(NODE.x, PICTURE)).shrink(3.0);
        // Specks are not worth rendering yet.
        let key = ThumbKey::Item(id.clone());
        let tex = if zoom > 0.1 { want_thumb(view, key, out) } else { view.thumb(&key) };
        match tex {
            Some(tex) => widgets::cover(p, tex, pic, 7, Color32::from_white_alpha((255.0 * k) as u8)),
            None => {
                p.rect_filled(pic, 7.0, theme::fade(color, 0.3 * k));
            }
        }
        p.circle_filled(pos2(r.left() + 11.0, r.bottom() - 13.0), 3.6, theme::fade(color, k));
        if zoom > 0.4 {
            let at = pos2(r.left() + 20.0, r.bottom() - 13.0);
            widgets::text_at(ui, at, name, theme::semibold(12.0), theme::fade(t.text, k), r.right() - at.x - 5.0);
        }
        let line = if chosen {
            Stroke::new(3.0, t.accent)
        } else if hot {
            Stroke::new(2.0, t.text)
        } else {
            Stroke::new(1.0, theme::fade(t.field_border, k * 0.7))
        };
        ui.painter().rect_stroke(r, 9.0, line, StrokeKind::Inside);
        if hot {
            out.push(Intent::Peek(super::Peek::Item(id.clone())));
        }
    }
    if resp.clicked() {
        out.push(Intent::Item(id.clone(), None));
    }
    if resp.double_clicked() {
        out.push(if sort == Sort::Preset { Intent::Open(id.clone()) } else { Intent::Use(id.clone()) });
    }
    resp.context_menu(|ui| super::item_menu(ui, view, id, out));
    // Held with Shift it goes along to other views, like a card of the library.
    if ui.input(|i| i.modifiers.shift) || super::is_dragging(ui) {
        super::library::drag_ghost(ui, view, &resp, id);
        return None;
    }
    let d = resp.drag_delta();
    let resp = resp.on_hover_ui(|ui| {
        ui.set_max_width(260.0);
        ui.label(RichText::new(name).font(theme::semibold(12.5)));
        if !n.description.is_empty() {
            ui.label(RichText::new(tr(&n.description)).color(t.text_dim));
        }
        let kind = tr(crate::shelves::shelf(n, view.library));
        let used = match view.library.users_of(id).len() {
            0 => tr("not part of another look").to_owned(),
            1 => tr("part of one other").to_owned(),
            n => trf("part of {n} others", &[("n", &n.to_string())]),
        };
        ui.label(RichText::new(format!("{kind} · {used}")).small().color(t.text_dim));
        ui.label(
            RichText::new(tr("Click to look inside. Double-click to use it. Drag to arrange, or with Shift into your look."))
                .small()
                .color(t.text_faint),
        );
    });
    (resp.dragged() && d != Vec2::ZERO).then_some(d)
}
