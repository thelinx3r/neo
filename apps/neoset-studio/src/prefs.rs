//! What the studio remembers between runs: the person's settings and workspace layouts, their
//! own presets, and the look they were working on.
//!
//! Settings live in the person's settings folder (`$XDG_CONFIG_HOME/neoset`, `~/.config/neoset`,
//! `%APPDATA%\neoset` or `~/Library/Application Support/neoset`); presets and the last session in
//! the matching data folder (`$XDG_DATA_HOME/neoset`, `~/.local/share/neoset`, …).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::Brightness;
use crate::workspace::{Layout, Workspace};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// The interface brightness, by its key ("medium" or "dark").
    pub brightness: String,
    pub workspace: Workspace,
    /// The person's own arrangement of each workspace they changed.
    #[serde(with = "layouts")]
    pub layouts: BTreeMap<Workspace, Layout>,
    /// Library nodes marked with a star.
    pub favourites: Vec<String>,
    /// Whether the start screen shows when the studio opens.
    pub welcome: bool,
    /// Whether pointing at a library item shows it on the picture.
    pub live_hover: bool,
    /// Whether the tour was seen, or sent away.
    pub toured: bool,
    /// Whether the subject of a picture is looked for without being asked.
    pub find_subject: bool,
    pub subject_finder: neosubject::Method,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            brightness: Brightness::default().key().to_owned(),
            workspace: Workspace::default(),
            layouts: BTreeMap::new(),
            favourites: Vec::new(),
            welcome: true,
            live_hover: true,
            toured: false,
            find_subject: true,
            subject_finder: neosubject::Method::default(),
        }
    }
}

/// Layouts in the settings file. One that cannot be used is left out, not the whole file.
mod layouts {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::Error as _};
    use serde_json::Value;

    use crate::workspace::{Layout, Workspace, is_sound};

    pub fn serialize<S: Serializer>(layouts: &BTreeMap<Workspace, Layout>, s: S) -> Result<S::Ok, S::Error> {
        let mut out: BTreeMap<Workspace, Value> = BTreeMap::new();
        for (w, l) in layouts {
            let mut v = serde_json::to_value(l).map_err(S::Error::custom)?;
            place(&mut v);
            out.insert(*w, v);
        }
        out.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<Workspace, Layout>, D::Error> {
        let raw: BTreeMap<Workspace, Value> = BTreeMap::deserialize(d)?;
        Ok(raw.into_iter().filter_map(|(w, v)| Some((w, serde_json::from_value::<Layout>(v).ok().filter(is_sound)?))).collect())
    }

    /// A view that was never drawn stands "nowhere", at infinity, which JSON has no number for.
    /// The next frame places every view anew, so any number will do.
    fn place(v: &mut Value) {
        match v {
            Value::Object(o) => {
                let point = o.len() == 2 && o.contains_key("x") && o.contains_key("y");
                for v in o.values_mut() {
                    if point && v.is_null() {
                        *v = Value::from(0.0);
                    }
                    place(v);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(place),
            _ => {}
        }
    }
}

impl Prefs {
    pub fn brightness(&self) -> Brightness {
        Brightness::from_key(&self.brightness).unwrap_or_default()
    }

    /// The saved settings, or the defaults when there are none (or they cannot be read).
    pub fn load(home: &Home) -> Self {
        home.settings().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Saves the settings.
    pub fn save(&self, home: &Home) -> Result<(), String> {
        let Some(path) = home.settings() else { return Ok(()) };
        write(&path, &serde_json::to_string_pretty(self).map_err(|e| e.to_string())?)
    }
}

/// Where the studio keeps what is the person's: the settings, their library and the last look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Home {
    /// The usual places of the system (nowhere when `NEOSET_NO_PREFS` is set).
    #[default]
    Usual,
    /// All of it in this folder.
    Folder(PathBuf),
    /// Nothing is read and nothing is kept.
    Nowhere,
}

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

impl Home {
    /// The file `name`, under the folder of `var` or else `rest` of the home folder.
    fn file(&self, var: &str, rest: &str, name: &str) -> Option<PathBuf> {
        let dir = match self {
            Home::Folder(dir) => return Some(dir.join(name)),
            Home::Nowhere => return None,
            Home::Usual if env("NEOSET_NO_PREFS").is_some() => return None,
            Home::Usual if cfg!(windows) => env("APPDATA")?,
            Home::Usual if cfg!(target_os = "macos") => env("HOME")?.join("Library/Application Support"),
            Home::Usual => env(var).or_else(|| env("HOME").map(|h| h.join(rest)))?,
        };
        Some(dir.join("neoset").join(name))
    }

    fn settings(&self) -> Option<PathBuf> {
        self.file("XDG_CONFIG_HOME", ".config", "studio.json")
    }

    /// What NeoAgent remembers (never a key).
    pub fn agent(&self) -> Option<PathBuf> {
        self.file("XDG_CONFIG_HOME", ".config", "neoagent.json")
    }

    /// The person's own presets, and stock nodes they changed.
    pub fn library(&self) -> Option<PathBuf> {
        self.file("XDG_DATA_HOME", ".local/share", "library.neodag.json")
    }

    /// The look being worked on when the studio last closed, with its timeline.
    pub fn session(&self) -> Option<PathBuf> {
        self.file("XDG_DATA_HOME", ".local/share", "last-session.neoset")
    }
}

/// Writes a file whole or not at all: a full disk or a crash never leaves half of it.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, text).map_err(|e| e.to_string())?;
    std::fs::rename(&part, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_an_older_version_still_load() {
        let p: Prefs = serde_json::from_str(r#"{"brightness": "medium"}"#).expect("read");
        assert_eq!(p.brightness(), Brightness::MediumGray);
        assert!(p.welcome && p.layouts.is_empty());
    }

    #[test]
    fn a_layout_survives_the_settings_file_and_a_broken_one_is_left_out() {
        use crate::workspace::{Pane, hide, is_shown};
        let mut p = Prefs::default();
        let mut l = Workspace::Build.layout();
        hide(&mut l, Pane::Timeline);
        p.layouts.insert(Workspace::Build, l);
        let text = serde_json::to_string(&p).expect("write");
        let back: Prefs = serde_json::from_str(&text).expect("read");
        let l = &back.layouts[&Workspace::Build];
        assert!(!is_shown(l, Pane::Timeline) && is_shown(l, Pane::Nodes));
        let odd: Prefs = serde_json::from_str(r#"{"layouts": {"build": {"odd": 1}}, "favourites": ["l.a"]}"#).expect("read");
        assert!(odd.layouts.is_empty() && odd.favourites == ["l.a"]);
    }

    #[test]
    fn a_file_is_replaced_whole() {
        let dir = std::env::temp_dir().join(format!("neoset-prefs-{}", std::process::id()));
        let file = dir.join("a").join("b.json");
        write(&file, "one").expect("write");
        write(&file, "two").expect("write again");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "two");
        assert_eq!(std::fs::read_dir(file.parent().expect("dir")).expect("list").count(), 1);
        std::fs::remove_dir_all(dir).expect("clean up");
    }
}
