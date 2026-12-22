//! The map: everything there is, and what is made of what.
//!
//! It starts with a few dozen named groups in four columns, presets on the left and the basics
//! they come down to on the right ([`groups`]). A click opens a group; a click on anything in it
//! puts all the rest away and shows, step by step, what it is made of and where it is used
//! ([`parts`]). For those who want it, the whole library is there at once on a canvas that can
//! be arranged ([`canvas`]), or as pictures. Filters, search and order work the same in all.

mod canvas;
mod groups;
mod parts;

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, Pos2, Rect, Response, RichText, Sense, Ui, Vec2, vec2};
use neodag::{Category, Node, NodeId, Origin};

use super::face::Face;
use super::{Intent, Peek, ThumbKey, View, want_thumb};
use crate::doc::same_node;
use crate::glyphs::{self, Sign};
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon, Weight};
use crate::shelves::{self, Sort};
use crate::theme::{self, tokens};
use crate::widgets;

/// More lines than this between things at once are a tangle.
const MANY: usize = 32;

/// How everything is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// Named groups that open on click.
    #[default]
    Groups,
    /// Every single item on one canvas.
    All,
    /// How everything looks on the person's picture.
    Pictures,
}

/// What comes first within a group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Name,
    /// What is used most.
    Used,
    /// What is made of most.
    Parts,
    /// Where the person put things (on the canvas).
    Mine,
}

impl Order {
    const ALL: [Order; 4] = [Order::Name, Order::Used, Order::Parts, Order::Mine];

    fn label(self) -> &'static str {
        match self {
            Order::Name => "By name",
            Order::Used => "Most used first",
            Order::Parts => "Most complex first",
            Order::Mine => "My own arrangement",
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

/// Things of one kind that belong together.
#[derive(Debug)]
struct Group {
    sort: Sort,
    name: String,
    sign: Sign,
    ids: Vec<NodeId>,
}

/// Which group an item is in: its number, and its own number there.
type Seat = (usize, usize);

#[derive(Debug)]
pub struct MapState {
    pub shape: Shape,
    pub query: String,
    /// The kinds shown.
    sorts: BTreeSet<Sort>,
    /// The families of effect shown (all when empty).
    families: BTreeSet<Category>,
    whose: Whose,
    order: Order,
    /// The item shown with what it is made of, instead of everything.
    focus: Option<NodeId>,
    /// The items looked at before it, to go back to.
    trail: Vec<NodeId>,
    /// When the focus last changed.
    since: f64,
    /// The groups that are open.
    open: BTreeSet<(Sort, String)>,
    /// The one that was just opened, to bring into view.
    reveal: Option<(Sort, String)>,
    key: Option<Key>,
    groups: Vec<Group>,
    seats: BTreeMap<NodeId, Seat>,
    /// What the pointer rests on, and since when.
    resting: Option<(NodeId, f64)>,
    lit: Option<Lit>,
    /// The canvas: what part of it is in view, whether to show all of it, and where things are.
    scene: Rect,
    pub fit: bool,
    at: BTreeMap<NodeId, Pos2>,
}

/// What the groups depend on.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    rev: (u64, u64),
    query: String,
    sorts: BTreeSet<Sort>,
    families: BTreeSet<Category>,
    whose: Whose,
    order: Order,
    stars: usize,
}

/// The item pointed at, with everything it is made of and everything that uses it.
#[derive(Debug)]
struct Lit {
    of: NodeId,
    rev: u64,
    all: BTreeSet<NodeId>,
    /// Every step on the way: what is made, and what it is made of.
    wires: Vec<(NodeId, NodeId)>,
}

impl Default for MapState {
    fn default() -> Self {
        Self {
            shape: Shape::default(),
            query: String::new(),
            sorts: Sort::ALL.into_iter().collect(),
            families: BTreeSet::new(),
            whose: Whose::default(),
            order: Order::default(),
            focus: None,
            trail: Vec::new(),
            since: 0.0,
            open: BTreeSet::new(),
            reveal: None,
            key: None,
            groups: Vec::new(),
            seats: BTreeMap::new(),
            resting: None,
            lit: None,
            scene: Rect::ZERO,
            fit: true,
            at: BTreeMap::new(),
        }
    }
}

impl MapState {
    /// A map that shows what `id` is made of.
    pub fn around(id: NodeId) -> Self {
        Self { focus: Some(id), ..Self::default() }
    }

    /// The item whose parts are shown, if any.
    pub fn focus(&self) -> Option<&str> {
        self.focus.as_deref()
    }

    /// How many items are shown.
    pub fn count(&self) -> usize {
        self.seats.len()
    }

    /// The names of the groups shown, and how many items each has.
    pub fn groups(&self) -> impl Iterator<Item = (Sort, &str, usize)> {
        self.groups.iter().map(|g| (g.sort, g.name.as_str(), g.ids.len()))
    }

    /// Shows what `id` is made of; [`Self::back`] returns to what was there before.
    fn go(&mut self, id: NodeId, now: f64) {
        if self.focus.as_ref() != Some(&id) {
            self.trail.extend(self.focus.replace(id));
            self.since = now;
            self.resting = None;
            self.lit = None;
        }
    }

    /// One step back: to the item looked at before, or to the whole map. False when it was there
    /// already.
    pub fn back(&mut self) -> bool {
        let was = self.focus.take();
        self.focus = self.trail.pop();
        self.resting = None;
        self.lit = None;
        was.is_some()
    }

    /// Whether anything is left out.
    fn is_filtered(&self) -> bool {
        self.sorts.len() < Sort::ALL.len() || !self.families.is_empty() || self.whose != Whose::All || !self.query.trim().is_empty()
    }

    fn show_all(&mut self) {
        *self = Self { scene: self.scene, shape: self.shape, order: self.order, ..Self::default() };
    }

    /// Notes what the pointer is on, and works out what goes with it once it has rested there:
    /// passing over things on the way must not make the whole map blink.
    fn rest(&mut self, ui: &Ui, view: &View<'_>, on: Option<NodeId>) {
        let now = ui.input(|i| i.time);
        if on.as_ref() != self.resting.as_ref().map(|(id, _)| id) {
            self.resting = on.map(|id| (id, now));
        }
        let Some((id, since)) = &self.resting else {
            self.lit = None;
            return;
        };
        if now - since < 0.18 {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            return;
        }
        let rev = view.doc.library_rev();
        if self.lit.as_ref().is_none_or(|l| l.of != *id || l.rev != rev) {
            self.lit = Some(Lit::of(view, id, rev));
        }
    }
}

impl Lit {
    fn of(view: &View<'_>, id: &NodeId, rev: u64) -> Self {
        let lib = view.doc.library();
        let steps = |set: &BTreeSet<NodeId>| -> Vec<(NodeId, NodeId)> {
            let nodes = set.iter().filter_map(|id| lib.node(id));
            nodes.flat_map(|n| n.inputs().iter().filter(|e| set.contains(&e.source)).map(|e| (n.id.clone(), e.source.clone()))).collect()
        };
        let mut down = lib.descendants(id);
        let mut up = lib.ancestors(id);
        down.insert(id.clone());
        up.insert(id.clone());
        let mut wires = steps(&down);
        wires.extend(steps(&up));
        up.extend(down);
        Self { of: id.clone(), rev, all: up, wires }
    }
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

/// What passes the filters.
fn chosen<'a>(st: &MapState, view: &View<'a>) -> Vec<&'a Node> {
    let q = st.query.trim().to_lowercase();
    let used = if st.whose == Whose::InLook { in_look(view) } else { BTreeSet::new() };
    let lib: &'a neodag::Graph = view.doc.library();
    lib.nodes()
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

/// Puts what passes the filters into its groups, presets first.
fn gather(st: &mut MapState, view: &View<'_>) {
    let mut found: BTreeMap<(Sort, usize, &str), Vec<&Node>> = BTreeMap::new();
    for n in chosen(st, view) {
        let shelf = shelves::shelf(n, view.library);
        found.entry((super::sort_of(view, &n.id), shelves::shelf_order(shelf), shelf)).or_default().push(n);
    }
    st.groups.clear();
    st.seats.clear();
    for ((sort, _, name), mut nodes) in found {
        nodes.sort_by_cached_key(|n| {
            let first = match st.order {
                Order::Name | Order::Mine => 0,
                Order::Used => usize::MAX - view.library.users_of(&n.id).len(),
                Order::Parts => usize::MAX - view.doc.library().descendants(&n.id).len(),
            };
            (first, n.name.to_lowercase())
        });
        let family = Category::ALL.into_iter().find(|c| c.label() == name);
        let sign = if sort == Sort::Preset || family.is_none() { glyphs::of_genre(name) } else { glyphs::of_family(family) };
        for (i, n) in nodes.iter().enumerate() {
            st.seats.insert(n.id.clone(), (st.groups.len(), i));
        }
        st.groups.push(Group { sort, name: name.to_owned(), sign, ids: nodes.into_iter().map(|n| n.id.clone()).collect() });
    }
}

pub fn show(ui: &mut Ui, st: &mut MapState, view: &View<'_>, out: &mut Vec<Intent>) {
    if st.focus.as_ref().is_some_and(|f| view.node(f).is_none()) {
        // It was deleted.
        st.back();
    }
    if let Some(id) = st.focus.clone() {
        parts::show(ui, st, view, &id, out);
        return;
    }
    if st.shape != Shape::All && st.order == Order::Mine {
        st.order = Order::Name;
    }
    filters(ui, st);
    let key = Key {
        rev: (view.doc.library_rev(), if st.whose == Whose::InLook { view.doc.look_rev() } else { 0 }),
        query: st.query.trim().to_lowercase(),
        sorts: st.sorts.clone(),
        families: st.families.clone(),
        whose: st.whose,
        order: st.order,
        stars: if st.whose == Whose::Favourites { view.favourites.len() } else { 0 },
    };
    if st.key.as_ref() != Some(&key) {
        gather(st, view);
        // A change to an item must not throw the view around; a change of what is shown fits it.
        let other = |k: &Key| Key { rev: key.rev, ..k.clone() } != key;
        let anew = st.key.as_ref().is_none_or(other);
        st.fit |= anew;
        if anew && st.is_filtered() {
            // What was looked for shows at once, unless it is still a lot.
            let few = st.count() <= 160;
            st.open = st.groups.iter().filter(|_| few).map(|g| (g.sort, g.name.clone())).collect();
        } else if anew && st.key.as_ref().is_some_and(|k| Key { order: key.order, rev: key.rev, ..k.clone() } != key) {
            st.open.clear();
        }
        canvas::arrange(st, view, ui.available_size());
        st.key = Some(key);
    }
    if st.groups.is_empty() {
        widgets::empty(ui, tr("Nothing matches"), tr("Loosen the filters above, or search for something else."));
        ui.vertical_centered(|ui| {
            if widgets::pill(ui, tr("Show everything")).clicked() {
                st.show_all();
            }
        });
        return;
    }
    ui.add_space(4.0);
    match st.shape {
        Shape::Groups => groups::show(ui, st, view, out),
        Shape::All => canvas::show(ui, st, view, out),
        Shape::Pictures => pictures(ui, st, view, out),
    }
}

fn filters(ui: &mut Ui, st: &mut MapState) {
    let t = tokens();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
        let wide = ui.available_width().min(190.0);
        widgets::search(ui, &mut st.query, tr("Search everything"), wide);
        if ui.available_size_before_wrap().x < 216.0 {
            ui.end_row();
        }
        ui.scope(|ui| {
            ui.set_max_width(ui.available_size_before_wrap().x.min(230.0));
            let items = [
                (Shape::Groups, tr("Groups"), tr("Everything in named groups: click one to open it")),
                (Shape::All, tr("All at once"), tr("Every single item on one canvas, to zoom into and arrange your own way")),
                (Shape::Pictures, tr("Pictures"), tr("How everything looks on your picture")),
            ];
            if widgets::segmented(ui, &items, &mut st.shape) {
                st.fit = true;
            }
        });
        let on = st.sorts.len() < Sort::ALL.len() || !st.families.is_empty() || st.whose != Whose::All;
        let filter = icons::worded(ui, Icon::Filter, tr("Filter"), tr("Show only some kinds, families, or your own"), on);
        egui::Popup::menu(&filter).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| filter_menu(ui, st));
        egui::ComboBox::from_id_salt("order").width(132.0).selected_text(tr(st.order.label())).show_ui(ui, |ui| {
            widgets::menu_room(ui);
            for o in Order::ALL.into_iter().filter(|o| *o != Order::Mine || st.shape == Shape::All) {
                ui.selectable_value(&mut st.order, o, tr(o.label()));
            }
        });
        if st.shape == Shape::All && icons::button(ui, Icon::Compare, 22.0, tr("Fit the map in view"), Weight::Normal).clicked() {
            st.fit = true;
        }
        if st.sorts.len() < Sort::ALL.len() {
            for s in st.sorts.clone() {
                if st.sorts.len() < Sort::ALL.len() && widgets::chip(ui, &format!("{}  ×", tr(s.plural())), true, None).clicked() {
                    st.sorts.remove(&s);
                    if st.sorts.is_empty() {
                        st.sorts = Sort::ALL.into_iter().collect();
                    }
                }
            }
        }
        for c in st.families.clone() {
            if widgets::chip(ui, &format!("{}  ×", tr(c.label())), true, Some(theme::category_color(Some(c)))).clicked() {
                st.families.remove(&c);
            }
        }
        if st.whose != Whose::All && widgets::chip(ui, &format!("{}  ×", tr(st.whose.label())), true, None).clicked() {
            st.whose = Whose::All;
        }
        if st.is_filtered() {
            if widgets::pill(ui, tr("Show everything")).clicked() {
                st.show_all();
            }
            if st.key.is_some() {
                ui.label(RichText::new(trf("{n} found", &[("n", &st.count().to_string())])).size(11.0).color(t.text_dim));
            }
        }
    });
}

fn filter_menu(ui: &mut Ui, st: &mut MapState) {
    ui.set_min_width(330.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(150.0);
            widgets::heading(ui, tr("Kinds"));
            for s in Sort::ALL {
                let mut on = st.sorts.contains(&s);
                if ui.checkbox(&mut on, tr(s.plural())).on_hover_text(tr(s.explain())).changed() {
                    if on {
                        st.sorts.insert(s);
                    } else {
                        st.sorts.remove(&s);
                    }
                    if st.sorts.is_empty() {
                        st.sorts = Sort::ALL.into_iter().collect();
                    }
                }
            }
            ui.add_space(6.0);
            widgets::heading(ui, tr("Whose"));
            for w in Whose::ALL {
                ui.radio_value(&mut st.whose, w, tr(w.label()));
            }
        });
        ui.vertical(|ui| {
            widgets::heading(ui, tr("What they change"));
            for c in Category::ALL {
                let mut on = st.families.contains(&c);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    glyphs::tile(ui.painter(), &glyphs::of_family(Some(c)), r, egui::CornerRadius::same(4), tokens().chrome, 0.0);
                    if ui.checkbox(&mut on, tr(c.label())).changed() {
                        if on {
                            st.families.insert(c);
                        } else {
                            st.families.remove(&c);
                        }
                    }
                });
            }
        });
    });
}

/// Everything as pictures, on shelves by kind.
fn pictures(ui: &mut Ui, st: &mut MapState, view: &View<'_>, out: &mut Vec<Intent>) {
    let mut go = None;
    egui::ScrollArea::vertical().id_salt("pictures").auto_shrink([false; 2]).show(ui, |ui| {
        for sort in Sort::ALL {
            let mine: Vec<&NodeId> = st.groups.iter().filter(|g| g.sort == sort).flat_map(|g| &g.ids).collect();
            if mine.is_empty() || !widgets::section(ui, tr(sort.plural()), &mine.len().to_string(), true) {
                continue;
            }
            let (gap, width) = (8.0, ui.available_width());
            let columns = (((width + gap) / (128.0 + gap)).floor() as usize).max(1);
            let w = (width - gap * (columns - 1) as f32) / columns as f32;
            let size = vec2(w, w * 0.68 + 20.0);
            let (area, _) = ui.allocate_exact_size(vec2(width, mine.len().div_ceil(columns) as f32 * (size.y + gap)), Sense::hover());
            for (i, id) in mine.into_iter().enumerate() {
                let r = Rect::from_min_size(area.min + vec2((i % columns) as f32 * (w + gap), (i / columns) as f32 * (size.y + gap)), size);
                let face = Face::item(view, id);
                let badge = face.picture.is_none();
                let sign = face.sign.clone();
                let face = face.with_picture(ThumbKey::Item(id.clone()));
                let resp = groups::card(ui, view, id, &face, r, 0.0, out);
                if badge && ui.is_rect_visible(r) {
                    let at = Rect::from_min_size(r.min + vec2(5.0, 5.0), Vec2::splat(20.0));
                    glyphs::tile(ui.painter(), &sign, at, egui::CornerRadius::same(5), tokens().chrome, 0.0);
                }
                if touch(ui, view, id, resp, out) {
                    go = Some(id.clone());
                }
            }
            ui.add_space(8.0);
        }
    });
    if let Some(id) = go {
        st.go(id, ui.input(|i| i.time));
    }
}

/// What an item of the map says and does wherever it stands: it shows on the picture while it is
/// pointed at, can be dragged into the look, and has a menu. True when it was clicked.
fn touch(ui: &Ui, view: &View<'_>, id: &NodeId, resp: Response, out: &mut Vec<Intent>) -> bool {
    let Some(n) = view.node(id) else { return false };
    let name = tr(&n.name);
    let chosen = view.sel.item.as_deref() == Some(id.as_str());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, trf("On the map: {name}", &[("name", name)])));
    if resp.hovered() && !super::is_dragging(ui) {
        out.push(Intent::Peek(Peek::Item(id.clone())));
    }
    resp.context_menu(|ui| super::item_menu(ui, view, id, out));
    super::library::drag_ghost(ui, view, &resp, id);
    let clicked = resp.clicked();
    if clicked {
        out.push(Intent::Item(id.clone(), None));
    }
    if !resp.dragged() {
        resp.on_hover_ui(|ui| about(ui, view, n, out));
    }
    clicked
}

/// The tooltip of an item: what it does to the picture (where only its sign shows), what it is, and
/// what a click does.
fn about(ui: &mut Ui, view: &View<'_>, n: &Node, out: &mut Vec<Intent>) {
    let t = tokens();
    ui.set_max_width(236.0);
    if Face::item(view, &n.id).picture.is_none() {
        let (r, _) = ui.allocate_exact_size(vec2(236.0, 150.0), Sense::hover());
        let tex = want_thumb(view, ThumbKey::Item(n.id.clone()), out);
        widgets::thumb(ui, tex, r, 5, false);
    }
    ui.label(RichText::new(tr(&n.name)).font(theme::semibold(13.0)));
    if !n.description.is_empty() {
        ui.label(RichText::new(tr(&n.description)).color(t.text_dim));
    }
    ui.label(RichText::new(kind_line(view, n)).small().color(t.text_dim));
    ui.label(RichText::new(tr("Click to see what it is made of. Drag it into your look.")).small().color(t.text_faint));
}

/// What an item is, in a few words: "Effect · Color · used in 12 others".
fn kind_line(view: &View<'_>, n: &Node) -> String {
    let shelf = shelves::shelf(n, view.library);
    let used = match view.library.users_of(&n.id).iter().map(|(id, _)| id).collect::<BTreeSet<_>>().len() {
        0 => String::new(),
        1 => format!(" · {}", tr("used in one other")),
        k => format!(" · {}", trf("used in {n} others", &[("n", &k.to_string())])),
    };
    format!("{} · {}{used}", tr(super::sort_of(view, &n.id).label()), tr(shelf))
}
