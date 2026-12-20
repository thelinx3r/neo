//! The action registry: everything the studio can do from a menu, a shortcut or the command
//! palette, with a stable id, an English label (the translation key) and its shortcut.
//!
//! Menus, the palette and the shortcut handler all read this one table, so an action is never
//! reachable one way and missing another.

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    NewDocument,
    Open,
    Save,
    SaveAs,
    OpenImage,
    SampleScene,
    SampleChart,
    ExportPng,
    ExportBundle,
    ExportPlugin,
    ExportPluginPack,
    Undo,
    Redo,
    NewNode,
    DuplicateNode,
    DeleteNode,
    BlendMarked,
    ClearMarks,
    PinPreview,
    ToggleCompare,
    ShowGraph,
    ShowStack,
    ShowLibrary,
    ShowAgent,
    FocusSearch,
    FitView,
    SwitchBrightness,
    CommandPalette,
    About,
}

/// How an action is shown and reached.
#[derive(Clone, Copy, Debug)]
pub struct ActionInfo {
    /// Stable id (`neoset.studio.*`), for scripting and key maps.
    pub id: &'static str,
    /// English label, the translation key.
    pub label: &'static str,
    /// One line shown on hover and in the palette.
    pub help: &'static str,
    pub shortcut: Option<KeyboardShortcut>,
}

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };

const fn key(modifiers: Modifiers, key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(modifiers, key))
}

impl Action {
    pub const ALL: [Action; 29] = [
        Action::NewDocument,
        Action::Open,
        Action::Save,
        Action::SaveAs,
        Action::OpenImage,
        Action::SampleScene,
        Action::SampleChart,
        Action::ExportPng,
        Action::ExportBundle,
        Action::ExportPlugin,
        Action::ExportPluginPack,
        Action::Undo,
        Action::Redo,
        Action::NewNode,
        Action::DuplicateNode,
        Action::DeleteNode,
        Action::BlendMarked,
        Action::ClearMarks,
        Action::PinPreview,
        Action::ToggleCompare,
        Action::ShowGraph,
        Action::ShowStack,
        Action::ShowLibrary,
        Action::ShowAgent,
        Action::FocusSearch,
        Action::FitView,
        Action::SwitchBrightness,
        Action::CommandPalette,
        Action::About,
    ];

    pub fn info(self) -> ActionInfo {
        let (id, label, help, shortcut) = match self {
            Action::NewDocument => ("neoset.studio.new", "New from Stock NeoDAG", "Start again from the stock library", key(CMD, Key::N)),
            Action::Open => ("neoset.studio.open", "Open NeoDAG…", "Open a .neodag.json file", key(CMD, Key::O)),
            Action::Save => ("neoset.studio.save", "Save", "Save the NeoDAG", key(CMD, Key::S)),
            Action::SaveAs => ("neoset.studio.save_as", "Save As…", "Save the NeoDAG to a new file", key(CMD_SHIFT, Key::S)),
            Action::OpenImage => ("neoset.studio.open_image", "Open Picture…", "Preview on your own picture", key(CMD_SHIFT, Key::O)),
            Action::SampleScene => ("neoset.studio.sample_scene", "Sample Scene", "Preview on the built-in scene", None),
            Action::SampleChart => ("neoset.studio.sample_chart", "Test Chart", "Preview on a colour and tone chart", None),
            Action::ExportPng => {
                ("neoset.studio.export_png", "Export Picture…", "Render the picture at full size and save it", key(CMD, Key::E))
            }
            Action::ExportBundle => {
                ("neoset.studio.export_bundle", "Share Node…", "Save the selected node with everything it is built from", None)
            }
            Action::ExportPlugin => (
                "neoset.studio.export_plugin",
                "Export PhotoCraft Plug-in…",
                "Make a PhotoCraft filter plug-in (.wasm) of the selected node",
                key(CMD_SHIFT, Key::E),
            ),
            Action::ExportPluginPack => (
                "neoset.studio.export_plugin_pack",
                "Export PhotoCraft Plug-in Pack…",
                "Make a PhotoCraft filter of every look and signature, in one folder PhotoCraft loads all at once",
                None,
            ),
            Action::Undo => ("neoset.studio.undo", "Undo", "Undo the last change", key(CMD, Key::Z)),
            Action::Redo => ("neoset.studio.redo", "Redo", "Redo the change you undid", key(CMD_SHIFT, Key::Z)),
            Action::NewNode => ("neoset.studio.node_new", "New Node", "Create an empty node and select it", key(CMD_SHIFT, Key::N)),
            Action::DuplicateNode => {
                ("neoset.studio.node_duplicate", "Duplicate Node", "Copy the selected node to edit freely", key(CMD, Key::D))
            }
            Action::DeleteNode => ("neoset.studio.node_delete", "Delete Node", "Delete the selected node and the paths that use it", None),
            Action::BlendMarked => (
                "neoset.studio.node_blend",
                "Blend Marked Nodes",
                "Make a new node that blends the marked nodes (mark with Ctrl-click)",
                key(CMD, Key::B),
            ),
            Action::ClearMarks => ("neoset.studio.marks_clear", "Clear Marks", "Unmark every node", None),
            Action::PinPreview => {
                ("neoset.studio.preview_pin", "Pin Preview", "Keep previewing this node while you edit others", key(CMD, Key::P))
            }
            Action::ToggleCompare => {
                ("neoset.studio.compare", "Before / After", "Split the preview into before and after", key(CMD, Key::Backslash))
            }
            Action::ShowGraph => ("neoset.studio.view_graph", "Graph", "Show the NeoDAG graph", key(CMD, Key::Num1)),
            Action::ShowStack => ("neoset.studio.view_stack", "Stack", "Show the selected node as a stack of blocks", key(CMD, Key::Num2)),
            Action::ShowLibrary => ("neoset.studio.view_library", "Library", "Show the node library", key(CMD, Key::Num3)),
            Action::ShowAgent => {
                ("neoset.studio.view_agent", "NeoAgent", "Describe a look or show a reference picture", key(CMD, Key::Num4))
            }
            Action::FocusSearch => ("neoset.studio.search", "Find Node", "Search the library", key(CMD, Key::F)),
            Action::FitView => ("neoset.studio.fit", "Fit View", "Fit the graph or stack in view", key(CMD, Key::Num0)),
            Action::SwitchBrightness => (
                "neoset.studio.brightness",
                "Switch Interface Brightness",
                "Switch between PhotoCraft's Medium Gray and Dark interface",
                None,
            ),
            Action::CommandPalette => ("neoset.studio.palette", "Command Palette", "Run any action or jump to any node", key(CMD, Key::K)),
            Action::About => ("neoset.studio.about", "About NeoSet", "Version and credits", None),
        };
        ActionInfo { id, label, help, shortcut }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn ids_and_shortcuts_are_unique() {
        let ids: BTreeSet<&str> = Action::ALL.iter().map(|a| a.info().id).collect();
        assert_eq!(ids.len(), Action::ALL.len());
        let keys: Vec<KeyboardShortcut> = Action::ALL.iter().filter_map(|a| a.info().shortcut).collect();
        for (i, k) in keys.iter().enumerate() {
            assert!(!keys[i + 1..].contains(k), "{k:?} is used twice");
        }
        assert!(Action::ALL.iter().all(|a| a.info().id.starts_with("neoset.studio.")));
    }
}
