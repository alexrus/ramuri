//! Typed app settings persisted in `settings.json`, updated via RFC 7386
//! JSON merge patches.

use std::fs;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::ids::RepoId;
use crate::persist::{quarantine, read_json, write_json_atomic, LoadOutcome};

/// File name of the settings file inside the persistence dir.
pub const SETTINGS_FILE: &str = "settings.json";
/// Newest settings schema this build understands.
pub const SETTINGS_SCHEMA: u32 = 1;

/// Default sidebar width in px.
pub const SIDEBAR_WIDTH_DEFAULT: u32 = 350;
/// Smallest allowed sidebar width in px.
pub const SIDEBAR_WIDTH_MIN: u32 = 260;
/// Largest allowed sidebar width in px.
pub const SIDEBAR_WIDTH_MAX: u32 = 560;

/// Default activity window in days.
pub const ACTIVITY_WINDOW_DEFAULT: u32 = 2;
/// Smallest allowed activity window in days.
pub const ACTIVITY_WINDOW_MIN: u32 = 1;
/// Largest allowed activity window in days.
pub const ACTIVITY_WINDOW_MAX: u32 = 30;

/// Errors from updating settings (also reused by per-repo state).
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// Serializing the current value or deserializing the patched value failed.
    #[error("invalid patch or data: {0}")]
    Json(#[from] serde_json::Error),
    /// Writing the file failed.
    #[error("persistence failed: {0}")]
    Io(#[from] io::Error),
}

/// Color theme preference. Unknown strings fall back to `System`.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum Theme {
    /// Follow the OS appearance.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        })
    }
}

/// App-wide settings. Later specs add their own fields.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct Settings {
    pub ui: UiSettings,
    /// Days of recent activity that keep a repo active, clamped to `1..=30`.
    pub activity_window_days: u32,
    /// Color theme preference.
    pub theme: Theme,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui: UiSettings::default(),
            activity_window_days: ACTIVITY_WINDOW_DEFAULT,
            theme: Theme::default(),
        }
    }
}

/// UI settings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct UiSettings {
    /// Sidebar width in px, clamped to `260..=560`.
    pub sidebar_width: u32,
    /// Last selection, stored opaquely; plan 1c owns its type.
    #[cfg_attr(feature = "ts", ts(type = "unknown | null"))]
    pub last_selection: Option<serde_json::Value>,
    /// Manual repo order in the sidebar.
    pub repo_order: Vec<RepoId>,
    /// Whether the inactive repos section is collapsed.
    pub inactive_collapsed: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            sidebar_width: SIDEBAR_WIDTH_DEFAULT,
            last_selection: None,
            repo_order: Vec::new(),
            inactive_collapsed: true,
        }
    }
}

impl Settings {
    /// Clamps values into their allowed ranges.
    fn normalize(mut self) -> Self {
        self.ui.sidebar_width = self
            .ui
            .sidebar_width
            .clamp(SIDEBAR_WIDTH_MIN, SIDEBAR_WIDTH_MAX);
        self.activity_window_days = self
            .activity_window_days
            .clamp(ACTIVITY_WINDOW_MIN, ACTIVITY_WINDOW_MAX);
        self
    }
}

/// Applies an RFC 7386 merge patch to the JSON form of `current` and
/// deserializes the result.
pub(crate) fn merge_patch<T: Serialize + DeserializeOwned>(
    current: &T,
    patch: serde_json::Value,
) -> Result<T, SettingsError> {
    let mut doc = serde_json::to_value(current)?;
    json_patch::merge(&mut doc, &patch);
    Ok(serde_json::from_value(doc)?)
}

/// Loads settings from `dir`. A missing file yields defaults; a corrupt
/// file is quarantined to `settings.json.bak` and defaults are used.
pub fn load_settings(dir: &Path) -> Settings {
    let path = dir.join(SETTINGS_FILE);
    match read_json::<Settings>(&path, SETTINGS_SCHEMA) {
        LoadOutcome::Loaded(s) => s.normalize(),
        LoadOutcome::Missing => Settings::default(),
        LoadOutcome::Corrupt => {
            // Best effort: if the rename fails we still fall back to defaults.
            let _ = quarantine(&path);
            Settings::default()
        }
    }
}

/// Applies `patch` (RFC 7386) to `current`, normalizes, writes
/// `settings.json` in `dir` and returns the new value.
pub fn update_settings(
    dir: &Path,
    current: &Settings,
    patch: serde_json::Value,
) -> Result<Settings, SettingsError> {
    let next = merge_patch(current, patch)?.normalize();
    fs::create_dir_all(dir)?;
    write_json_atomic(&dir.join(SETTINGS_FILE), SETTINGS_SCHEMA, &next)?;
    Ok(next)
}
