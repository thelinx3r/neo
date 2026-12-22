//! The views of the studio and how they are arranged.
//!
//! Every view is a tab that can be dragged anywhere: beside another, under it, stacked with it,
//! or out into a window of its own. A *workspace* is an arrangement for one kind of work; each
//! remembers what the person made of it, and can be put back at any time.

use std::sync::OnceLock;

use egui_dock::{DockState, NodeIndex, SurfaceIndex};
use serde::{Deserialize, Serialize};

/// One view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pane {
    Library,
    Picture,
    Controls,
    Inspector,
    Steps,
    Blocks,
    Nodes,
    Timeline,
    Map,
    Agent,
    Explore,
    Blend,
    Watch,
}

impl Pane {
    pub const ALL: [Pane; 13] = [
        Pane::Library,
        Pane::Picture,
        Pane::Agent,
        Pane::Controls,
        Pane::Inspector,
        Pane::Steps,
        Pane::Blocks,
        Pane::Nodes,
        Pane::Timeline,
        Pane::Map,
        Pane::Explore,
        Pane::Blend,
        Pane::Watch,
    ];

    pub fn from_key(key: &str) -> Option<Self> {
        Pane::ALL.into_iter().find(|p| p.label().eq_ignore_ascii_case(key))
    }

    pub fn label(self) -> &'static str {
        match self {
            Pane::Library => "Library",
            Pane::Picture => "Picture",
            Pane::Controls => "Controls",
            Pane::Inspector => "Inspector",
            Pane::Steps => "Steps",
            Pane::Blocks => "Blocks",
            Pane::Nodes => "Nodes",
            Pane::Timeline => "Timeline",
            Pane::Map => "Map",
            Pane::Agent => "NeoAgent",
            Pane::Explore => "Explore",
            Pane::Blend => "Blend",
            Pane::Watch => "Watch",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Pane::Library => "Every preset, block, effect and basic tool",
            Pane::Picture => "Your picture with the look on it",
            Pane::Controls => "The sliders that change your look the most",
            Pane::Inspector => "Every setting of the one block you picked",
            Pane::Steps => "Your look as a list of steps, first to last",
            Pane::Blocks => "Your look as building blocks",
            Pane::Nodes => "Your look as connected nodes",
            Pane::Timeline => "Every version of your look: go back to any of them",
            Pane::Map => "Everything in the library, in groups, and what each thing is made of",
            Pane::Agent => "Say what your picture should become, and choose from what comes back",
            Pane::Explore => "Nine versions of your picture: click the best, and nine more grow around it",
            Pane::Blend => "Mix two looks by dragging between them",
            Pane::Watch => "Watch your look being built, one block at a time",
        }
    }
}

pub type Layout = DockState<Pane>;

/// An arrangement of views for one kind of work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Workspace {
    /// Pick a preset and adjust it.
    #[default]
    Simple,
    /// Find a look by clicking the picture that is best.
    Explore,
    /// Mix two looks.
    Blend,
    /// Take a look apart and put it together.
    Build,
    /// See how a look comes together.
    Watch,
    /// See everything in the library.
    Overview,
}

impl Workspace {
    pub const ALL: [Workspace; 6] =
        [Workspace::Simple, Workspace::Explore, Workspace::Blend, Workspace::Build, Workspace::Watch, Workspace::Overview];

    pub fn label(self) -> &'static str {
        match self {
            Workspace::Simple => "Simple",
            Workspace::Explore => "Explore",
            Workspace::Blend => "Blend",
            Workspace::Build => "Build",
            Workspace::Watch => "Watch",
            Workspace::Overview => "Overview",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Workspace::Simple => "Pick a preset and adjust it",
            Workspace::Explore => "Find a look by clicking the picture you like best",
            Workspace::Blend => "Mix two looks by dragging between them",
            Workspace::Build => "Build a look from blocks and nodes, or take one apart",
            Workspace::Watch => "Watch your look being built, one block at a time",
            Workspace::Overview => "See everything in the library, and what each thing is made of",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Workspace::ALL.into_iter().find(|w| w.label().eq_ignore_ascii_case(key))
    }

    /// The arrangement the studio suggests.
    pub fn layout(self) -> Layout {
        let mut d = DockState::new(vec![Pane::Picture]);
        let t = d.main_surface_mut();
        match self {
            Workspace::Simple => {
                let [centre, _] = t.split_left(NodeIndex::root(), 0.215, vec![Pane::Library]);
                let [_, right] = t.split_right(centre, 0.735, vec![Pane::Controls, Pane::Inspector, Pane::Agent]);
                t.split_below(right, 0.6, vec![Pane::Steps, Pane::Timeline]);
            }
            Workspace::Build => {
                let [centre, _] = t.split_left(NodeIndex::root(), 0.19, vec![Pane::Library]);
                let [centre, _] = t.split_right(centre, 0.735, vec![Pane::Inspector, Pane::Controls, Pane::Agent]);
                t.split_below(centre, 0.47, vec![Pane::Nodes, Pane::Blocks, Pane::Steps, Pane::Timeline]);
            }
            Workspace::Explore => {
                *t = egui_dock::Tree::new(vec![Pane::Explore]);
                let [_, right] = t.split_right(NodeIndex::root(), 0.66, vec![Pane::Picture]);
                t.split_below(right, 0.46, vec![Pane::Controls, Pane::Inspector, Pane::Timeline]);
            }
            Workspace::Blend => {
                let [centre, _] = t.split_left(NodeIndex::root(), 0.19, vec![Pane::Library]);
                let [_, right] = t.split_right(centre, 0.56, vec![Pane::Blend]);
                t.split_below(right, 0.71, vec![Pane::Controls, Pane::Inspector, Pane::Timeline]);
            }
            Workspace::Watch => {
                *t = egui_dock::Tree::new(vec![Pane::Watch, Pane::Picture]);
                let [_, right] = t.split_right(NodeIndex::root(), 0.76, vec![Pane::Inspector, Pane::Controls]);
                t.split_below(right, 0.56, vec![Pane::Steps, Pane::Timeline]);
            }
            Workspace::Overview => {
                *t = egui_dock::Tree::new(vec![Pane::Map]);
                let [_, right] = t.split_right(NodeIndex::root(), 0.735, vec![Pane::Picture]);
                t.split_below(right, 0.4, vec![Pane::Inspector, Pane::Controls]);
            }
        }
        d
    }
}

/// Shows `pane` in `layout`: brings its tab to the front, or adds it beside its usual company.
pub fn show(layout: &mut Layout, pane: Pane) {
    if let Some(path) = layout.find_tab(&pane) {
        let _ = layout.set_active_tab(path);
        return;
    }
    let company: &[Pane] = match pane {
        Pane::Library => &[],
        Pane::Controls | Pane::Inspector | Pane::Agent => &[Pane::Controls, Pane::Inspector, Pane::Agent, Pane::Steps, Pane::Timeline],
        Pane::Steps | Pane::Timeline => &[Pane::Steps, Pane::Timeline, Pane::Nodes, Pane::Blocks, Pane::Controls],
        Pane::Blocks | Pane::Nodes => &[Pane::Nodes, Pane::Blocks, Pane::Map],
        Pane::Picture | Pane::Map => &[Pane::Map, Pane::Explore, Pane::Watch],
        Pane::Explore | Pane::Watch => &[Pane::Explore, Pane::Watch, Pane::Picture, Pane::Map],
        Pane::Blend => &[Pane::Controls, Pane::Inspector, Pane::Steps, Pane::Timeline],
    };
    if let Some(path) = company.iter().find_map(|p| layout.find_tab(p))
        && let Ok(leaf) = layout.leaf_mut(path.node_path())
    {
        leaf.append_tab(pane);
        return;
    }
    // Blocks and nodes want width: under the picture.
    if matches!(pane, Pane::Blocks | Pane::Nodes)
        && let Some((node, _)) = layout.find_main_surface_tab(&Pane::Picture)
    {
        layout.main_surface_mut().split_below(node, 0.5, vec![pane]);
        return;
    }
    if layout.main_surface().is_empty() {
        *layout = DockState::new(vec![pane]);
        return;
    }
    let (split, at) = match pane {
        Pane::Library => (true, 0.22),
        _ => (false, 0.75),
    };
    let tree = layout.main_surface_mut();
    if split {
        tree.split_left(NodeIndex::root(), at, vec![pane]);
    } else {
        tree.split_right(NodeIndex::root(), at, vec![pane]);
    }
}

/// Moves `pane` (or brings it) into the tabs at `at`, in front.
pub fn dock(layout: &mut Layout, pane: Pane, at: egui_dock::NodePath) {
    if let Some(path) = layout.find_tab(&pane) {
        if path.node_path() == at || layout.leaf(at).is_ok_and(|l| l.tabs().len() == 1 && l.tabs()[0] == pane) {
            let _ = layout.set_active_tab(path);
            return;
        }
        // Moving the only view of a place away closes that place, which can renumber others:
        // remember who stands at `at`.
        let company = layout.leaf(at).ok().and_then(|l| l.tabs().first().copied());
        layout.remove_tab(path);
        let to = company.and_then(|c| layout.find_tab(&c));
        match to.map(|t| layout.leaf_mut(t.node_path())) {
            Some(Ok(leaf)) => leaf.append_tab(pane),
            _ => show(layout, pane),
        }
        return;
    }
    match layout.leaf_mut(at) {
        Ok(leaf) => leaf.append_tab(pane),
        Err(_) => show(layout, pane),
    }
}

pub fn hide(layout: &mut Layout, pane: Pane) {
    if let Some(path) = layout.find_tab(&pane) {
        layout.remove_tab(path);
    }
}

pub fn is_shown(layout: &Layout, pane: Pane) -> bool {
    layout.find_tab(&pane).is_some()
}

/// Whether `pane` is the tab in front where it is docked.
pub fn is_in_front(layout: &Layout, pane: Pane) -> bool {
    layout.find_tab(&pane).is_some_and(|p| layout.leaf(p.node_path()).is_ok_and(|l| l.active == p.tab))
}

/// Whether a layout read from a file can be used: every view at most once, and at least one.
pub fn is_sound(layout: &Layout) -> bool {
    let mut panes: Vec<Pane> = layout.iter_all_tabs().map(|(_, p)| *p).collect();
    let n = panes.len();
    panes.sort_unstable();
    panes.dedup();
    n > 0 && n == panes.len() && layout.get_surface(SurfaceIndex::main()).is_some()
}

/// Whether the person has changed `layout` from what the studio suggests (sizes aside).
pub fn is_rearranged(w: Workspace, layout: &Layout) -> bool {
    static SUGGESTED: OnceLock<Vec<(Workspace, Vec<Vec<Pane>>)>> = OnceLock::new();
    let shape = |l: &Layout| l.iter_leaves().map(|(_, leaf)| leaf.tabs().to_vec()).collect::<Vec<_>>();
    let all = SUGGESTED.get_or_init(|| Workspace::ALL.into_iter().map(|w| (w, shape(&w.layout()))).collect());
    all.iter().find(|(x, _)| *x == w).is_none_or(|(_, s)| *s != shape(layout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_workspace_has_the_picture_and_every_view_can_be_shown_and_hidden() {
        for w in Workspace::ALL {
            let mut l = w.layout();
            assert!(is_sound(&l) && !is_rearranged(w, &l));
            assert!(is_shown(&l, Pane::Picture), "{w:?}");
            for p in Pane::ALL {
                show(&mut l, p);
                assert!(is_shown(&l, p) && is_in_front(&l, p), "{w:?} {p:?}");
            }
            assert!(is_sound(&l));
            assert!(is_rearranged(w, &l));
            for p in Pane::ALL {
                hide(&mut l, p);
                assert!(!is_shown(&l, p));
            }
            show(&mut l, Pane::Picture);
            assert!(is_shown(&l, Pane::Picture), "a view can come back to an empty workspace");
        }
    }
}
