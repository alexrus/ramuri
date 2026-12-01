//! Terminals (Spec 6): building blocks and the [`Terminals`] service.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::ids::{RepoId, TerminalId};
use crate::runtime::tuning::{
    TERMINAL_CLOSE_GRACE, TERMINAL_FLUSH_BYTES, TERMINAL_FLUSH_INTERVAL, TERMINAL_POLL_INTERVAL,
    TERMINAL_RING_CAPACITY,
};

pub mod env;
pub mod fg;
pub mod integration;
pub mod osc133;
pub mod output;
pub mod pty;
pub mod ring;
pub mod service;
pub mod state;

pub use env::shell_env;
pub use osc133::{Osc133Parser, ShellMark};
pub use output::{OutputSink, TerminalOutput};
pub use pty::{close_session, PtyProcess, ShellExit, SpawnSpec};
pub use ring::RingBuffer;
pub use service::Terminals;
pub use state::{Input, TerminalState};

/// Replayable output of a terminal; `bytes[0]` sits at stream offset `offset`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TerminalBuffer {
    pub offset: u64,
    pub bytes: Vec<u8>,
}

/// A command run in a terminal instead of an interactive shell: the PTY
/// child is `$SHELL -l -c <command>`, with no shell integration, listed as
/// `label` (e.g. a container shell).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalCommand {
    pub label: String,
    pub command: String,
}

/// A terminal with a running foreground process, as listed for confirmations.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RunningProcess {
    pub repo_id: RepoId,
    pub terminal_id: TerminalId,
    pub label: String,
}

/// Terminal service failure; `Display` is the string sent over IPC.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TerminalError {
    #[error("unknown repo {0}")]
    UnknownRepo(RepoId),
    #[error("Repo is deactivated; activate it first")]
    RepoDeactivated,
    #[error("repo folder is missing: {}", .0.display())]
    RepoMissing(PathBuf),
    #[error("unknown terminal {0}")]
    UnknownTerminal(TerminalId),
    #[error("failed to start shell: {0}")]
    Spawn(String),
    #[error("terminals are unavailable")]
    Unavailable,
}

/// Run-time configuration of the terminal service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalsConfig {
    pub ring_capacity: usize,
    pub flush_interval: Duration,
    pub flush_bytes: usize,
    pub poll_interval: Duration,
    pub close_grace: Duration,
    /// Test override of `ProcEnv.shell`.
    pub shell: Option<PathBuf>,
    pub integration: bool,
    /// Test override: the shell gets this `HOME` and no `ZDOTDIR`, so the
    /// real user's dotfiles are not read. `None`: the app's environment.
    pub home: Option<PathBuf>,
}

impl Default for TerminalsConfig {
    fn default() -> Self {
        TerminalsConfig {
            ring_capacity: TERMINAL_RING_CAPACITY,
            flush_interval: TERMINAL_FLUSH_INTERVAL,
            flush_bytes: TERMINAL_FLUSH_BYTES,
            poll_interval: TERMINAL_POLL_INTERVAL,
            close_grace: TERMINAL_CLOSE_GRACE,
            shell: None,
            integration: true,
            home: None,
        }
    }
}
