//! Typed app settings persisted in `settings.json`, updated via RFC 7386
//! JSON merge patches.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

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

/// Name of the locked catch-all file group.
pub const SOURCE_GROUP: &str = "Source";
/// Default number of files above which a group starts collapsed.
pub const COLLAPSE_THRESHOLD_DEFAULT: u32 = 10;
/// Smallest allowed collapse threshold.
pub const COLLAPSE_THRESHOLD_MIN: u32 = 1;
/// Largest allowed collapse threshold.
pub const COLLAPSE_THRESHOLD_MAX: u32 = 999;

/// Allowed auto-fetch intervals in minutes; `0` disables auto-fetch.
pub const AUTO_FETCH_INTERVALS: [u32; 6] = [0, 1, 5, 10, 15, 30];
/// Default auto-fetch interval in minutes.
pub const AUTO_FETCH_INTERVAL_DEFAULT: u32 = 5;
/// Smallest allowed text size in px (about 54% zoom).
pub const FONT_SIZE_MIN: u32 = 7;
/// Largest allowed text size in px (about 154% zoom).
pub const FONT_SIZE_MAX: u32 = 20;
/// Default text size in px: the base `font` size in `theme.css`.
pub const FONT_SIZE_DEFAULT: u32 = 13;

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

/// Sidebar look. Unknown strings fall back to `List`.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum SidebarStyle {
    /// Plain source list: rows indented under each repo, no containers.
    #[default]
    List,
    /// One soft filled block per repo, rows not indented.
    Blocks,
}

impl<'de> Deserialize<'de> for SidebarStyle {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "blocks" => SidebarStyle::Blocks,
            _ => SidebarStyle::List,
        })
    }
}

/// Where the Staged list sits relative to Changes. Unknown strings fall back to `Below`.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum StagedPosition {
    /// Staged list below Changes.
    #[default]
    Below,
    /// Staged list above Changes.
    Above,
}

impl<'de> Deserialize<'de> for StagedPosition {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "above" => StagedPosition::Above,
            _ => StagedPosition::Below,
        })
    }
}

/// Where commit details open in History and Tree. Unknown strings fall back to `Right`.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum DetailsPosition {
    /// Details drawer on the right.
    #[default]
    Right,
    /// Details drawer at the bottom.
    Bottom,
}

impl<'de> Deserialize<'de> for DetailsPosition {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "bottom" => DetailsPosition::Bottom,
            _ => DetailsPosition::Right,
        })
    }
}

/// CLI used to generate commit messages. Unknown strings fall back to `None`.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum CommitGenerator {
    /// Generator disabled.
    #[default]
    None,
    /// Claude Code CLI.
    Claude,
    /// Codex CLI.
    Codex,
}

impl<'de> Deserialize<'de> for CommitGenerator {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "claude" => CommitGenerator::Claude,
            "codex" => CommitGenerator::Codex,
            _ => CommitGenerator::None,
        })
    }
}

/// How `pull` integrates upstream changes. Unknown strings fall back to `Merge`.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum PullMode {
    /// Merge upstream into the current branch.
    #[default]
    Merge,
    /// Rebase the current branch onto upstream.
    Rebase,
}

impl<'de> Deserialize<'de> for PullMode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // Any other value, string or not, falls back to `Merge` so one bad
        // field never fails (and quarantines) the whole settings file.
        let v = serde_json::Value::deserialize(d)?;
        Ok(match v.as_str() {
            Some("rebase") => PullMode::Rebase,
            _ => PullMode::Merge,
        })
    }
}

/// Reads `externalEditor`; an unknown or malformed value reads as `None`
/// (no editor) instead of failing the whole settings file.
fn lenient_editor<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<ExternalEditor>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    if v.is_null() {
        return Ok(None);
    }
    Ok(serde_json::from_value(v).ok())
}

/// Editor used to open files externally.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum ExternalEditor {
    /// Explicitly no editor.
    None,
    /// One of the built-in known editors.
    Known { id: String },
    /// A user-supplied command template.
    Custom { command: String },
}

/// A named group of files matched by path patterns in the Changes / Staged lists.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FileGroup {
    pub name: String,
    pub patterns: Vec<String>,
}

/// Model name passed to each generator CLI; empty means the CLI default.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GeneratorModel {
    pub claude: String,
    pub codex: String,
}

fn group(name: &str, patterns: &[&str]) -> FileGroup {
    FileGroup {
        name: name.to_string(),
        patterns: patterns.iter().map(|p| p.to_string()).collect(),
    }
}

/// The built-in file groups; `Source` is the locked last catch-all.
pub fn default_file_groups() -> Vec<FileGroup> {
    vec![
        group(
            "Unit tests",
            &["*_test.*", "*.test.*", "*.spec.*", "tests/"],
        ),
        group("E2E tests", &["e2e/", "*.e2e.*"]),
        group("Config", &["*.json", "*.toml", "*.yaml", "*.yml", ".*rc"]),
        group("Docs", &["*.md", "docs/"]),
        group(SOURCE_GROUP, &[]),
    ]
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
    /// Sidebar look: List (source list) or Blocks.
    pub sidebar_style: SidebarStyle,
    /// Where the Staged list sits relative to Changes.
    pub staged_position: StagedPosition,
    /// Where commit details open in History and Tree.
    pub details_position: DetailsPosition,
    /// File groups, in display order; the last one is the catch-all.
    pub file_groups: Vec<FileGroup>,
    /// Files above which a group starts collapsed, clamped to `1..=999`.
    pub file_groups_collapse_threshold: u32,
    /// CLI used to generate commit messages.
    pub generator: CommitGenerator,
    /// Model name per generator CLI.
    pub generator_model: GeneratorModel,
    /// Auto-fetch interval in minutes; one of `AUTO_FETCH_INTERVALS`.
    pub auto_fetch_interval_min: u32,
    /// How pull integrates upstream changes.
    pub pull_mode: PullMode,
    /// External editor; `None` means never set.
    #[serde(deserialize_with = "lenient_editor")]
    pub external_editor: Option<ExternalEditor>,
    /// Whether the Docker view lists compose files before they are run.
    pub docker_show_compose_files: bool,
    /// List a not-working agent while its prompt cache is warm.
    pub agents_show_cache_warm: bool,
    /// List a not-working agent while its process runs outside Claude Desktop.
    pub agents_show_open: bool,
    /// List a not-working Claude Desktop agent while its process runs (not archived).
    pub agents_show_desktop: bool,
    /// Whether agent rows show the prompt-cache timer.
    pub agents_show_cache_timer: bool,
    /// Whether a waiting agent with 10 minutes of a 1 h cache left shows a
    /// notification.
    pub agents_notify_cache_expiring: bool,
    /// Whether each new agent wait (question or permission) shows a
    /// notification.
    pub agents_notify_waiting: bool,
    /// Extra Claude Code config dirs watched besides the default one, as
    /// typed (a leading `~/` expands at use, see [`expand_home`]).
    pub agents_claude_dirs: Vec<String>,
    /// Whether diffs and conflict views wrap long lines.
    pub line_wrap: bool,
    /// Base text size in px; the UI zooms by `font_size / FONT_SIZE_DEFAULT`,
    /// clamped to `FONT_SIZE_MIN..=FONT_SIZE_MAX`.
    pub font_size: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui: UiSettings::default(),
            activity_window_days: ACTIVITY_WINDOW_DEFAULT,
            theme: Theme::default(),
            sidebar_style: SidebarStyle::default(),
            staged_position: StagedPosition::default(),
            details_position: DetailsPosition::default(),
            file_groups: default_file_groups(),
            file_groups_collapse_threshold: COLLAPSE_THRESHOLD_DEFAULT,
            generator: CommitGenerator::default(),
            generator_model: GeneratorModel::default(),
            auto_fetch_interval_min: AUTO_FETCH_INTERVAL_DEFAULT,
            pull_mode: PullMode::default(),
            external_editor: None,
            docker_show_compose_files: true,
            agents_show_cache_warm: true,
            agents_show_open: true,
            agents_show_desktop: false,
            agents_show_cache_timer: true,
            agents_notify_cache_expiring: true,
            agents_notify_waiting: false,
            agents_claude_dirs: Vec::new(),
            line_wrap: true,
            font_size: FONT_SIZE_DEFAULT,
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
    /// Whether the one-time agents hint was dismissed.
    pub agents_hint_dismissed: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            sidebar_width: SIDEBAR_WIDTH_DEFAULT,
            last_selection: None,
            repo_order: Vec::new(),
            inactive_collapsed: true,
            agents_hint_dismissed: false,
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
        self.file_groups_collapse_threshold = self
            .file_groups_collapse_threshold
            .clamp(COLLAPSE_THRESHOLD_MIN, COLLAPSE_THRESHOLD_MAX);
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut seen = HashSet::new();
        self.agents_claude_dirs = self
            .agents_claude_dirs
            .iter()
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty() && seen.insert(expand_home(d, home.as_deref())))
            .collect();
        if !AUTO_FETCH_INTERVALS.contains(&self.auto_fetch_interval_min) {
            self.auto_fetch_interval_min = AUTO_FETCH_INTERVAL_DEFAULT;
        }
        self.font_size = self.font_size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
        for g in &mut self.file_groups {
            g.patterns = g
                .patterns
                .iter()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
        }
        if self.file_groups.is_empty() {
            self.file_groups = default_file_groups();
        } else if self
            .file_groups
            .last()
            .is_some_and(|g| !g.patterns.is_empty())
        {
            self.file_groups.push(group(SOURCE_GROUP, &[]));
        }
        self
    }
}

/// `path` with a leading `~` or `~/` replaced by `home`; unchanged
/// otherwise (also without a home).
pub fn expand_home(path: &str, home: Option<&Path>) -> PathBuf {
    match (home, path.strip_prefix('~')) {
        (Some(h), Some("")) => h.to_path_buf(),
        (Some(h), Some(rest)) if rest.starts_with('/') => h.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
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
