//! Provider interfaces (spec 2: Specs not built yet): terminals (Spec 6,
//! implemented by `terminals::Terminals`; [`NoTerminals`] is the empty
//! default) and containers (implemented by `docker::Containers`;
//! [`NoContainers`] is the empty default) and AI agents ([`AgentProvider`];
//! [`NoAgents`] is the empty default). `ChecksState` is shared with
//! Spec 5's GitHub model.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::agents::AgentList;
use crate::docker::ContainerList;
use crate::ids::{RepoId, TerminalId};

/// Foreground process of a terminal.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct Foreground {
    pub pid: u32,
    pub label: String,
}

/// Exit of the last foreground process, shown until the next one starts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ExitMarker {
    pub label: String,
    pub code: i32,
}

/// One terminal (field list owned by Spec 6).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct TerminalInfo {
    pub id: TerminalId,
    pub repo_id: RepoId,
    pub shell_name: String,
    pub foreground: Option<Foreground>,
    /// A foreground process runs.
    pub running: bool,
    pub exit_marker: Option<ExitMarker>,
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub created_at: OffsetDateTime,
    /// Exit code of the shell once it died.
    pub dead: Option<i32>,
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub cwd: Option<PathBuf>,
    /// Pid of the shell (the session leader of the terminal).
    pub shell_pid: i32,
}

/// Every terminal, with a revision that grows on each change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct TerminalList {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub rev: u64,
    pub terminals: Vec<TerminalInfo>,
    /// The highest `TerminalId` ever issued: an id at or below it that is not in
    /// `terminals` was closed.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub last_id: u64,
}

/// CI checks of a branch's head commit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum ChecksState {
    None,
    Running,
    Passed,
    Failed,
}

/// Terminals of every repo (Spec 6).
///
/// Methods are called from sync core methods and from the activity task:
/// they must return quickly and must not call back into the core.
pub trait TerminalProvider: Send + Sync + 'static {
    fn list(&self) -> TerminalList;
    /// A terminal of `repo` runs a foreground process.
    fn running(&self, repo: RepoId) -> bool;
    /// Closes every terminal of `repo` (stopping their processes).
    fn close_terminals(&self, repo: RepoId);
    /// Closes the terminals of `repo` that have nothing in front right now
    /// (used when the repo expires: a command seen in front by at least one
    /// poll, not yet `running`, must not be stopped; one started after the
    /// last poll is still closed). Must return quickly and must not
    /// call into the core. Defaults to [`Self::close_terminals`].
    fn close_idle_terminals(&self, repo: RepoId) {
        self.close_terminals(repo);
    }
    /// Registers `f`, called with the repo whose running flag may have changed.
    fn on_running_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>);
}

/// No terminals: the default provider (for tests); the core has no
/// terminals unless `CoreOptions.terminals_config` is set.
pub struct NoTerminals;

impl TerminalProvider for NoTerminals {
    fn list(&self) -> TerminalList {
        TerminalList::default()
    }

    fn running(&self, _repo: RepoId) -> bool {
        false
    }

    fn close_terminals(&self, _repo: RepoId) {}

    fn on_running_changed(&self, _f: Box<dyn Fn(RepoId) + Send + Sync>) {}
}

/// What [`ContainerProvider::on_changed`] reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerChange {
    /// The repo's running flag may have changed.
    Running,
    /// A container of the repo got a `start` event.
    Started,
}

/// Docker Compose containers of every repo.
///
/// Methods are called from sync core methods and from the activity task:
/// they must return quickly and must not call back into the core.
pub trait ContainerProvider: Send + Sync + 'static {
    fn list(&self) -> ContainerList;
    /// A container of `repo` counts as running (running, unhealthy, starting).
    fn running(&self, repo: RepoId) -> bool;
    /// Running containers of `repo` as "<display> (<project>)", for confirms.
    fn running_labels(&self, repo: RepoId) -> Vec<String>;
    /// `docker compose -p <project> stop` for each group of `repo` with running containers; returns at once.
    fn stop_running(&self, repo: RepoId);
    /// Called with the repo whose running flag may have changed, and on every `start` event of its containers.
    fn on_changed(&self, f: Box<dyn Fn(RepoId, ContainerChange) + Send + Sync>);
}

/// No containers: the default provider (for tests and without Docker).
pub struct NoContainers;

impl ContainerProvider for NoContainers {
    fn list(&self) -> ContainerList {
        ContainerList::default()
    }

    fn running(&self, _repo: RepoId) -> bool {
        false
    }

    fn running_labels(&self, _repo: RepoId) -> Vec<String> {
        Vec::new()
    }

    fn stop_running(&self, _repo: RepoId) {}

    fn on_changed(&self, _f: Box<dyn Fn(RepoId, ContainerChange) + Send + Sync>) {}
}

/// AI agents (Claude Code sessions) of every repo.
///
/// Methods are called from sync core methods and from the activity task:
/// they must return quickly and must not call back into the core.
pub trait AgentProvider: Send + Sync + 'static {
    fn list(&self) -> AgentList;
    /// An agent of `repo` (this exact registry entry) is working or waiting.
    fn active(&self, repo: RepoId) -> bool;
    /// Registers `f`, called with each repo whose `active` flag may have changed.
    fn on_active_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>);
}

/// No agents: the default provider (for tests).
pub struct NoAgents;

impl AgentProvider for NoAgents {
    fn list(&self) -> AgentList {
        AgentList::default()
    }

    fn active(&self, _repo: RepoId) -> bool {
        false
    }

    fn on_active_changed(&self, _f: Box<dyn Fn(RepoId) + Send + Sync>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_info_camel_case() {
        let info = TerminalInfo {
            id: TerminalId(7),
            repo_id: RepoId(2),
            shell_name: "zsh".into(),
            foreground: None,
            running: false,
            exit_marker: Some(ExitMarker {
                label: "ls".into(),
                code: 1,
            }),
            created_at: OffsetDateTime::from_unix_timestamp(0).unwrap(),
            dead: None,
            cwd: None,
            shell_pid: 123,
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.contains("\"id\":\"7\""), "{json}");
        assert!(json.contains("\"repoId\":2"), "{json}");
        assert!(json.contains("\"exitMarker\""), "{json}");
        assert!(json.contains("\"createdAt\""), "{json}");
        let back: TerminalInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(back, info);
    }
}
