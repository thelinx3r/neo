//! The studio's settings that last between runs, in a small JSON file in the person's settings
//! folder (`$XDG_CONFIG_HOME/neoset`, `~/.config/neoset`, `%APPDATA%\neoset` or
//! `~/Library/Application Support/neoset`).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::Brightness;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The interface brightness, by its key ("medium" or "dark").
    pub brightness: String,
}

impl Prefs {
    pub fn brightness(&self) -> Brightness {
        Brightness::from_key(&self.brightness).unwrap_or_default()
    }

    /// The saved settings, or the defaults when there are none (or they cannot be read).
    pub fn load() -> Self {
        file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Saves the settings; a settings folder that cannot be written is not worth stopping for.
    pub fn save(&self) -> Result<(), String> {
        let path = file().ok_or("no settings folder")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

fn file() -> Option<PathBuf> {
    // Tests and screenshots must not read or write the person's own settings.
    if std::env::var_os("NEOSET_NO_PREFS").is_some() {
        return None;
    }
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        env("APPDATA")?
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))?
    };
    Some(dir.join("neoset").join("studio.json"))
}
