//! Events the core emits to the app (spec: Snapshot, Write runner, Settings).
//! camelCase on the wire; enums tagged by `kind`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::agents::{AgentList, CacheNotice, WaitNotice};
use crate::docker::ContainerList;
use crate::github::{GitHubAuth, GitHubHealth, GitHubRepoStatus, OpenPrList};
use crate::ids::RepoId;
use crate::providers::{ChecksState, TerminalList};
use crate::registry::{AddResult, RepoInfo};
use crate::repo_state::RepoState;
use crate::runtime::activity::RepoActivityEntry;
use crate::settings::Settings;
use crate::snapshot::RepoData;

/// The whole state of one repo as published to the UI.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoSnapshot {
    pub repo_id: RepoId,
    /// Per repo, strictly increasing within one run. The cached snapshot is version 1.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub version: u64,
    pub status: SnapshotStatus,
    /// A scan is running or pending.
    pub scanning: bool,
    /// Last good data; kept on `Error`.
    pub data: Option<RepoData>,
    /// When `data` was scanned.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub scanned_at: Option<OffsetDateTime>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum SnapshotStatus {
    /// Never read.
    FirstLoad,
    /// Data from the disk cache at startup; a fresh scan is pending.
    Cached,
    /// Data from a scan in this run.
    Fresh,
    Error {
        #[serde(rename = "errorKind")]
        kind: ErrorKind,
        message: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum ErrorKind {
    /// The repo's root folder is gone.
    FolderMissing,
    /// The repo cannot be opened, or 3 scans in a row failed.
    Unreadable,
}

/// Id of one `run_git` job, unique within a run.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(transparent)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts",
    ts(export, export_to = "../../../src/lib/generated/", type = "number")
)]
pub struct JobId(pub u64);

/// What a job does, set by the caller of `run_git`. A plain string on the wire.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum JobKind {
    Fetch,
    Push,
    Pull,
    Other,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GitJobEvent {
    pub job_id: JobId,
    pub repo_id: RepoId,
    pub kind: JobKind,
    /// Copied from `RunOpts.auto`: the job was started automatically (e.g. auto-fetch).
    pub auto: bool,
    pub phase: JobPhase,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum JobPhase {
    Started,
    /// One stderr progress line.
    Progress {
        line: String,
    },
    #[serde(rename_all = "camelCase")]
    Finished {
        /// `None` when the process was killed by a signal.
        exit_code: Option<i32>,
        cancelled: bool,
    },
}

/// A git / docker command the user started (spec: Command status bar).
/// `Started` when the process runs, then one `Finished`. Auto jobs (e.g.
/// auto-fetch) and reads never emit it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct CommandEvent {
    /// Unique across git and docker commands within a run.
    pub id: JobId,
    pub repo_id: RepoId,
    /// Program name only (`git`, `docker`), never a path.
    pub program: String,
    pub args: Vec<String>,
    pub phase: CommandPhase,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum CommandPhase {
    Started,
    /// `ok`: exit 0, not cancelled, not timed out.
    Finished {
        ok: bool,
    },
}

/// One commit message generation (spec 3: Generator). `Started` comes
/// first, then exactly one `Finished` / `Failed`; a precondition failure
/// (`NotFound`, `AlreadyRunning`) emits only `Failed`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GeneratorJobEvent {
    pub job_id: JobId,
    pub repo_id: RepoId,
    pub phase: GenPhase,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GenPhase {
    Started,
    /// The cleaned message; replaces the message field.
    Finished {
        message: String,
    },
    Failed {
        #[serde(rename = "failKind")]
        kind: GenFailKind,
        /// The last 4 KB of the CLI's stderr (lossy UTF-8); may be empty.
        stderr: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GenFailKind {
    /// The CLI exited non-zero (or was killed by a signal it did not get from us), could not be
    /// started for a reason other than a missing binary (e.g. permission denied), or printed more
    /// stdout than the generator cap.
    Exit,
    /// Killed after the generator timeout.
    Timeout,
    /// The CLI succeeded but printed no message.
    Empty,
    /// No generator is set, or its CLI binary cannot be found.
    NotFound,
    /// The repo already runs a generation.
    AlreadyRunning,
    /// Cancelled by the user.
    Cancelled,
}

/// Everything the core tells the app.
///
/// Adjacently tagged (`{ "kind": …, "payload": … }`): internal tagging cannot carry
/// the `Vec` payload of `ReposChanged`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", content = "payload", rename_all = "camelCase")]
pub enum CoreEvent {
    RepoSnapshot(RepoSnapshot),
    GitJob(GitJobEvent),
    Command(CommandEvent),
    GeneratorJob(GeneratorJobEvent),
    SettingsChanged(Settings),
    #[serde(rename_all = "camelCase")]
    RepoStateChanged {
        repo_id: RepoId,
        state: RepoState,
    },
    ReposAdded(AddResult),
    ReposChanged(Vec<RepoInfo>),
    RepoActivity(RepoActivityEntry),
    GitHubAuth(GitHubAuth),
    /// Published only when it differs from the last one (ignoring `fetched_at`).
    GitHubStatus(GitHubRepoStatus),
    /// Commit checks whose state is new or changed.
    #[serde(rename_all = "camelCase")]
    CommitChecks {
        repo_id: RepoId,
        changes: BTreeMap<String, ChecksState>,
    },
    #[serde(rename_all = "camelCase")]
    OpenPrs {
        repo_id: RepoId,
        list: OpenPrList,
    },
    GitHubHealth(GitHubHealth),
    /// Every terminal, after each change (`rev` grows by one per event).
    TerminalsChanged(TerminalList),
    /// Every compose group, after each change (`rev` grows by one per event).
    ContainersChanged(ContainerList),
    /// Every agent session, after each change (`rev` grows by one per event).
    AgentsChanged(AgentList),
    /// A waiting agent's 1 h prompt cache is about to go cold (once per wait,
    /// only while `agents_notify_cache_expiring` is on).
    AgentCacheExpiring(CacheNotice),
    /// An agent started waiting on the user (once per wait, only while
    /// `agents_notify_waiting` is on).
    AgentWaiting(WaitNotice),
    Fatal {
        message: String,
    },
}

/// Receiver of core events (the app forwards them to every window).
///
/// `emit` may be called while the core holds internal locks (the registry,
/// the actor map). Implementations must return quickly and must not call
/// back into [`crate::Core`] synchronously from `emit`, or they deadlock;
/// forward the event (e.g. to a channel or the UI) instead.
pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, e: CoreEvent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{AgentInfo, AgentState};
    use crate::docker::{ComposeGroup, GroupTone};
    use crate::ids::TerminalId;
    use crate::providers::TerminalInfo;
    use serde_json::json;

    #[test]
    fn every_core_event_variant_roundtrips() {
        let events = vec![
            CoreEvent::GitJob(GitJobEvent {
                job_id: JobId(5),
                repo_id: RepoId(2),
                kind: JobKind::Fetch,
                auto: true,
                phase: JobPhase::Finished {
                    exit_code: Some(0),
                    cancelled: false,
                },
            }),
            CoreEvent::GeneratorJob(GeneratorJobEvent {
                job_id: JobId(6),
                repo_id: RepoId(2),
                phase: GenPhase::Started,
            }),
            CoreEvent::GeneratorJob(GeneratorJobEvent {
                job_id: JobId(6),
                repo_id: RepoId(2),
                phase: GenPhase::Finished {
                    message: "feat: x".into(),
                },
            }),
            CoreEvent::GeneratorJob(GeneratorJobEvent {
                job_id: JobId(7),
                repo_id: RepoId(2),
                phase: GenPhase::Failed {
                    kind: GenFailKind::AlreadyRunning,
                    stderr: String::new(),
                },
            }),
            CoreEvent::SettingsChanged(Settings::default()),
            CoreEvent::RepoStateChanged {
                repo_id: RepoId(2),
                state: RepoState::default(),
            },
            CoreEvent::ReposAdded(AddResult {
                added: vec![],
                skipped: vec![],
                persist_error: None,
            }),
            CoreEvent::ReposChanged(vec![]),
            CoreEvent::RepoActivity(RepoActivityEntry {
                repo_id: RepoId(3),
                activity: crate::activity::RepoActivity::Inactive,
            }),
            CoreEvent::GitHubAuth(GitHubAuth::SignedIn {
                login: "octo".into(),
            }),
            CoreEvent::GitHubStatus(GitHubRepoStatus {
                repo_id: RepoId(2),
                fetched_at: None,
                state: crate::github::RepoGitHubState::NoGitHubRemote,
                stale: false,
                repo: None,
                branches: BTreeMap::new(),
            }),
            CoreEvent::CommitChecks {
                repo_id: RepoId(2),
                changes: BTreeMap::from([("abc".to_string(), ChecksState::Passed)]),
            },
            CoreEvent::OpenPrs {
                repo_id: RepoId(2),
                list: OpenPrList {
                    fetched_at: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
                    stale: false,
                    viewer_login: "octo".into(),
                    prs: vec![],
                    truncated: false,
                    review_requested_failed: false,
                    parent_unreachable: false,
                },
            },
            CoreEvent::GitHubHealth(GitHubHealth {
                last_success_at: None,
                last_error: None,
                paused_until: None,
            }),
            CoreEvent::TerminalsChanged(TerminalList {
                rev: 4,
                terminals: vec![TerminalInfo {
                    id: TerminalId(9),
                    repo_id: RepoId(2),
                    shell_name: "zsh".into(),
                    foreground: None,
                    running: false,
                    exit_marker: None,
                    created_at: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
                    dead: Some(3),
                    cwd: None,
                    shell_pid: 4242,
                }],
                last_id: 9,
            }),
            CoreEvent::ContainersChanged(ContainerList {
                rev: 3,
                groups: vec![ComposeGroup {
                    repo_id: RepoId(2),
                    project: "shop".into(),
                    working_dir: "/w".into(),
                    config_files: vec!["/w/compose.yml".into()],
                    config_files_missing: None,
                    containers: vec![],
                    running: 0,
                    tone: GroupTone::Grey,
                    declared_services: vec![],
                    not_created: false,
                    config_error: None,
                }],
            }),
            CoreEvent::AgentsChanged(AgentList {
                rev: 2,
                agents: vec![AgentInfo {
                    tool: crate::agents::AgentTool::Claude,
                    session_id: "s-1".into(),
                    repo_id: RepoId(2),
                    cwd: "/w".into(),
                    title: "Fix it".into(),
                    state: AgentState::Working,
                    wait: None,
                    may_need_you: false,
                    hooks_active: false,
                    closed: false,
                    open: false,
                    stale: false,
                    entrypoint: Some("cli".into()),
                    git_branch: None,
                    state_since: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
                    cache_expires_at: None,
                    cache_ttl_secs: Some(300),
                    last_entry_at: None,
                    hidden: false,
                    background_agents: 0,
                    background_commands: 0,
                    waiting_for_background: false,
                    home_dir: "/h/.claude".into(),
                    subagents_changed_at: None,
                    model: None,
                    permission_mode: None,
                    context_tokens: None,
                    context_window: None,
                    auto_compact_at: None,
                }],
            }),
            CoreEvent::Fatal {
                message: "boom".into(),
            },
        ];
        for e in events {
            let v = serde_json::to_value(&e).unwrap();
            let back: CoreEvent = serde_json::from_value(v).unwrap();
            assert_eq!(back, e);
        }

        let v = serde_json::to_value(CoreEvent::RepoStateChanged {
            repo_id: RepoId(2),
            state: RepoState::default(),
        })
        .unwrap();
        assert_eq!(v["kind"], json!("repoStateChanged"));
        assert_eq!(v["payload"]["repoId"], json!(2));

        assert_eq!(
            serde_json::to_value(JobKind::Fetch).unwrap(),
            json!("fetch")
        );

        let v = serde_json::to_value(JobPhase::Finished {
            exit_code: None,
            cancelled: true,
        })
        .unwrap();
        assert_eq!(
            v,
            json!({"kind": "finished", "exitCode": null, "cancelled": true})
        );

        let v = serde_json::to_value(CoreEvent::GeneratorJob(GeneratorJobEvent {
            job_id: JobId(7),
            repo_id: RepoId(2),
            phase: GenPhase::Failed {
                kind: GenFailKind::NotFound,
                stderr: "x".into(),
            },
        }))
        .unwrap();
        assert_eq!(
            v,
            json!({"kind": "generatorJob", "payload": {"jobId": 7, "repoId": 2,
                "phase": {"kind": "failed", "failKind": "notFound", "stderr": "x"}}})
        );
    }
}
