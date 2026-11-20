//! Provider interfaces for specs not built yet (spec 2: Specs not built yet):
//! terminals (Spec 6) and PR status (Spec 5), with empty implementations
//! until those specs replace them.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::RepoId;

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
    pub id: String,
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

/// PR status of one branch (field subset of Spec 5's `BranchGitHub`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct BranchPrState {
    pub checks: ChecksState,
    pub merged: bool,
}

/// PR status of one repo's branches, by branch name.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoPrState {
    pub repo_id: RepoId,
    pub branches: BTreeMap<String, BranchPrState>,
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
    /// Registers `f`, called with the repo whose running flag may have changed.
    fn on_running_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>);
}

/// No terminals until Spec 6.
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

/// PR status of every repo (Spec 5).
pub trait PrStatusProvider: Send + Sync + 'static {
    fn statuses(&self) -> Vec<RepoPrState>;
}

/// No PR status until Spec 5.
pub struct NoPrStatus;

impl PrStatusProvider for NoPrStatus {
    fn statuses(&self) -> Vec<RepoPrState> {
        Vec::new()
    }
}
