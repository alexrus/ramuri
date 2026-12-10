//! Per-repo state persisted in `repos/<id>/state.json`, updated via
//! RFC 7386 JSON merge patches.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::RepoId;
use crate::persist::{quarantine, read_json, write_json_atomic, LoadOutcome};
use crate::remote::GitErrorKind;
use crate::settings::{merge_patch, SettingsError};

/// Directory (inside the persistence dir) holding one subdir per repo.
pub const REPOS_DIR: &str = "repos";
/// File name of the state file inside `repos/<id>/`.
pub const REPO_STATE_FILE: &str = "state.json";
/// Newest repo-state schema this build understands.
pub const REPO_STATE_SCHEMA: u32 = 1;

/// Why the last fetch failed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FetchFailure {
    pub kind: GitErrorKind,
    pub message: String,
    pub stderr: String,
    /// Remote the fetch failed on, when known.
    #[serde(default)]
    pub remote: Option<String>,
}

/// Outcome of the most recent fetch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct LastFetch {
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub at: OffsetDateTime,
    pub ok: bool,
    /// True when started by the auto-fetch timer.
    pub auto: bool,
    pub error: Option<FetchFailure>,
}

/// Per-repo state. Later specs add their own fields.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoState {
    /// User-chosen base branch, overriding auto-detection.
    pub base_override: Option<String>,
    /// Last time the file watcher saw activity in this repo.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub watcher_activity_at: Option<OffsetDateTime>,
    /// When the user manually marked the repo active.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub manual_activated_at: Option<OffsetDateTime>,
    /// When the user manually marked the repo inactive.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub manual_deactivated_at: Option<OffsetDateTime>,
    /// Whether the repo card is collapsed in the sidebar.
    pub card_collapsed: bool,
    /// Whether branches are grouped by folder prefix.
    pub grouping: bool,
    /// Folder groups the user collapsed.
    pub collapsed_folders: Vec<String>,
    /// Compose projects the user collapsed in the sidebar.
    pub collapsed_compose_groups: Vec<String>,
    /// Not-created compose projects the user expanded (they start collapsed).
    pub expanded_compose_groups: Vec<String>,
    /// Sidebar sections the user collapsed ("agents", "worktrees", "inProgress").
    pub collapsed_sections: Vec<String>,
    /// Whether the auto-fetch timer runs for this repo.
    pub auto_fetch_enabled: bool,
    /// Outcome of the most recent fetch, if any.
    pub last_fetch: Option<LastFetch>,
}

impl Default for RepoState {
    fn default() -> Self {
        Self {
            base_override: None,
            watcher_activity_at: None,
            manual_activated_at: None,
            manual_deactivated_at: None,
            card_collapsed: false,
            grouping: true,
            collapsed_folders: Vec::new(),
            collapsed_compose_groups: Vec::new(),
            expanded_compose_groups: Vec::new(),
            collapsed_sections: Vec::new(),
            auto_fetch_enabled: true,
            last_fetch: None,
        }
    }
}

/// `repos/<id>/` inside `dir`: the per-repo dir for state and caches.
pub fn repo_dir(dir: &Path, id: RepoId) -> PathBuf {
    dir.join(REPOS_DIR).join(id.to_string())
}

/// Loads the state of repo `id` from `dir`. A missing file yields defaults;
/// a corrupt file is quarantined to `state.json.bak` and defaults are used.
pub fn load_repo_state(dir: &Path, id: RepoId) -> RepoState {
    let path = repo_dir(dir, id).join(REPO_STATE_FILE);
    match read_json::<RepoState>(&path, REPO_STATE_SCHEMA) {
        LoadOutcome::Loaded(s) => s,
        LoadOutcome::Missing => RepoState::default(),
        LoadOutcome::Corrupt => {
            // Best effort: if the rename fails we still fall back to defaults.
            let _ = quarantine(&path);
            RepoState::default()
        }
    }
}

/// Applies `patch` (RFC 7386) to `current`, writes `repos/<id>/state.json`
/// in `dir` and returns the new value.
pub fn update_repo_state(
    dir: &Path,
    id: RepoId,
    current: &RepoState,
    patch: serde_json::Value,
) -> Result<RepoState, SettingsError> {
    let next = merge_patch(current, patch)?;
    let rdir = repo_dir(dir, id);
    fs::create_dir_all(&rdir)?;
    write_json_atomic(&rdir.join(REPO_STATE_FILE), REPO_STATE_SCHEMA, &next)?;
    Ok(next)
}

/// Removes `repos/<id>/` inside `dir` recursively. A missing dir is not an
/// error. Never touches the repo's own files.
pub fn delete_repo_files(dir: &Path, id: RepoId) -> io::Result<()> {
    match fs::remove_dir_all(repo_dir(dir, id)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// True when the base override differs; 1b uses this to trigger a rescan.
pub fn base_override_changed(old: &RepoState, new: &RepoState) -> bool {
    old.base_override != new.base_override
}
