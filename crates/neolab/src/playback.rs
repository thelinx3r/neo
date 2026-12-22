//! Watch it being built: a look taken apart into steps, from the untouched photo to the finished
//! picture. Every step puts one more block in place and says in a plain sentence what it does.
//!
//! A step is a whole look of its own, so it can be rendered like any other; steps share what came
//! before them, so a renderer with a cache only works on the block that is new.

use std::collections::BTreeSet;
use std::sync::Arc;

use neodag::graph::{BlendMode, EdgeId, Graph, Node, resolve, resolve_opacity};
use neodag::project::{self, LOOK};
use neodag::{NodeId, Params};
use neofx::Image;
use neofx::color::rgb_to_oklab;

use crate::words;

/// Where a block is: the edges that lead to it from the look.
pub type Path = Vec<EdgeId>;

/// One step: a block that takes its place in the picture.
#[derive(Clone, Debug)]
pub struct Step {
    pub path: Path,
    pub name: String,
    /// What the block does, as a sentence.
    pub says: String,
    /// The groups it is inside, outermost first.
    pub within: Vec<String>,
    /// How many blocks it is made of when it can be opened; 0 for a single effect.
    pub inside: usize,
    /// How much of it shows, `0..=1`.
    pub strength: f32,
    /// The look as it is once this block is in place.
    pub look: Arc<Graph>,
}

/// How finely a look is taken apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Detail {
    /// One step for each block; those a person opened show what is inside.
    #[default]
    Blocks,
    /// One step for each single effect.
    Effects,
}

/// The steps that build the look of `project` (see [`project::extract`]), in the order they work.
/// `opened` holds the paths of the groups shown from the inside. Blocks that are off, or do
/// not show, are left out.
pub fn steps(project: &Graph, detail: Detail, opened: &BTreeSet<Path>) -> Vec<Step> {
    let Some(look) = project.node(LOOK) else { return Vec::new() };
    let mut out = Vec::new();
    // A look that is one group shows that group's blocks: "everything at once" is no film.
    let mut start = Path::new();
    let mut node = look;
    while let [only] = visible(node, &values_at(project, &start)).as_slice()
        && let Some(inner) = project.node(&node.inputs()[*only].source).filter(|n| !project::is_single(project, n))
    {
        start.push(node.inputs()[*only].id);
        node = inner;
    }
    walk(project, &start, &mut Vec::new(), detail, opened, &mut out);
    out
}

/// A film shorter than this is worth opening a group for.
const SHORT: usize = 5;
/// No group is opened for people when the film would get longer than this.
const LONG: usize = 14;

/// The groups to open so that the film of a look tells enough to follow how it is built: the
/// largest ones, while there are only a few steps.
pub fn opening(project: &Graph) -> BTreeSet<Path> {
    let mut opened = BTreeSet::new();
    loop {
        let film = steps(project, Detail::Blocks, &opened);
        let largest = film.iter().filter(|s| s.inside > 1 && film.len() + s.inside <= LONG + 1).max_by_key(|s| s.inside);
        match largest {
            Some(s) if film.len() < SHORT => opened.insert(s.path.clone()),
            _ => return opened,
        };
    }
}

/// The look before its first step: the untouched photo.
pub fn before(project: &Graph) -> Graph {
    let mut g = project.clone();
    if let Some(v) = g.node_mut(LOOK).and_then(Node::inputs_mut) {
        v.clear();
    }
    g
}

/// The blocks of `node` that show, by position.
fn visible(node: &Node, values: &Params) -> Vec<usize> {
    let shows = |e: &neodag::Edge| e.enabled && resolve_opacity(e, node.settings(), values) > 0.004;
    node.inputs().iter().enumerate().filter(|(_, e)| shows(e)).map(|(i, _)| i).collect()
}

/// The values the block at `path` hands on to its own blocks.
fn values_at(g: &Graph, path: &[EdgeId]) -> Params {
    match project::locate(g, path) {
        Some(p) => resolve(p.node, p.edge, p.parent.settings(), &p.parent_values),
        None => g.node(LOOK).map(|n| Params::defaults(n.settings())).unwrap_or_default(),
    }
}

fn walk(g: &Graph, at: &Path, within: &mut Vec<String>, detail: Detail, opened: &BTreeSet<Path>, out: &mut Vec<Step>) {
    let Some(node) = project::node_at(g, at) else { return };
    let values = values_at(g, at);
    for i in visible(node, &values) {
        let e = &node.inputs()[i];
        let Some(source) = g.node(&e.source) else { continue };
        let path = [at.as_slice(), &[e.id]].concat();
        let name = project::block_name(e, source).to_owned();
        let single = project::is_single(g, source);
        if !single && (detail == Detail::Effects || opened.contains(&path)) {
            within.push(name);
            walk(g, &path, within, detail, opened, out);
            within.pop();
            continue;
        }
        let inner = resolve(source, e, node.settings(), &values);
        out.push(Step {
            says: sentence(g, source, &inner, e.blend),
            within: within.clone(),
            inside: if single { 0 } else { visible(source, &inner).len() },
            strength: resolve_opacity(e, node.settings(), &values),
            look: Arc::new(until(g, &path)),
            path,
            name,
        });
    }
}

/// What a block does, as a sentence.
fn sentence(g: &Graph, node: &Node, values: &Params, blend: BlendMode) -> String {
    let effect = |n: &Node, v: &Params| n.spec().map(|s| words::effect(&s.op, v));
    let mut said = if let Some(s) = effect(node, values) {
        s
    } else if let Some((edge, inner)) = project::wrapped_effect(g, node) {
        effect(inner, &resolve(inner, edge, node.settings(), values)).unwrap_or_default()
    } else if node.description.is_empty() {
        let names: Vec<String> = visible(node, values)
            .into_iter()
            .filter_map(|i| node.inputs().get(i))
            .filter_map(|e| g.node(&e.source).map(|s| words::inside(project::block_name(e, s))))
            .collect();
        match names.as_slice() {
            [] => String::new(),
            names if names.len() <= 4 => format!("Puts together {}.", words::list(names)),
            names => format!("Puts together {} effects, from {} to {}.", names.len(), names[0], names[names.len() - 1]),
        }
    } else {
        node.description.clone()
    };
    if blend != BlendMode::Normal && !said.is_empty() {
        said = format!("{said} Laid over the picture ({}).", blend.label());
    }
    said
}

/// The project up to and including the block at `path`: every later block is left out, in its
/// group and in the groups around it. A group that is used in several places is only cut at this
/// one.
fn until(project: &Graph, path: &[EdgeId]) -> Graph {
    let mut g = project.clone();
    let mut parent: NodeId = LOOK.to_owned();
    for id in path {
        let Some(node) = g.node(&parent) else { break };
        let Some(at) = node.inputs().iter().position(|e| e.id == *id) else { break };
        let source = node.inputs()[at].source.clone();
        // Cutting a group must not show in its other uses, which came earlier.
        let own = match g.node(&source) {
            Some(n) if !n.is_genesis() && g.parents(&source).len() > 1 => {
                let mut copy = n.clone();
                copy.id = g.fresh_node_id("project", "part");
                g.insert(copy).unwrap_or(source)
            }
            _ => source,
        };
        if let Some(inputs) = g.node_mut(&parent).and_then(Node::inputs_mut) {
            inputs.truncate(at + 1);
            inputs[at].source.clone_from(&own);
        }
        parent = own;
    }
    g
}

/// What a step changed in the picture, measured on two renders.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Impact {
    /// How much it changed, 0 (nothing) to 1 (nothing is as it was).
    pub amount: f32,
    /// The share of the picture it changed.
    pub area: f32,
    /// How much of the change is in the colours rather than the lights and darks, `0..=1`.
    pub colour: f32,
    /// How much it changed the darks, the middle tones and the lights.
    zones: [f32; 3],
}

impl Impact {
    /// What happened between `before` and `after`.
    pub fn between(before: &Image, after: &Image) -> Self {
        if before.data.len() != after.data.len() || before.data.is_empty() {
            return Self::default();
        }
        // Every few pixels are enough to tell.
        let stride = (before.data.len() / 40_000).max(1);
        let (mut n, mut sum, mut area, mut light, mut colour) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut zones = [[0.0f32; 2]; 3];
        for (a, b) in before.data.iter().zip(&after.data).step_by(stride) {
            let (a, b) = (rgb_to_oklab(*a), rgb_to_oklab(*b));
            let dl = (a[0] - b[0]).abs();
            let dc = 2.0 * (a[1] - b[1]).hypot(a[2] - b[2]);
            let d = dl.hypot(dc);
            n += 1.0;
            sum += d;
            light += dl;
            colour += dc;
            area += f32::from(d > 0.03);
            let z = &mut zones[((a[0] * 3.0) as usize).min(2)];
            *z = [z[0] + d, z[1] + 1.0];
        }
        Self {
            amount: (sum / n / 0.35).min(1.0).powf(0.6),
            area: area / n,
            colour: colour / (light + colour).max(1e-6),
            zones: zones.map(|z| if z[1] < n * 0.03 { 0.0 } else { z[0] / z[1] }),
        }
    }

    /// The change in a few words: "A big change, mostly in the dark parts".
    pub fn says(&self) -> String {
        if self.amount < 0.03 {
            return "Barely visible on this photo".into();
        }
        let size = match self.amount {
            a if a < 0.2 => "A fine touch",
            a if a < 0.42 => "A clear change",
            a if a < 0.7 => "A big change",
            _ => "Changes everything",
        };
        let [dark, middle, light] = self.zones;
        let most = |x: f32, a: f32, b: f32| x > 1.7 * a.max(b);
        let place = if self.colour > 0.8 {
            ", only in the colours"
        } else if self.area < 0.3 {
            ", in a few places"
        } else if most(dark, middle, light) {
            ", mostly in the dark parts"
        } else if most(light, middle, dark) {
            ", mostly in the bright parts"
        } else {
            ""
        };
        format!("{size}{place}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{difference, ids, photo};
    use crate::{picture, picture_of};
    use neofx::Renderer;

    fn opened(id: &str) -> Graph {
        let mut g = neodag::stock::graph().expect("stock");
        project::open(&mut g, id).expect("open");
        project::extract(&g)
    }

    #[test]
    fn every_film_runs_from_the_photo_to_the_finished_look() {
        let g = neodag::stock::graph().expect("stock");
        let shot = photo(64);
        let mut r = Renderer::default();
        for id in ids(&g) {
            let look = opened(&id);
            assert_eq!(picture(&before(&look), &shot, &mut r).expect("render").data, shot.data, "{id} starts from the photo");
            let end = picture_of(&g, &id, &shot, &mut r).expect("render");
            for detail in [Detail::Blocks, Detail::Effects] {
                let film = steps(&look, detail, &BTreeSet::new());
                assert!(!film.is_empty(), "{id} has no steps");
                let last = picture(&film[film.len() - 1].look, &shot, &mut r).expect("render");
                assert!(difference(&last, &end) < 1e-5, "{id} does not end as the finished look");
                for s in &film {
                    assert!(s.says.ends_with(['.', ')']) && !s.name.is_empty(), "{id}: {s:?}");
                    assert!(detail == Detail::Blocks || s.inside == 0);
                }
            }
        }
    }

    #[test]
    fn a_block_opens_into_what_it_is_made_of() {
        let look = opened("l.analog_summer");
        let film = steps(&look, Detail::Blocks, &BTreeSet::new());
        let (at, group) = film.iter().enumerate().find(|(_, s)| s.inside > 1).expect("a group");
        let open = steps(&look, Detail::Blocks, &[group.path.clone()].into());
        assert_eq!(open.len(), film.len() + group.inside - 1);
        assert_eq!(open[at].within.last(), Some(&group.name));
        assert!(open[at].path.starts_with(&group.path));
    }

    #[test]
    fn short_films_open_their_largest_groups() {
        let g = neodag::stock::graph().expect("stock");
        for id in ids(&g) {
            let look = opened(&id);
            let plain = steps(&look, Detail::Blocks, &BTreeSet::new());
            let film = steps(&look, Detail::Blocks, &opening(&look));
            assert!(film.len() >= plain.len() && (film.len() <= LONG || film.len() == plain.len()), "{id}: {}", film.len());
            assert!(film.len() >= SHORT || film.iter().all(|s| s.inside <= 1 || film.len() + s.inside > LONG + 1), "{id}");
        }
    }

    #[test]
    fn blocks_that_do_not_show_are_left_out() {
        let mut look = opened("l.analog_summer");
        let film = steps(&look, Detail::Blocks, &BTreeSet::new());
        let gone = film[1].path.clone();
        project::set_value(&mut look, &gone, None, &neodag::Value::Num(0.0)).expect("set");
        let less = steps(&look, Detail::Blocks, &BTreeSet::new());
        assert_eq!(less.len(), film.len() - 1);
        assert!(less.iter().all(|s| s.path != gone));
    }

    #[test]
    fn a_block_used_twice_is_only_cut_where_it_is_opened() {
        let mut g = neodag::stock::graph().expect("stock");
        project::start(&mut g, "Twice").expect("start");
        let first = project::add(&mut g, LOOK, "c.portrait_400", None).expect("add");
        let second = project::link(&mut g, LOOK, first, LOOK, None).expect("link");
        let look = project::extract(&g);
        let whole = steps(&look, Detail::Blocks, &BTreeSet::new());
        let open = steps(&look, Detail::Blocks, &[vec![second]].into());
        let shot = photo(64);
        let mut r = Renderer::default();
        let one = picture(&whole[0].look, &shot, &mut r).expect("render");
        // The first step inside the second use works on the finished first use.
        let mut lib = neodag::stock::graph().expect("stock");
        let step = &open[1];
        let effect = project::locate(&look, &step.path).expect("place").node;
        lib.insert(Node { id: "user.effect".into(), ..effect.clone() }).ok();
        let after = picture(&step.look, &shot, &mut r).expect("render");
        assert!(difference(&after, &one) < difference(&after, &shot), "it starts over from the photo");
    }

    #[test]
    fn the_impact_says_where_the_change_is() {
        let shot = photo(96);
        let mut r = Renderer::default();
        let mut after = |op: &str, k: &str, x: f64| {
            let mut v = Params::default();
            v.set(k, neodag::Value::Num(x));
            let g = neodag::stock::graph().expect("stock");
            r.render(&g, op, &v, &shot, &neofx::Ctx::look(&shot)).expect("render")
        };
        let grey = after("g.saturation", "amount", -1.0);
        assert!(Impact::between(&shot, &grey).says().contains("only in the colours"), "{}", Impact::between(&shot, &grey).says());
        let bright = after("g.exposure", "ev", 3.0);
        assert!(Impact::between(&shot, &bright).amount > Impact::between(&shot, &grey).amount);
        assert_eq!(Impact::between(&shot, &shot).says(), "Barely visible on this photo");
    }
}
