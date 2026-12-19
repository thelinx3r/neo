//! Stacks: the lego-style view of how one node is built.
//!
//! A [`Block`] is a node as used through one path. Its children are the blocks it is built from,
//! in path order, down to the genesis bricks. Widths count the genesis bricks under a block, so a
//! drawing can give every brick the same width and centre each block over what it rests on.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::graph::{BlendMode, EdgeId, Graph, Mode, NodeId, NodeKind, resolve_opacity};
use crate::param::Params;

/// One brick of a stack.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub node: NodeId,
    pub name: String,
    pub level: u32,
    /// The path this block is used through (none for the stack's top).
    pub edge: Option<EdgeId>,
    /// The node that uses it through that path.
    pub parent: Option<NodeId>,
    /// Opacity at the parent's default macro values.
    pub opacity: f32,
    pub blend: BlendMode,
    pub enabled: bool,
    pub mode: Mode,
    pub genesis: bool,
    /// Used by more than one node in the graph.
    pub shared: bool,
    /// Children were cut off by the depth limit.
    pub truncated: bool,
    /// Genesis bricks under this block (at least 1).
    pub width: u32,
    pub children: Vec<Block>,
}

impl Block {
    /// Height of the stack (1 for a single brick).
    pub fn depth(&self) -> u32 {
        1 + self.children.iter().map(Block::depth).max().unwrap_or(0)
    }

    /// Every block, top first, with its depth below the top.
    pub fn walk(&self) -> Vec<(u32, &Block)> {
        let mut out = Vec::new();
        self.walk_into(0, &mut out);
        out
    }

    fn walk_into<'a>(&'a self, d: u32, out: &mut Vec<(u32, &'a Block)>) {
        out.push((d, self));
        for c in &self.children {
            c.walk_into(d + 1, out);
        }
    }
}

/// The stack of `root`, at most `max_depth` blocks tall.
pub fn build(graph: &Graph, root: &str, max_depth: u32) -> Option<Block> {
    let levels = graph.levels();
    let uses = use_counts(graph);
    let node = graph.node(root)?;
    Some(block(graph, &levels, &uses, node.id.as_str(), None, max_depth.max(1)))
}

fn use_counts(graph: &Graph) -> BTreeMap<NodeId, usize> {
    let mut m = BTreeMap::new();
    for n in graph.nodes() {
        for e in n.inputs() {
            *m.entry(e.source.clone()).or_insert(0) += 1;
        }
    }
    m
}

fn block(
    graph: &Graph,
    levels: &BTreeMap<NodeId, u32>,
    uses: &BTreeMap<NodeId, usize>,
    id: &str,
    via: Option<(&str, EdgeId)>,
    budget: u32,
) -> Block {
    let node = graph.node(id);
    let (edge, parent, opacity, blend, enabled) = match via.and_then(|(p, e)| graph.node(p).map(|pn| (pn, e))) {
        Some((pn, eid)) => match pn.inputs().iter().find(|e| e.id == eid) {
            Some(e) => {
                let values = Params::defaults(pn.settings());
                (Some(eid), Some(pn.id.clone()), resolve_opacity(e, pn.settings(), &values), e.blend, e.enabled)
            }
            None => (None, None, 1.0, BlendMode::Normal, true),
        },
        None => (None, None, 1.0, BlendMode::Normal, true),
    };
    let mut children = Vec::new();
    let mut truncated = false;
    if let Some(n) = node
        && let NodeKind::Composite { inputs, .. } = &n.kind
    {
        if budget > 1 {
            for e in inputs {
                children.push(block(graph, levels, uses, &e.source, Some((id, e.id)), budget - 1));
            }
        } else {
            truncated = !inputs.is_empty();
        }
    }
    let width = children.iter().map(|c| c.width).sum::<u32>().max(1);
    Block {
        node: id.to_owned(),
        name: node.map(|n| n.name.clone()).unwrap_or_else(|| id.to_owned()),
        level: levels.get(id).copied().unwrap_or(0),
        edge,
        parent,
        opacity,
        blend,
        enabled,
        mode: node.map(|n| n.mode()).unwrap_or_default(),
        genesis: node.is_some_and(|n| n.is_genesis()),
        shared: uses.get(id).copied().unwrap_or(0) > 1,
        truncated,
        width,
        children,
    }
}

/// A text drawing of a stack, top block first, one line per block, indented by depth:
///
/// ```text
/// [L3] Neon Noir · mix
///  ├─[L2] Night City · chain
///  │  ├─[L0] White Balance  80%
/// ```
pub fn render_text(b: &Block) -> String {
    let mut out = String::new();
    line(b, "", true, true, &mut out);
    out
}

fn line(b: &Block, prefix: &str, last: bool, top: bool, out: &mut String) {
    let branch = if top {
        ""
    } else if last {
        "└─"
    } else {
        "├─"
    };
    let mut s = format!("{prefix}{branch}[L{}] {}", b.level, b.name);
    if !b.genesis {
        s.push_str(match b.mode {
            Mode::Chain => " · chain",
            Mode::Mix => " · mix",
        });
    }
    if b.opacity < 0.999 {
        s.push_str(&format!("  {:.0}%", b.opacity * 100.0));
    }
    if b.blend != BlendMode::Normal {
        s.push_str(&format!("  {}", b.blend.label()));
    }
    if !b.enabled {
        s.push_str("  (off)");
    }
    if b.truncated {
        s.push_str("  …");
    }
    out.push_str(&s);
    out.push('\n');
    let child_prefix = if top {
        prefix.to_owned()
    } else {
        format!("{prefix}{}", if last { "   " } else { "│  " })
    };
    for (i, c) in b.children.iter().enumerate() {
        line(c, &child_prefix, i + 1 == b.children.len(), false, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Edge, Node};

    #[test]
    fn widths_count_the_genesis_bricks_underneath() {
        let mut g = Graph::new();
        let mut a = Node::composite("t.a", "A", Mode::Chain);
        if let Some(i) = a.inputs_mut() {
            i.push(Edge::to("g.blur"));
            i.push(Edge::to("g.grain").opacity(0.5));
        }
        g.insert(a).expect("insert");
        let mut b = Node::composite("t.b", "B", Mode::Mix);
        if let Some(i) = b.inputs_mut() {
            i.push(Edge::to("t.a"));
            i.push(Edge::to("g.vignette"));
        }
        g.insert(b).expect("insert");
        let s = build(&g, "t.b", 16).expect("stack");
        assert_eq!(s.width, 3);
        assert_eq!(s.depth(), 3);
        assert!(s.children[0].children[1].opacity < 0.6);
        let text = render_text(&s);
        assert!(text.contains("50%") && text.lines().count() == 5);
        let shallow = build(&g, "t.b", 2).expect("stack");
        assert!(shallow.children[0].truncated);
    }
}
