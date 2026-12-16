//! AI agents (Claude Code sessions): model types shown in the UI, the
//! transcript parser, hook events and the service that watches them.

pub mod claude_md;
pub mod compact;
pub mod focus;
pub mod install;
pub mod locate;
pub mod model;
pub mod notify;
pub mod service;
pub mod state;
pub mod subagents;
pub mod tail;
pub mod transcript;

pub use model::{
    AgentDetail, AgentEvent, AgentEventKind, AgentHost, AgentInfo, AgentList, AgentState,
    AgentWait, FileTouched, HooksDirStatus, HooksPreview, HooksStatus, HostPlace, SessionStats,
    SubagentInfo, SubagentState,
};
pub use notify::{CacheNotice, WaitNotice};
pub use service::{effective_claude_dirs, resume_command, Agents, AgentsConfig};

/// Most events kept in [`AgentDetail::activity`].
pub const ACTIVITY_LIMIT: usize = 200;
/// Longest tool target (path, command, pattern) sent to the UI, in characters.
pub const TARGET_MAX_CHARS: usize = 1000;
/// Longest session title, in characters.
pub const TITLE_MAX_CHARS: usize = 120;
/// Longest one-line tool or text summary, in characters.
pub const SUMMARY_MAX_CHARS: usize = 160;
/// Prompt-cache lifetime assumed when a session shows none.
pub const DEFAULT_CACHE_TTL_SECS: u32 = 300;
/// Pending non-question tool older than this shows "may need you" (no hooks).
pub const MAY_NEED_YOU_AFTER: time::Duration = time::Duration::seconds(15);
/// A working session silent for this long shows as done ("no activity").
pub const STALE_AFTER: time::Duration = time::Duration::minutes(30);
/// A transcript over this size is read from its last [`TAIL_WINDOW`] bytes only.
pub const FULL_READ_LIMIT: u64 = 20 * 1024 * 1024;
/// Bytes read from the end of a transcript over [`FULL_READ_LIMIT`].
pub const TAIL_WINDOW: u64 = 5 * 1024 * 1024;
