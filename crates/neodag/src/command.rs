//! Commands: every change to a NeoDAG, as data.
//!
//! The editor's panels change the graph only by dispatching these, so everything a person can do
//! by hand can also be done from the command line, a script or an agent (the same rule PhotoCraft
//! follows with its command registry). Each command has a stable id (`neoset.node.create`, …) and
//! JSON parameters; [`Command::apply`] runs it and reports what changed.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::graph::{Binding, BlendMode, Edge, EdgeId, Graph, Mask, Mode, Node, NodeId, NodeKind, Origin};
use crate::param::ParamSpec;

/// A graph command. Serialised as `{"command": "neoset.node.create", ...params}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command")]
pub enum Command {
    /// Creates an empty composite node.
    #[serde(rename = "neoset.node.create")]
    NodeCreate {
        #[serde(default)]
        id: Option<NodeId>,
        name: String,
        #[serde(default)]
        mode: Mode,
        #[serde(default)]
        family: String,
        #[serde(default)]
        tags: Vec<String>,
        #[serde(default)]
        description: String,
    },
    /// Adds a whole node (with its paths and macros), e.g. one made by the agent.
    #[serde(rename = "neoset.node.insert")]
    NodeInsert { node: Box<Node> },
    /// Replaces a composite node's definition (paths, macros, mode and descriptive fields) with
    /// `node`'s, keeping its id and the paths into it: reverts a node to the stock library's
    /// version, or restores a saved one.
    #[serde(rename = "neoset.node.restore")]
    NodeRestore { node: Box<Node> },
    /// Deletes a composite node and every path that uses it.
    #[serde(rename = "neoset.node.delete")]
    NodeDelete { id: NodeId },
    /// Copies a composite node (same paths and macros) under a new id.
    #[serde(rename = "neoset.node.duplicate")]
    NodeDuplicate {
        id: NodeId,
        #[serde(default)]
        new_id: Option<NodeId>,
    },
    /// Renames a node and/or changes its descriptive fields.
    #[serde(rename = "neoset.node.set")]
    NodeSet {
        id: NodeId,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        mode: Option<Mode>,
        #[serde(default)]
        family: Option<String>,
        #[serde(default)]
        tags: Option<Vec<String>>,
        #[serde(default)]
        description: Option<String>,
    },
    /// Places a node in the editor.
    #[serde(rename = "neoset.node.move")]
    NodeMove { id: NodeId, pos: [f32; 2] },
    /// Blends several nodes into a new Mix node (equal weights, with a `balance` macro for two).
    #[serde(rename = "neoset.node.blend")]
    NodeBlend {
        ids: Vec<NodeId>,
        #[serde(default)]
        name: Option<String>,
    },
    /// Adds a path from `source` into `parent`.
    #[serde(rename = "neoset.path.connect")]
    PathConnect {
        parent: NodeId,
        source: NodeId,
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        values: std::collections::BTreeMap<String, Binding>,
        #[serde(default)]
        opacity: Option<f64>,
        #[serde(default)]
        blend: Option<BlendMode>,
    },
    /// Removes a path.
    #[serde(rename = "neoset.path.disconnect")]
    PathDisconnect { parent: NodeId, edge: EdgeId },
    /// Moves a path within its parent's order.
    #[serde(rename = "neoset.path.reorder")]
    PathReorder { parent: NodeId, edge: EdgeId, index: usize },
    /// Sets (or, with `value: null`, resets to default) one value a path carries.
    #[serde(rename = "neoset.path.value")]
    PathValue { parent: NodeId, edge: EdgeId, key: String, value: Option<Binding> },
    /// Sets how a path applies: opacity, blend mode, mask, enabled.
    #[serde(rename = "neoset.path.set")]
    PathSet {
        parent: NodeId,
        edge: EdgeId,
        #[serde(default)]
        opacity: Option<Binding>,
        #[serde(default)]
        blend: Option<BlendMode>,
        /// `Some(None)` clears the mask.
        #[serde(default, with = "double_option")]
        mask: Option<Option<Mask>>,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default, with = "double_option")]
        label: Option<Option<String>>,
    },
    /// Replaces a composite node's macros.
    #[serde(rename = "neoset.macro.set")]
    MacroSet { id: NodeId, macros: Vec<ParamSpec> },
    /// Adds one macro.
    #[serde(rename = "neoset.macro.add")]
    MacroAdd { id: NodeId, spec: ParamSpec },
    /// Removes one macro.
    #[serde(rename = "neoset.macro.remove")]
    MacroRemove { id: NodeId, key: String },
}

mod double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(v: &Option<Option<T>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            None => s.serialize_none(),
            Some(inner) => inner.serialize(s),
        }
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(d).map(Some)
    }
}

/// What a command did.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// A node it created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<NodeId>,
    /// A path it created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<EdgeId>,
    /// A short sentence for the status bar.
    pub message: String,
}

impl Command {
    /// The command's id.
    pub fn id(&self) -> &'static str {
        match self {
            Command::NodeCreate { .. } => "neoset.node.create",
            Command::NodeInsert { .. } => "neoset.node.insert",
            Command::NodeRestore { .. } => "neoset.node.restore",
            Command::NodeDelete { .. } => "neoset.node.delete",
            Command::NodeDuplicate { .. } => "neoset.node.duplicate",
            Command::NodeSet { .. } => "neoset.node.set",
            Command::NodeMove { .. } => "neoset.node.move",
            Command::NodeBlend { .. } => "neoset.node.blend",
            Command::PathConnect { .. } => "neoset.path.connect",
            Command::PathDisconnect { .. } => "neoset.path.disconnect",
            Command::PathReorder { .. } => "neoset.path.reorder",
            Command::PathValue { .. } => "neoset.path.value",
            Command::PathSet { .. } => "neoset.path.set",
            Command::MacroSet { .. } => "neoset.macro.set",
            Command::MacroAdd { .. } => "neoset.macro.add",
            Command::MacroRemove { .. } => "neoset.macro.remove",
        }
    }

    /// Whether the command only moves things in the editor (not part of the look).
    pub fn is_layout_only(&self) -> bool {
        matches!(self, Command::NodeMove { .. })
    }

    /// Runs the command. On error the graph is unchanged.
    pub fn apply(&self, g: &mut Graph) -> Result<Outcome> {
        match self {
            Command::NodeCreate { id, name, mode, family, tags, description } => {
                let id = match id {
                    Some(id) => id.clone(),
                    None => g.fresh_node_id("user", name),
                };
                let mut n = Node::composite(&id, name, *mode);
                family.clone_into(&mut n.family);
                n.tags.clone_from(tags);
                description.clone_into(&mut n.description);
                let id = g.insert(n)?;
                Ok(Outcome { message: format!("Created {name}"), node: Some(id), edge: None })
            }
            Command::NodeInsert { node } => {
                let name = node.name.clone();
                let id = g.insert((**node).clone())?;
                Ok(Outcome { message: format!("Added {name}"), node: Some(id), edge: None })
            }
            Command::NodeRestore { node } => {
                let mut n = (**node).clone();
                // Where it sits in the editor is not part of the look.
                if let Some(old) = g.node(&n.id) {
                    n.ui = old.ui.clone();
                }
                let name = n.name.clone();
                g.replace(n)?;
                Ok(Outcome { message: format!("Restored {name}"), ..Outcome::default() })
            }
            Command::NodeDelete { id } => {
                let name = g.node(id).map(|n| n.name.clone()).unwrap_or_default();
                let touched = g.remove(id)?;
                let message = if touched.is_empty() {
                    format!("Deleted {name}")
                } else {
                    format!("Deleted {name} and its {} path(s) into other nodes", touched.len())
                };
                Ok(Outcome { message, ..Outcome::default() })
            }
            Command::NodeDuplicate { id, new_id } => {
                let src = g.node(id).cloned().ok_or_else(|| Error::NoNode(id.clone()))?;
                if src.is_genesis() {
                    return Err(Error::Invalid("genesis nodes cannot be duplicated: add a path to them instead".into()));
                }
                let mut copy = src.clone();
                copy.id = match new_id {
                    Some(n) => n.clone(),
                    None => g.fresh_node_id("user", &format!("{} copy", src.name)),
                };
                copy.name = format!("{} copy", src.name);
                copy.origin = Origin::User;
                copy.ui.pos = src.ui.pos.map(|[x, y]| [x + 24.0, y + 24.0]);
                if let Some(inputs) = copy.inputs_mut() {
                    for e in inputs.iter_mut() {
                        e.id = 0;
                    }
                }
                let new = g.insert(copy)?;
                Ok(Outcome { message: format!("Duplicated {}", src.name), node: Some(new), edge: None })
            }
            Command::NodeSet { id, name, mode, family, tags, description } => {
                let n = g.node_mut(id).ok_or_else(|| Error::NoNode(id.clone()))?;
                if n.is_genesis() {
                    return Err(Error::Invalid("genesis nodes are fixed".into()));
                }
                if let Some(x) = name {
                    if x.trim().is_empty() || x.chars().count() > 96 {
                        return Err(Error::Invalid("a name needs 1-96 characters".into()));
                    }
                    x.trim().clone_into(&mut n.name);
                }
                if let (Some(m), NodeKind::Composite { mode: slot, .. }) = (mode, &mut n.kind) {
                    *slot = *m;
                }
                if let Some(x) = family {
                    x.clone_into(&mut n.family);
                }
                if let Some(x) = tags {
                    n.tags.clone_from(x);
                }
                if let Some(x) = description {
                    x.clone_into(&mut n.description);
                }
                Ok(Outcome { message: format!("Updated {}", n.name), ..Outcome::default() })
            }
            Command::NodeMove { id, pos } => {
                let n = g.node_mut(id).ok_or_else(|| Error::NoNode(id.clone()))?;
                if pos.iter().all(|v| v.is_finite()) {
                    n.ui.pos = Some(*pos);
                }
                Ok(Outcome::default())
            }
            Command::NodeBlend { ids, name } => blend(g, ids, name.as_deref()),
            Command::PathConnect { parent, source, index, values, opacity, blend } => {
                let mut e = Edge::to(source);
                e.values.clone_from(values);
                if let Some(o) = opacity {
                    e.opacity = Binding::num(*o);
                }
                if let Some(b) = blend {
                    e.blend = *b;
                }
                let id = g.connect(parent, e, *index)?;
                let (pn, sn) = (name_of(g, parent), name_of(g, source));
                Ok(Outcome { message: format!("Connected {sn} into {pn}"), edge: Some(id), node: None })
            }
            Command::PathDisconnect { parent, edge } => {
                let e = g.disconnect(parent, *edge)?;
                Ok(Outcome { message: format!("Removed the path from {}", name_of(g, &e.source)), ..Outcome::default() })
            }
            Command::PathReorder { parent, edge, index } => {
                g.move_edge(parent, *edge, *index)?;
                Ok(Outcome { message: "Reordered".into(), ..Outcome::default() })
            }
            Command::PathValue { parent, edge, key, value } => {
                g.update_edge(parent, *edge, |e| match value {
                    Some(b) => {
                        e.values.insert(key.clone(), b.clone());
                    }
                    None => {
                        e.values.remove(key);
                    }
                })?;
                Ok(Outcome::default())
            }
            Command::PathSet { parent, edge, opacity, blend, mask, enabled, label } => {
                g.update_edge(parent, *edge, |e| {
                    if let Some(o) = opacity {
                        e.opacity = o.clone();
                    }
                    if let Some(b) = blend {
                        e.blend = *b;
                    }
                    if let Some(m) = mask {
                        e.mask = *m;
                    }
                    if let Some(x) = enabled {
                        e.enabled = *x;
                    }
                    if let Some(l) = label {
                        e.label.clone_from(l);
                    }
                })?;
                Ok(Outcome::default())
            }
            Command::MacroSet { id, macros } => {
                g.set_macros(id, macros.clone())?;
                Ok(Outcome { message: "Macros updated".into(), ..Outcome::default() })
            }
            Command::MacroAdd { id, spec } => {
                let mut m = g.node(id).ok_or_else(|| Error::NoNode(id.clone()))?.settings().to_vec();
                m.push(spec.clone());
                g.set_macros(id, m)?;
                Ok(Outcome { message: format!("Added macro {}", spec.name), ..Outcome::default() })
            }
            Command::MacroRemove { id, key } => {
                let mut m = g.node(id).ok_or_else(|| Error::NoNode(id.clone()))?.settings().to_vec();
                let before = m.len();
                m.retain(|s| &s.key != key);
                if m.len() == before {
                    return Err(Error::NoMacro(key.clone()));
                }
                g.set_macros(id, m)?;
                Ok(Outcome { message: "Removed macro".into(), ..Outcome::default() })
            }
        }
    }
}

fn name_of(g: &Graph, id: &str) -> String {
    g.node(id).map(|n| n.name.clone()).unwrap_or_else(|| id.to_owned())
}

/// Blends nodes into a new Mix node. Two nodes get a `balance` macro that cross-fades them;
/// more get equal shares (each path's opacity is its share of what is left, so the stack's
/// result is the plain average).
fn blend(g: &mut Graph, ids: &[NodeId], name: Option<&str>) -> Result<Outcome> {
    if ids.len() < 2 {
        return Err(Error::Invalid("pick at least two nodes to blend".into()));
    }
    for id in ids {
        if g.node(id).is_none() {
            return Err(Error::NoNode(id.clone()));
        }
    }
    let names: Vec<String> = ids.iter().map(|i| name_of(g, i)).collect();
    let name = name.map(str::to_owned).unwrap_or_else(|| names.join(" × "));
    let id = g.fresh_node_id("user", &name);
    let mut n = Node::composite(&id, &name, Mode::Mix);
    n.description = format!("A blend of {}.", names.join(", "));
    n.tags = vec!["blend".into()];
    if ids.len() == 2 {
        if let Some(m) = n.macros_mut() {
            m.push(ParamSpec::number("balance", "Balance", 0.0, 1.0, 0.5).help("0 is all of the first look, 1 all of the second"));
        }
        if let Some(inputs) = n.inputs_mut() {
            inputs.push(Edge::to(&ids[0]));
            let mut second = Edge::to(&ids[1]);
            second.opacity =
                Binding::Link(crate::graph::Link { macro_key: "balance".into(), from: 0.0, to: 1.0, curve: crate::graph::Curve::Linear });
            inputs.push(second);
        }
    } else if let Some(inputs) = n.inputs_mut() {
        for (i, src) in ids.iter().enumerate() {
            // Running average: the k-th layer (1-based) at opacity 1/k.
            inputs.push(Edge::to(src).opacity(1.0 / (i as f64 + 1.0)));
        }
    }
    let id = g.insert(n)?;
    Ok(Outcome { message: format!("Blended {} looks into {name}", ids.len()), node: Some(id), edge: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_read_from_json_and_failures_leave_the_graph_alone() {
        let mut g = Graph::new();
        let script = r#"[
            {"command": "neoset.node.create", "id": "user.a", "name": "A"},
            {"command": "neoset.path.connect", "parent": "user.a", "source": "g.blur", "values": {"radius": 3}},
            {"command": "neoset.node.create", "id": "user.b", "name": "B", "mode": "mix"},
            {"command": "neoset.path.connect", "parent": "user.b", "source": "user.a"}
        ]"#;
        let cmds: Vec<Command> = serde_json::from_str(script).expect("parse");
        for c in &cmds {
            c.apply(&mut g).expect("apply");
        }
        assert_eq!(g.level("user.b"), 2);
        let before = g.clone();
        let bad = Command::PathConnect {
            parent: "user.a".into(),
            source: "user.b".into(),
            index: None,
            values: Default::default(),
            opacity: None,
            blend: None,
        };
        assert!(bad.apply(&mut g).is_err());
        assert_eq!(g, before);
    }

    #[test]
    fn blending_two_nodes_gives_a_balance_macro() {
        let mut g = Graph::new();
        let out = Command::NodeBlend { ids: vec!["g.blur".into(), "g.grain".into()], name: None }.apply(&mut g).expect("blend");
        let id = out.node.expect("node");
        let n = g.node(&id).expect("node");
        assert_eq!(n.mode(), Mode::Mix);
        assert_eq!(n.settings().len(), 1);
        assert!(matches!(n.inputs()[1].opacity, Binding::Link(_)));
    }
}
