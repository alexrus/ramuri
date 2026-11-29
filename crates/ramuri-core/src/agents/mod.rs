//! AI agents (Claude Code sessions): model types shown in the UI. The
//! service that fills them comes with later tasks.

pub mod model;

pub use model::{
    AgentDetail, AgentEvent, AgentEventKind, AgentInfo, AgentList, AgentState, AgentWait,
    FileTouched, HooksStatus, ACTIVITY_LIMIT,
};
