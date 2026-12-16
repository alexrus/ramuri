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

/// Where a live session's process runs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum HostPlace {
    ClaudeDesktop { local_id: String },
    TerminalApp { tty: String },
    VsCode,
    Other,
}

/// The process hosting a live session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct AgentHost {
    pub pid: u32,
    pub sid: i32,
    pub place: HostPlace,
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
    /// Its `claude` process is running (any host, Claude Desktop included).
    pub open: bool,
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
    /// Background commands still running (0 when closed).
    pub background_commands: u32,
    /// Working only because background subagents or commands run: its own turn ended.
    pub waiting_for_background: bool,
    /// Claude Code config dir the session's transcript lives in.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub claude_dir: PathBuf,
    /// Newest mtime of the session's subagent files; changes on every subagent file event so
    /// the UI refetches the detail (its subagents).
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub subagents_changed_at: Option<OffsetDateTime>,
    /// Model of the latest main-chain reply, e.g. `claude-opus-5-5`.
    pub model: Option<String>,
    /// Latest permission mode, e.g. `auto`, `plan`.
    pub permission_mode: Option<String>,
    /// Input + cache tokens of the latest reply: how full the context is.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub context_tokens: Option<u64>,
    /// Context window of the model (1M also once the context went over 200k).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub context_window: Option<u64>,
    /// Explicit auto-compact window from the Claude dir's settings, capped by
    /// `context_window`; `None` when auto-compact is off, `"auto"` or unset.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub auto_compact_at: Option<u64>,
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
    /// Tool name; `None` for a text event.
    pub tool: Option<String>,
    /// What the tool works on (path, command, pattern, description), cut to
    /// [`TARGET_MAX_CHARS`]; `None` for a text event or an empty argument.
    pub target: Option<String>,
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
    /// Prompt the session started with; `None` when the start of the transcript was not read.
    pub first_prompt: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub first_prompt_at: Option<OffsetDateTime>,
    /// Prompt of the current turn.
    pub prompt: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub prompt_at: Option<OffsetDateTime>,
    /// Oldest first, at most [`ACTIVITY_LIMIT`].
    pub activity: Vec<AgentEvent>,
    /// Older events of this turn are not in `activity`.
    pub activity_dropped: bool,
    /// Last assistant text of the turn.
    pub last_message: Option<String>,
    /// Edit / Write / MultiEdit of the turn, by path.
    pub files_changed: Vec<FileTouched>,
    /// Subagents of the session, running first.
    pub subagents: Vec<SubagentInfo>,
    /// Where the live session runs; `None` when it is not running.
    pub host: Option<AgentHost>,
    /// Token totals and timing; `None` before the first counted assistant reply.
    pub stats: Option<SessionStats>,
}

/// Token totals and timing of one session, from its transcript.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct SessionStats {
    /// Sum of `usage.input_tokens`, once per API message.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub input_tokens: u64,
    /// Sum of `usage.output_tokens`.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub output_tokens: u64,
    /// Sum of `usage.cache_read_input_tokens`.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub cache_read_tokens: u64,
    /// Sum of `usage.cache_creation_input_tokens`.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub cache_write_tokens: u64,
    /// First top-level transcript entry read.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub started_at: Option<OffsetDateTime>,
    /// Real prompts (not interrupts, local command output or tool results).
    pub turns: u32,
    /// Only a tail window of the transcript was read: totals are lower bounds.
    pub partial: bool,
}

/// Where a subagent stands.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum SubagentState {
    Running,
    Done,
    Failed,
    NeedsPermission,
    Stopped,
}

fn rfc3339_vec<S: serde::Serializer>(v: &[OffsetDateTime], s: S) -> Result<S::Ok, S::Error> {
    use serde::ser::{Error, SerializeSeq};
    let mut seq = s.serialize_seq(Some(v.len()))?;
    for t in v {
        let text = t
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(S::Error::custom)?;
        seq.serialize_element(&text)?;
    }
    seq.end()
}

fn rfc3339_vec_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<OffsetDateTime>, D::Error> {
    use serde::de::Error;
    Vec::<String>::deserialize(d)?
        .iter()
        .map(|s| {
            OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
                .map_err(D::Error::custom)
        })
        .collect()
}

/// One subagent of a session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct SubagentInfo {
    pub agent_id: String,
    pub description: Option<String>,
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub background: Option<bool>,
    pub state: SubagentState,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub finished_at: Option<OffsetDateTime>,
    pub steps: u32,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub last_step_at: Option<OffsetDateTime>,
    pub current: Option<AgentEvent>,
    pub recent: Vec<AgentEvent>,
    /// Start of every step, oldest first.
    #[serde(serialize_with = "rfc3339_vec", deserialize_with = "rfc3339_vec_de")]
    #[cfg_attr(feature = "ts", ts(type = "string[]"))]
    pub step_times: Vec<OffsetDateTime>,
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
