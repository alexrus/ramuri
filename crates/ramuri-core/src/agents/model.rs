//! Agent model: what the UI sees of each Claude Code session.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::RepoId;

/// What an agent is doing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum AgentState {
    Working,
    NeedsPermission,
    AsksQuestion,
    Done,
}

/// What a waiting agent waits for.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum AgentWait {
    Permission {
        tool: String,
        input: String,
    },
    Question {
        question: String,
        options: Vec<String>,
    },
}

/// One agent session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct AgentInfo {
    pub session_id: String,
    /// Registry entry the cwd maps to (may be a linked worktree child).
    pub repo_id: RepoId,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub cwd: PathBuf,
    pub title: String,
    pub state: AgentState,
    pub wait: Option<AgentWait>,
    pub may_need_you: bool,
    /// Hooks are installed and this session sent hook events (Claude Code
    /// reads hooks only at session start), so a permission prompt shows.
    pub hooks_active: bool,
    pub closed: bool,
    pub stale: bool,
    pub entrypoint: Option<String>,
    pub git_branch: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub state_since: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub cache_expires_at: Option<OffsetDateTime>,
    pub cache_ttl_secs: Option<u32>,
    /// Time of the newest top-level transcript entry; changes the list on every entry so the
    /// UI refetches the detail while an agent works.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub last_entry_at: Option<OffsetDateTime>,
    pub hidden: bool,
    /// Background subagents still running (0 when closed).
    pub background_agents: u32,
    /// Working only because background subagents run: its own turn ended.
    pub waiting_for_background: bool,
    /// Claude Code config dir the session's transcript lives in.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub claude_dir: PathBuf,
}

/// Every agent, with a revision that grows on each change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct AgentList {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub rev: u64,
    pub agents: Vec<AgentInfo>,
}

/// Kind of an activity line.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum AgentEventKind {
    Tool,
    Text,
}

/// One line of an agent's recent activity.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct AgentEvent {
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub at: OffsetDateTime,
    pub kind: AgentEventKind,
    pub text: String,
    pub pending: bool,
}

/// A file changed by the agent in the current turn.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FileTouched {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// Detail of one agent's current turn.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct AgentDetail {
    pub session_id: String,
    pub prompt: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub prompt_at: Option<OffsetDateTime>,
    /// Oldest first, at most [`ACTIVITY_LIMIT`].
    pub activity: Vec<AgentEvent>,
    /// Last assistant text of the turn.
    pub last_message: Option<String>,
    /// Edit / Write / MultiEdit of the turn, by path.
    pub files_changed: Vec<FileTouched>,
}

/// State of the hooks Ramuri installs for Claude Code.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum HooksStatus {
    NotInstalled,
    Installed,
    Outdated,
    Unreadable,
}

/// Hooks state of one watched Claude Code config dir.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct HooksDirStatus {
    /// The dir as watched; pass it back to install, remove or preview.
    pub dir: String,
    /// `<dir>/settings.json`, the file Install and Remove edit.
    pub settings_path: String,
    /// `<dir>/CLAUDE.md`, where Install adds the "Asking the user" section.
    pub claude_md_path: String,
    pub status: HooksStatus,
    /// `<dir>/projects` exists: Claude Code has stored sessions there.
    pub has_projects: bool,
}

/// What Install adds to one Claude dir.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct HooksPreview {
    /// Hook entries for `settings.json` (pretty JSON).
    pub settings: String,
    /// Section for `CLAUDE.md`.
    pub claude_md: String,
}
