//! Commands: every change to a NeoDAG, as data.
//!
//! The editor's panels change the graph only by dispatching these, so everything a person can do
//! by hand can also be done from the command line, a script or an agent (the same rule PhotoCraft
//! follows with its command registry). Each command has a stable id (`neoset.node.create`, …) and
//! JSON parameters; [`Command::apply`] runs it and reports what changed.

use serde::{Deserialize, Serialize};

use crate::controls;
use crate::error::{Error, Result};
use crate::graph::{Binding, BlendMode, Curve, Edge, EdgeId, Graph, Mask, Mode, Node, NodeId, NodeKind, Origin};
use crate::param::{ParamSpec, Value};
use crate::project::{self, LOOK, Save};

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
        #[serde(default, with = "double_option", skip_serializing_if = "Option::is_none")]
        mask: Option<Option<Mask>>,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default, with = "double_option", skip_serializing_if = "Option::is_none")]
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
    /// Sets the value a macro starts at.
    #[serde(rename = "neoset.macro.value")]
    MacroValue { id: NodeId, key: String, value: Value },

    /// Opens a node as the look being worked on: a private copy with ready-made controls. Nothing
    /// done to it changes the node it came from.
    #[serde(rename = "neoset.look.open")]
    LookOpen { id: NodeId },
    /// Starts an empty look.
    #[serde(rename = "neoset.look.new")]
    LookNew {
        #[serde(default)]
        name: Option<String>,
    },
    /// Saves the look, or the block at `path` in it, as a preset; `id` replaces that preset. The
    /// preset remembers which one it was made from.
    #[serde(rename = "neoset.look.save")]
    LookSave {
        name: String,
        #[serde(default)]
        id: Option<NodeId>,
        #[serde(default)]
        path: Vec<EdgeId>,
        #[serde(default)]
        family: String,
        #[serde(default)]
        tags: Vec<String>,
        #[serde(default)]
        description: String,
    },
    /// Puts the whole look back as its preset has it.
    #[serde(rename = "neoset.look.reset")]
    LookReset {},
    /// Puts another version of the look in place of this one: a change made elsewhere (by
    /// NeoAgent, say) arrives as one step. `nodes` are the look's own nodes (`project.*`).
    #[serde(rename = "neoset.look.replace")]
    LookReplace {
        nodes: Vec<Node>,
        /// What the step is called in the history.
        #[serde(default)]
        title: String,
    },
    /// Adds a private copy of a node to a group of the look (the look itself by default;
    /// `project.loose` puts it aside, unconnected).
    #[serde(rename = "neoset.block.add")]
    BlockAdd {
        source: NodeId,
        #[serde(default = "look")]
        parent: NodeId,
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        pos: Option<[f32; 2]>,
    },
    /// Takes a block out.
    #[serde(rename = "neoset.block.remove")]
    BlockRemove { parent: NodeId, edge: EdgeId },
    /// Moves a block to another position or into another group. It keeps its settings, and its
    /// controls keep working.
    #[serde(rename = "neoset.block.move")]
    BlockMove {
        parent: NodeId,
        edge: EdgeId,
        to: NodeId,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Copies a block next to itself.
    #[serde(rename = "neoset.block.duplicate")]
    BlockDuplicate { parent: NodeId, edge: EdgeId },
    /// Uses a block in one more group. Both uses are the same block: a change inside it shows in
    /// both.
    #[serde(rename = "neoset.block.link")]
    BlockLink {
        parent: NodeId,
        edge: EdgeId,
        to: NodeId,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Gives one use of a block that is used more than once its own copy.
    #[serde(rename = "neoset.block.unlink")]
    BlockUnlink { parent: NodeId, edge: EdgeId },
    /// Puts blocks of one group into a new group.
    #[serde(rename = "neoset.block.group")]
    BlockGroup {
        parent: NodeId,
        edges: Vec<EdgeId>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        mode: Mode,
    },
    /// Takes a group apart: its blocks take its place.
    #[serde(rename = "neoset.block.ungroup")]
    BlockUngroup { parent: NodeId, edge: EdgeId },
    /// Swaps a block for a copy of another node, keeping its strength, blending and place.
    #[serde(rename = "neoset.block.replace")]
    BlockReplace { parent: NodeId, edge: EdgeId, source: NodeId },
    /// Puts a block, and everything inside it, back as its preset has it.
    #[serde(rename = "neoset.block.reset")]
    BlockReset { path: Vec<EdgeId> },
    /// Sets one setting of the one block at `path` (the path ids from the look down to it; empty
    /// for the look's own controls). No `setting` means its strength; no `value`, back to what the
    /// preset has.
    #[serde(rename = "neoset.block.value")]
    BlockValue {
        #[serde(default)]
        path: Vec<EdgeId>,
        #[serde(default)]
        setting: Option<String>,
        #[serde(default)]
        value: Option<Value>,
    },
    /// Sets a block's name, how it blends, where it applies, whether it is on, and (for a group)
    /// how its blocks combine.
    #[serde(rename = "neoset.block.set")]
    BlockSet {
        #[serde(default)]
        path: Vec<EdgeId>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        blend: Option<BlendMode>,
        /// `Some(None)` applies it everywhere.
        #[serde(default, with = "double_option", skip_serializing_if = "Option::is_none")]
        mask: Option<Option<Mask>>,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        mode: Option<Mode>,
    },
    /// Places a block on the node canvas.
    #[serde(rename = "neoset.block.place")]
    BlockPlace {
        parent: NodeId,
        edge: EdgeId,
        #[serde(default)]
        pos: Option<[f32; 2]>,
    },
    /// Gives a setting anywhere in the look a control of its own.
    #[serde(rename = "neoset.control.add")]
    ControlAdd {
        path: Vec<EdgeId>,
        #[serde(default)]
        setting: Option<String>,
        name: String,
        #[serde(default)]
        group: String,
    },
    /// Makes a setting follow an existing control as well.
    #[serde(rename = "neoset.control.attach")]
    ControlAttach {
        key: String,
        path: Vec<EdgeId>,
        #[serde(default)]
        setting: Option<String>,
    },
    /// Gives a setting that follows a control its own value again.
    #[serde(rename = "neoset.control.detach")]
    ControlDetach {
        path: Vec<EdgeId>,
        #[serde(default)]
        setting: Option<String>,
    },
    /// Sets how far a control moves a setting: its value at the control's lowest and highest.
    #[serde(rename = "neoset.control.range")]
    ControlRange {
        path: Vec<EdgeId>,
        #[serde(default)]
        setting: Option<String>,
        from: f64,
        to: f64,
        #[serde(default)]
        curve: Curve,
    },
    /// Renames a control, moves it to another group, or changes its place in the list.
    #[serde(rename = "neoset.control.set")]
    ControlSet {
        key: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        group: Option<String>,
        #[serde(default)]
        help: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Removes a control. What followed it keeps the value it has.
    #[serde(rename = "neoset.control.remove")]
    ControlRemove { key: String },
}

fn look() -> NodeId {
    LOOK.to_owned()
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
            Command::MacroValue { .. } => "neoset.macro.value",
            Command::LookOpen { .. } => "neoset.look.open",
            Command::LookNew { .. } => "neoset.look.new",
            Command::LookSave { .. } => "neoset.look.save",
            Command::LookReset {} => "neoset.look.reset",
            Command::LookReplace { .. } => "neoset.look.replace",
            Command::BlockAdd { .. } => "neoset.block.add",
            Command::BlockRemove { .. } => "neoset.block.remove",
            Command::BlockMove { .. } => "neoset.block.move",
            Command::BlockDuplicate { .. } => "neoset.block.duplicate",
            Command::BlockLink { .. } => "neoset.block.link",
            Command::BlockUnlink { .. } => "neoset.block.unlink",
            Command::BlockGroup { .. } => "neoset.block.group",
            Command::BlockUngroup { .. } => "neoset.block.ungroup",
            Command::BlockReplace { .. } => "neoset.block.replace",
            Command::BlockReset { .. } => "neoset.block.reset",
            Command::BlockValue { .. } => "neoset.block.value",
            Command::BlockSet { .. } => "neoset.block.set",
            Command::BlockPlace { .. } => "neoset.block.place",
            Command::ControlAdd { .. } => "neoset.control.add",
            Command::ControlAttach { .. } => "neoset.control.attach",
            Command::ControlDetach { .. } => "neoset.control.detach",
            Command::ControlRange { .. } => "neoset.control.range",
            Command::ControlSet { .. } => "neoset.control.set",
            Command::ControlRemove { .. } => "neoset.control.remove",
        }
    }

    /// Whether the command only moves things in the editor (not part of the look).
    pub fn is_layout_only(&self) -> bool {
        matches!(self, Command::NodeMove { .. } | Command::BlockPlace { .. })
    }

    /// Whether the command changes the look being worked on, and never the library.
    pub fn is_project(&self) -> bool {
        self.is_look() && !matches!(self, Command::LookSave { .. })
    }

    /// Whether the command is about the look being worked on.
    fn is_look(&self) -> bool {
        let id = self.id();
        ["neoset.look.", "neoset.block.", "neoset.control."].iter().any(|p| id.starts_with(p))
    }

    /// Runs the command. On error the graph is unchanged.
    pub fn apply(&self, g: &mut Graph) -> Result<Outcome> {
        if self.is_look() && !self.is_layout_only() {
            // These take several steps, so they work on a copy: all of them or none.
            let mut next = g.clone();
            let out = self.run(&mut next)?;
            *g = next;
            return Ok(out);
        }
        self.run(g)
    }

    fn run(&self, g: &mut Graph) -> Result<Outcome> {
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
            Command::MacroValue { id, key, value } => {
                project::set_macro_value(g, id, key, value)?;
                Ok(Outcome::default())
            }
            Command::LookOpen { id } => {
                project::open(g, id)?;
                Ok(Outcome { message: format!("Opened {}", name_of(g, id)), node: Some(LOOK.into()), edge: None })
            }
            Command::LookNew { name } => {
                project::start(g, name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("New look"))?;
                Ok(Outcome { message: "Started a new look".into(), node: Some(LOOK.into()), edge: None })
            }
            Command::LookSave { name, id, path, family, tags, description } => {
                let how = Save {
                    name: name.clone(),
                    id: id.clone(),
                    family: family.clone(),
                    tags: tags.clone(),
                    description: description.clone(),
                };
                let saved = project::save(g, path, &how)?;
                Ok(Outcome { message: format!("Saved {}", name.trim()), node: Some(saved), edge: None })
            }
            Command::LookReset {} => {
                let id =
                    project::origin(g).map(|n| n.id.clone()).ok_or_else(|| Error::Invalid("this look was started from scratch".into()))?;
                project::open(g, &id)?;
                Ok(Outcome { message: format!("Back to {}", name_of(g, &id)), node: Some(LOOK.into()), edge: None })
            }
            Command::LookReplace { nodes, title } => {
                project::restore(g, nodes.iter().cloned())?;
                let message = if title.trim().is_empty() { "Changed the look".into() } else { title.trim().to_owned() };
                Ok(Outcome { message, node: Some(LOOK.into()), edge: None })
            }
            Command::BlockAdd { source, parent, index, pos } => {
                let e = project::add(g, parent, source, *index)?;
                g.update_edge(parent, e, |e| e.pos = pos.filter(finite))?;
                Ok(Outcome { message: format!("Added {}", name_of(g, source)), edge: Some(e), node: None })
            }
            Command::BlockRemove { parent, edge } => {
                let name = use_name(g, parent, *edge);
                project::remove(g, parent, *edge)?;
                Ok(Outcome { message: format!("Removed {name}"), ..Outcome::default() })
            }
            Command::BlockMove { parent, edge, to, index } => {
                let name = use_name(g, parent, *edge);
                let e = project::relocate(g, parent, *edge, to, *index)?;
                let message = match (parent == to, to.as_str()) {
                    (true, _) => format!("Moved {name}"),
                    (_, project::LOOSE) => format!("Put {name} aside"),
                    (_, LOOK) if parent == project::LOOSE => format!("Connected {name}"),
                    _ => format!("Moved {name} into {}", name_of(g, to)),
                };
                Ok(Outcome { message, edge: Some(e), node: None })
            }
            Command::BlockDuplicate { parent, edge } => {
                let e = project::duplicate(g, parent, *edge)?;
                Ok(Outcome { message: format!("Duplicated {}", use_name(g, parent, *edge)), edge: Some(e), node: None })
            }
            Command::BlockLink { parent, edge, to, index } => {
                let e = project::link(g, parent, *edge, to, *index)?;
                Ok(Outcome { message: format!("{} is now used in {} too", use_name(g, to, e), name_of(g, to)), edge: Some(e), node: None })
            }
            Command::BlockUnlink { parent, edge } => {
                project::unlink(g, parent, *edge)?;
                Ok(Outcome { message: format!("{} is its own copy now", use_name(g, parent, *edge)), edge: Some(*edge), node: None })
            }
            Command::BlockGroup { parent, edges, name, mode } => {
                let name = name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Group");
                let e = project::group(g, parent, edges, name, *mode)?;
                Ok(Outcome { message: format!("Grouped {} blocks", edges.len()), edge: Some(e), node: None })
            }
            Command::BlockUngroup { parent, edge } => {
                let name = use_name(g, parent, *edge);
                let all = project::ungroup(g, parent, *edge)?;
                Ok(Outcome { message: format!("Took {name} apart"), edge: all.first().copied(), node: None })
            }
            Command::BlockReplace { parent, edge, source } => {
                let was = use_name(g, parent, *edge);
                project::replace(g, parent, *edge, source)?;
                Ok(Outcome { message: format!("Swapped {was} for {}", name_of(g, source)), edge: Some(*edge), node: None })
            }
            Command::BlockReset { path } => {
                project::reset(g, path)?;
                let name = project::locate(g, path).map(|p| p.name().to_owned()).unwrap_or_default();
                Ok(Outcome { message: format!("{name} is back as it was"), ..Outcome::default() })
            }
            Command::BlockValue { path, setting, value } => {
                let setting = setting.as_deref();
                let value = match value {
                    Some(v) => v.clone(),
                    None => project::original_value(g, path, setting)
                        .or_else(|| project::setting_spec(g, path, setting).map(|s| s.default_value()))
                        .ok_or_else(|| Error::Invalid("there is no such setting".into()))?,
                };
                project::set_value(g, path, setting, &value)?;
                Ok(Outcome::default())
            }
            Command::BlockSet { path, name, blend, mask, enabled, mode } => {
                let (parent, edge) = project::edge_at(g, path).ok_or(Error::NoEdge(path.last().copied().unwrap_or(0)))?;
                let source = g.edge(&parent, edge).map(|e| e.source.clone()).ok_or(Error::NoEdge(edge))?;
                let genesis = g.node(&source).is_some_and(Node::is_genesis);
                if let Some(x) = name.as_deref().map(str::trim) {
                    if x.is_empty() || x.chars().count() > 96 {
                        return Err(Error::Invalid("a name needs 1-96 characters".into()));
                    }
                    if genesis {
                        g.update_edge(&parent, edge, |e| e.label = Some(x.to_owned()))?;
                    } else if let Some(n) = g.node_mut(&source) {
                        x.clone_into(&mut n.name);
                    }
                }
                if let (Some(m), Some(NodeKind::Composite { mode: slot, .. })) = (mode, g.node_mut(&source).map(|n| &mut n.kind)) {
                    *slot = *m;
                }
                g.update_edge(&parent, edge, |e| {
                    if let Some(b) = blend {
                        e.blend = *b;
                    }
                    if let Some(m) = mask {
                        e.mask = *m;
                    }
                    if let Some(x) = enabled {
                        e.enabled = *x;
                    }
                })?;
                let message = enabled.map_or_else(String::new, |on| {
                    format!(
                        "{} is {}",
                        if path.is_empty() { name_of(g, LOOK) } else { use_name(g, &parent, edge) },
                        if on { "on" } else { "off" }
                    )
                });
                Ok(Outcome { message, ..Outcome::default() })
            }
            Command::BlockPlace { parent, edge, pos } => {
                g.update_edge(parent, *edge, |e| e.pos = pos.filter(finite))?;
                Ok(Outcome::default())
            }
            Command::ControlAdd { path, setting, name, group } => {
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 96 {
                    return Err(Error::Invalid("a name needs 1-96 characters".into()));
                }
                let before = g.node(LOOK).map(|n| n.settings().len());
                controls::expose(g, path, setting.as_deref(), name, group)?;
                let new = g.node(LOOK).map(|n| n.settings().len()) != before;
                let message = if new { format!("{name} is a control now") } else { "That already has a control".into() };
                Ok(Outcome { message, ..Outcome::default() })
            }
            Command::ControlAttach { key, path, setting } => {
                controls::attach(g, key, path, setting.as_deref())?;
                Ok(Outcome { message: format!("{} moves that too now", control_name(g, key)), ..Outcome::default() })
            }
            Command::ControlDetach { path, setting } => {
                controls::detach(g, path, setting.as_deref())?;
                Ok(Outcome { message: "It has its own value now".into(), ..Outcome::default() })
            }
            Command::ControlRange { path, setting, from, to, curve } => {
                controls::set_range(g, path, setting.as_deref(), *from, *to, *curve)?;
                Ok(Outcome::default())
            }
            Command::ControlSet { key, name, group, help, index } => {
                let mut macros = g.node(LOOK).map(|n| n.settings().to_vec()).unwrap_or_default();
                let at = macros.iter().position(|m| &m.key == key).ok_or_else(|| Error::NoMacro(key.clone()))?;
                let mut m = macros.remove(at);
                if let Some(x) = name.as_deref().map(str::trim) {
                    if x.is_empty() || x.chars().count() > 96 {
                        return Err(Error::Invalid("a name needs 1-96 characters".into()));
                    }
                    x.clone_into(&mut m.name);
                }
                if let Some(x) = group {
                    x.clone_into(&mut m.group);
                }
                if let Some(x) = help {
                    x.clone_into(&mut m.help);
                }
                let message = format!("Updated {}", m.name);
                macros.insert(index.unwrap_or(at).min(macros.len()), m);
                g.set_macros(LOOK, macros)?;
                Ok(Outcome { message, ..Outcome::default() })
            }
            Command::ControlRemove { key } => {
                let name = control_name(g, key);
                controls::remove(g, key)?;
                Ok(Outcome { message: format!("Removed the control {name}"), ..Outcome::default() })
            }
        }
    }
}

fn finite(p: &[f32; 2]) -> bool {
    p.iter().all(|v| v.is_finite())
}

fn control_name(g: &Graph, key: &str) -> String {
    g.node(LOOK).and_then(|n| n.settings().iter().find(|m| m.key == key)).map_or_else(|| key.to_owned(), |m| m.name.clone())
}

fn use_name(g: &Graph, parent: &str, edge: EdgeId) -> String {
    g.edge(parent, edge).and_then(|e| g.node(&e.source).map(|n| project::block_name(e, n).to_owned())).unwrap_or_default()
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
    fn a_look_is_built_from_scratch_and_saved_by_commands_alone() {
        let mut g = crate::stock::graph().expect("stock");
        let run = |g: &mut Graph, json: &str| -> Outcome {
            let c: Command = serde_json::from_str(json).expect("parse");
            let back: Command = serde_json::from_str(&serde_json::to_string(&c).expect("write")).expect("read back");
            assert_eq!(back, c);
            c.apply(g).expect("apply")
        };
        run(&mut g, r#"{"command": "neoset.look.new", "name": "Night"}"#);
        let blur = run(&mut g, r#"{"command": "neoset.block.add", "source": "g.blur"}"#).edge.expect("edge");
        let neon = run(&mut g, r#"{"command": "neoset.block.add", "source": "c.neon_tubes"}"#).edge.expect("edge");
        run(&mut g, &format!(r#"{{"command": "neoset.block.value", "path": [{blur}], "setting": "radius", "value": 9}}"#));
        run(&mut g, &format!(r#"{{"command": "neoset.control.add", "path": [{blur}], "setting": "radius", "name": "Softness"}}"#));
        run(&mut g, r#"{"command": "neoset.block.value", "setting": "softness", "value": 12}"#);
        run(
            &mut g,
            &format!(r#"{{"command": "neoset.block.set", "path": [{neon}], "name": "Tubes", "blend": "screen", "enabled": false}}"#),
        );
        assert_eq!(project::value_at(&g, &[blur], Some("radius")), Some(Value::Num(12.0)));
        assert_eq!(project::locate(&g, &[neon]).map(|p| (p.name().to_owned(), p.edge.enabled)), Some(("Tubes".into(), false)));
        let id = run(&mut g, r#"{"command": "neoset.look.save", "name": "Night"}"#).node.expect("saved");
        g.validate().expect("valid");
        assert_eq!(g.node(&id).map(|n| n.settings().len()), Some(1));
        // A failed command changes nothing.
        let before = g.clone();
        let bad = Command::BlockMove { parent: LOOK.into(), edge: 999_999, to: project::LOOSE.into(), index: None };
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
