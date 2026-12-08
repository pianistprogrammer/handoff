//! User settings: optional per-tool data-folder overrides, persisted as JSON.
use crate::model::Harness;
use crate::util::{home_dir, write_atomic};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Settings {
    /// Custom data folder per tool. Missing = use the environment variable or the built-in default.
    #[serde(default)]
    pub dirs: HashMap<Harness, String>,
}

pub fn settings_file() -> PathBuf {
    std::env::var_os("HANDOFF_SETTINGS")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join("Library/Application Support/Handoff/settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        Settings::load_from(&settings_file())
    }

    pub fn load_from(path: &std::path::Path) -> Settings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(path, &json).map_err(|e| format!("could not save settings to {}: {e}", path.display()))
    }
}

/// Turn what the user typed into an absolute folder path: expands `~`, trims
/// whitespace and trailing slashes, rejects relative paths and non-folders.
/// A folder that doesn't exist (yet / unmounted drive) is accepted.
pub fn normalize_dir(input: &str) -> Result<String, String> {
    let t = input.trim();
    if t.is_empty() {
        return Err("folder is empty".into());
    }
    let expanded = if t == "~" {
        home_dir().to_string_lossy().to_string()
    } else if let Some(rest) = t.strip_prefix("~/") {
        home_dir().join(rest).to_string_lossy().to_string()
    } else {
        t.to_string()
    };
    if !expanded.starts_with('/') {
        return Err(format!("'{t}' is not an absolute path (start it with / or ~/)"));
    }
    let trimmed = if expanded.len() > 1 { expanded.trim_end_matches('/') } else { expanded.as_str() };
    let p = std::path::Path::new(trimmed);
    if p.exists() && !p.is_dir() {
        return Err(format!("{trimmed} is a file, not a folder"));
    }
    Ok(trimmed.to_string())
}
