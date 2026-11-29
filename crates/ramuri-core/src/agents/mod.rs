//! AI agents (Claude Code sessions): model types shown in the UI and the
//! transcript parser. The service that fills them comes with later tasks.

pub mod model;
pub mod state;
pub mod transcript;

pub use model::{
    AgentDetail, AgentEvent, AgentEventKind, AgentInfo, AgentList, AgentState, AgentWait,
    FileTouched, HooksStatus,
};

/// Most events kept in [`AgentDetail::activity`].
pub const ACTIVITY_LIMIT: usize = 20;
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
