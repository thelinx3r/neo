//! The action registry: everything the studio can do from a menu, a shortcut or the command
//! palette, with a stable id, an English label (the translation key) and its shortcut.
//!
//! Menus, the palette and the shortcut handler all read this one table, so an action is never
//! reachable one way and missing another.

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

use crate::samples::Sample;
use crate::workspace::{Pane, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    // Files
    NewLook,
    Open,
    SaveProject,
    SaveProjectAs,
    SavePreset,
    UpdatePreset,
    OpenImage,
    /// Work on a picture that comes with the studio.
    Sample(Sample),
    ExportPng,
    ExportBundle,
    ExportPlugin,
    ExportPluginPack,
    ImportPresets,
    ExportPresets,
    ResetLibrary,
    // The look
    Undo,
    Redo,
    AddBlock,
    ToggleBlock,
    Duplicate,
    Delete,
    Group,
    GroupParallel,
    Ungroup,
    ResetBlock,
    ResetLook,
    NewControl,
    Vary,
    Deselect,
    // NeoAgent
    AskAgent,
    ThreeDirections,
    // Seeing
    ToggleCompare,
    FitView,
    ActualSize,
    KeepLit,
    /// Take out the brush that puts the subject right, or put it away.
    EditSubject,
    /// Look for the subject of every picture without being asked, or stop doing so.
    FindSubject,
    /// Choose how the subject is found.
    Finders,
    TidyNodes,
    Show(Pane),
    Switch(Workspace),
    ResetWorkspace,
    SwitchBrightness,
    LiveHover,
    FocusSearch,
    CommandPalette,
    StartScreen,
    Tour,
    Shortcuts,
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
const NONE: Modifiers = Modifiers::NONE;

const fn key(modifiers: Modifiers, key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(modifiers, key))
}

impl Action {
    pub const ALL: [Action; 72] = [
        Action::NewLook,
        Action::Open,
        Action::SaveProject,
        Action::SaveProjectAs,
        Action::SavePreset,
        Action::UpdatePreset,
        Action::OpenImage,
        Action::Sample(Sample::Hornbill),
        Action::Sample(Sample::Cheetah),
        Action::Sample(Sample::Flamingos),
        Action::Sample(Sample::Peacock),
        Action::Sample(Sample::Scene),
        Action::Sample(Sample::Chart),
        Action::ExportPng,
        Action::ExportBundle,
        Action::ExportPlugin,
        Action::ExportPluginPack,
        Action::ImportPresets,
        Action::ExportPresets,
        Action::ResetLibrary,
        Action::Undo,
        Action::Redo,
        Action::AddBlock,
        Action::ToggleBlock,
        Action::Duplicate,
        Action::Delete,
        Action::Group,
        Action::GroupParallel,
        Action::Ungroup,
        Action::ResetBlock,
        Action::ResetLook,
        Action::NewControl,
        Action::Vary,
        Action::Deselect,
        Action::AskAgent,
        Action::ThreeDirections,
        Action::ToggleCompare,
        Action::FitView,
        Action::ActualSize,
        Action::KeepLit,
        Action::EditSubject,
        Action::FindSubject,
        Action::Finders,
        Action::TidyNodes,
        Action::Show(Pane::Library),
        Action::Show(Pane::Picture),
        Action::Show(Pane::Controls),
        Action::Show(Pane::Inspector),
        Action::Show(Pane::Steps),
        Action::Show(Pane::Blocks),
        Action::Show(Pane::Nodes),
        Action::Show(Pane::Timeline),
        Action::Show(Pane::Map),
        Action::Show(Pane::Agent),
        Action::Show(Pane::Explore),
        Action::Show(Pane::Blend),
        Action::Show(Pane::Watch),
        Action::Switch(Workspace::Simple),
        Action::Switch(Workspace::Explore),
        Action::Switch(Workspace::Blend),
        Action::Switch(Workspace::Build),
        Action::Switch(Workspace::Watch),
        Action::Switch(Workspace::Overview),
        Action::ResetWorkspace,
        Action::SwitchBrightness,
        Action::LiveHover,
        Action::FocusSearch,
        Action::CommandPalette,
        Action::StartScreen,
        Action::Tour,
        Action::Shortcuts,
        Action::About,
    ];

    /// Whether the action is a plain key that belongs to a text field while someone types.
    pub fn yields_to_typing(self) -> bool {
        matches!(self, Action::Undo | Action::Redo | Action::Duplicate)
            || self.info().shortcut.is_some_and(|s| s.modifiers.is_none() && !matches!(s.logical_key, Key::F1))
    }

    pub fn info(self) -> ActionInfo {
        let (id, label, help, shortcut) = match self {
            Action::NewLook => (
                "neoset.studio.look_new",
                "Start from Scratch",
                "An empty look to build yourself (the old one stays on the timeline)",
                key(CMD, Key::N),
            ),
            Action::Open => ("neoset.studio.open", "Open…", "Open a NeoSet project, a picture, or a file of presets", key(CMD, Key::O)),
            Action::SaveProject => (
                "neoset.studio.project_save",
                "Save Project",
                "Keep this look with its whole timeline in a file, to carry on later",
                key(CMD, Key::S),
            ),
            Action::SaveProjectAs => {
                ("neoset.studio.project_save_as", "Save Project As…", "Save the project to a new file", key(CMD_SHIFT, Key::S))
            }
            Action::SavePreset => (
                "neoset.studio.preset_save",
                "Save as Preset…",
                "Add this look to your library, to use on any picture",
                key(CMD_SHIFT, Key::P),
            ),
            Action::UpdatePreset => {
                ("neoset.studio.preset_update", "Update My Preset", "Save the changes into the preset of yours this look comes from", None)
            }
            Action::OpenImage => ("neoset.studio.picture_open", "Open Picture…", "Work on a picture of your own", key(CMD_SHIFT, Key::O)),
            Action::Sample(Sample::Cheetah) => {
                ("neoset.studio.picture_cheetah", "Cheetah", "Work on the built-in photo of a cheetah", None)
            }
            Action::Sample(Sample::Hornbill) => {
                ("neoset.studio.picture_hornbill", "Hornbill", "Work on the built-in photo of a hornbill", None)
            }
            Action::Sample(Sample::Flamingos) => {
                ("neoset.studio.picture_flamingos", "Flamingos", "Work on the built-in photo of flamingos in the snow", None)
            }
            Action::Sample(Sample::Peacock) => {
                ("neoset.studio.picture_peacock", "Peacock", "Work on the built-in photo of a peacock", None)
            }
            Action::Sample(Sample::Scene) => ("neoset.studio.picture_scene", "Drawn Scene", "Work on the built-in drawn scene", None),
            Action::Sample(Sample::Chart) => ("neoset.studio.picture_chart", "Test Chart", "Work on a chart of colours and tones", None),
            Action::ExportPng => {
                ("neoset.studio.export_picture", "Export Picture…", "Render the picture at full size and save it", key(CMD, Key::E))
            }
            Action::ExportBundle => {
                ("neoset.studio.export_look", "Share this Look…", "Save the look as a small file that others can add to their NeoSet", None)
            }
            Action::ExportPlugin => (
                "neoset.studio.export_plugin",
                "Export PhotoCraft Plug-in…",
                "Make a PhotoCraft filter plug-in (.wasm) of this look",
                key(CMD_SHIFT, Key::E),
            ),
            Action::ExportPluginPack => (
                "neoset.studio.export_plugin_pack",
                "Export All Presets for PhotoCraft…",
                "Make a PhotoCraft filter of every preset, in one folder PhotoCraft loads all at once",
                None,
            ),
            Action::ImportPresets => {
                ("neoset.studio.library_import", "Add Presets from a File…", "Add the presets of a .neodag.json file to your library", None)
            }
            Action::ExportPresets => {
                ("neoset.studio.library_export", "Save My Presets to a File…", "Everything of your own in the library, in one file", None)
            }
            Action::ResetLibrary => (
                "neoset.studio.library_reset",
                "Put the Built-in Presets Back",
                "Undo every change made to built-in presets, blocks and effects (your own presets stay)",
                None,
            ),
            Action::Undo => ("neoset.studio.undo", "Undo", "Take back the last change", key(CMD, Key::Z)),
            Action::Redo => ("neoset.studio.redo", "Redo", "Do the change you took back again", key(CMD_SHIFT, Key::Z)),
            Action::AddBlock => (
                "neoset.studio.block_add",
                "Add a Block…",
                "Choose an effect, a block or a whole preset to add to your look",
                key(CMD_SHIFT, Key::A),
            ),
            Action::ToggleBlock => {
                ("neoset.studio.block_toggle", "Switch On or Off", "Switch the selected block off, or on again", key(CMD, Key::H))
            }
            Action::Duplicate => ("neoset.studio.block_duplicate", "Duplicate", "Copy the selected block next to itself", key(CMD, Key::D)),
            Action::Delete => ("neoset.studio.block_delete", "Delete", "Take the selected blocks out of the look", key(NONE, Key::Delete)),
            Action::Group => {
                ("neoset.studio.block_group", "Group", "Put the selected blocks into a group that works as one", key(CMD, Key::G))
            }
            Action::GroupParallel => (
                "neoset.studio.block_group_parallel",
                "Group in Parallel",
                "Run the selected blocks side by side on the same picture and blend the results",
                None,
            ),
            Action::Ungroup => (
                "neoset.studio.block_ungroup",
                "Take Group Apart",
                "Put the blocks of a group back where the group was",
                key(CMD_SHIFT, Key::G),
            ),
            Action::ResetBlock => ("neoset.studio.block_reset", "Reset Block", "Put the selected block back as it was", key(CMD, Key::R)),
            Action::ResetLook => {
                ("neoset.studio.look_reset", "Reset the Whole Look", "Put everything back as the preset has it", key(CMD_SHIFT, Key::R))
            }
            Action::NewControl => {
                ("neoset.studio.control_new", "New Control…", "Make a slider of your own for any setting of the look", None)
            }
            Action::Vary => (
                "neoset.studio.look_vary",
                "Surprise Me",
                "Nudge the controls at random for a fresh take (Undo brings the old one back)",
                None,
            ),
            Action::Deselect => ("neoset.studio.deselect", "Select Nothing", "Let go of the selected block", key(NONE, Key::Escape)),
            Action::ToggleCompare => {
                ("neoset.studio.compare", "Compare", "Split the picture into before and after", key(CMD, Key::Backslash))
            }
            Action::FitView => ("neoset.studio.fit", "Fit in View", "Fit the picture and the diagrams in their views", key(CMD, Key::Num0)),
            Action::ActualSize => {
                ("neoset.studio.actual_size", "Actual Size", "Show every pixel of the picture", key(CMD_SHIFT, Key::Num0))
            }
            Action::KeepLit => (
                "neoset.studio.keep_lit",
                "Light Up What It Changes",
                "Show which parts of the picture the selected block changes",
                key(CMD, Key::L),
            ),
            Action::AskAgent => (
                "neoset.studio.agent_ask",
                "Ask NeoAgent…",
                "Say what your picture should become, or what to change, in your own words",
                key(CMD, Key::J),
            ),
            Action::ThreeDirections => (
                "neoset.studio.agent_directions",
                "Three Directions for This Photo",
                "NeoAgent makes three quite different looks for your photo to choose from",
                key(CMD_SHIFT, Key::J),
            ),
            Action::EditSubject => (
                "neoset.studio.subject_edit",
                "Subject Brush",
                "See what counts as the subject of your picture, and put it right with a brush",
                key(CMD, Key::B),
            ),
            Action::FindSubject => (
                "neoset.studio.subject_find",
                "Find the Subject by Itself",
                "Every picture you open is searched for its subject, for the effects that work around it",
                None,
            ),
            Action::Finders => (
                "neoset.studio.subject_finders",
                "How the Subject Is Found…",
                "Choose between the instant finder and the precise ones, a free download",
                None,
            ),
            Action::TidyNodes => ("neoset.studio.nodes_tidy", "Tidy Up the Nodes", "Arrange the nodes neatly again", None),
            // It has a key of its own, which puts the cursor into its box as well.
            Action::Show(p @ Pane::Agent) => ("neoset.studio.view_agent", p.label(), p.explain(), None),
            Action::Show(p) => {
                let (id, with, k) = match p {
                    Pane::Library => ("neoset.studio.view_library", CMD, Key::Num1),
                    Pane::Picture => ("neoset.studio.view_picture", CMD, Key::Num2),
                    Pane::Controls => ("neoset.studio.view_controls", CMD, Key::Num3),
                    Pane::Inspector => ("neoset.studio.view_inspector", CMD, Key::Num4),
                    Pane::Steps => ("neoset.studio.view_steps", CMD, Key::Num5),
                    Pane::Blocks => ("neoset.studio.view_blocks", CMD, Key::Num6),
                    Pane::Nodes => ("neoset.studio.view_nodes", CMD, Key::Num7),
                    Pane::Timeline => ("neoset.studio.view_timeline", CMD, Key::Num8),
                    Pane::Map | Pane::Agent => ("neoset.studio.view_map", CMD, Key::Num9),
                    Pane::Explore => ("neoset.studio.view_explore", CMD_SHIFT, Key::X),
                    Pane::Blend => ("neoset.studio.view_blend", CMD_SHIFT, Key::B),
                    Pane::Watch => ("neoset.studio.view_watch", CMD_SHIFT, Key::W),
                };
                (id, p.label(), p.explain(), key(with, k))
            }
            Action::Switch(w) => {
                let id = match w {
                    Workspace::Simple => "neoset.studio.workspace_simple",
                    Workspace::Explore => "neoset.studio.workspace_explore",
                    Workspace::Blend => "neoset.studio.workspace_blend",
                    Workspace::Build => "neoset.studio.workspace_build",
                    Workspace::Watch => "neoset.studio.workspace_watch",
                    Workspace::Overview => "neoset.studio.workspace_overview",
                };
                (id, w.label(), w.explain(), None)
            }
            Action::ResetWorkspace => {
                ("neoset.studio.workspace_reset", "Reset This Workspace", "Put every view back where it was at first", None)
            }
            Action::SwitchBrightness => ("neoset.studio.brightness", "Switch Interface Brightness", "Dark or medium grey", None),
            Action::LiveHover => (
                "neoset.studio.live_hover",
                "Try Presets by Pointing",
                "Pointing at something in the library shows it on your picture straight away",
                None,
            ),
            Action::FocusSearch => ("neoset.studio.search", "Search the Library", "Find a preset, a block or an effect", key(CMD, Key::F)),
            Action::CommandPalette => {
                ("neoset.studio.palette", "Find Anything…", "Run any action or open any preset by typing", key(CMD, Key::K))
            }
            Action::StartScreen => ("neoset.studio.start", "Start Screen", "Ways to begin", None),
            Action::Tour => {
                ("neoset.studio.tour", "Show Me Around", "A short tour of the window, with something small to try at each stop", None)
            }
            Action::Shortcuts => ("neoset.studio.shortcuts", "Keyboard and Mouse", "Every shortcut on one page", key(NONE, Key::F1)),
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

    #[test]
    fn every_view_and_workspace_can_be_reached() {
        for p in Pane::ALL {
            assert!(Action::ALL.contains(&Action::Show(p)), "{p:?}");
        }
        for w in Workspace::ALL {
            assert!(Action::ALL.contains(&Action::Switch(w)), "{w:?}");
        }
    }
}
