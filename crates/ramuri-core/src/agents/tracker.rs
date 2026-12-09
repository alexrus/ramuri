//! One session's parser, whichever tool wrote the transcript.

use super::codex_transcript::CodexTracker;
use super::transcript::{BackgroundAgent, BackgroundCommand, SessionTracker, TranscriptView};
use super::{AgentDetail, AgentTool};

/// A Claude Code transcript or a Codex rollout parser.
pub enum Tracker {
    Claude(SessionTracker),
    Codex(CodexTracker),
}

impl Default for Tracker {
    fn default() -> Self {
        Tracker::Claude(SessionTracker::new())
    }
}

impl Tracker {
    pub fn new(tool: AgentTool) -> Self {
        match tool {
            AgentTool::Claude => Tracker::Claude(SessionTracker::new()),
            AgentTool::Codex => Tracker::Codex(CodexTracker::new()),
        }
    }

    pub fn set_partial(&mut self) {
        match self {
            Tracker::Claude(t) => t.set_partial(),
            Tracker::Codex(t) => t.set_partial(),
        }
    }

    pub fn apply_line(&mut self, line: &str) {
        match self {
            Tracker::Claude(t) => t.apply_line(line),
            Tracker::Codex(t) => t.apply_line(line),
        }
    }

    pub fn view(&self) -> TranscriptView {
        match self {
            Tracker::Claude(t) => t.view(),
            Tracker::Codex(t) => t.view(),
        }
    }

    /// Background subagents launched by the session; none for Codex.
    pub fn background(&self) -> &[BackgroundAgent] {
        match self {
            Tracker::Claude(t) => t.background(),
            Tracker::Codex(_) => &[],
        }
    }

    /// Pending background commands of the session; none for Codex.
    pub fn background_commands(&self) -> &[BackgroundCommand] {
        match self {
            Tracker::Claude(t) => t.background_commands(),
            Tracker::Codex(_) => &[],
        }
    }

    pub fn detail(&self, id: &str) -> AgentDetail {
        match self {
            Tracker::Claude(t) => t.detail(id),
            Tracker::Codex(t) => t.detail(id),
        }
    }

    pub fn codex(&self) -> Option<&CodexTracker> {
        match self {
            Tracker::Codex(t) => Some(t),
            Tracker::Claude(_) => None,
        }
    }
}
