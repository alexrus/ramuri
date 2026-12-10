//! Ramuri core: repo registry, snapshots, settings, persistence.

pub mod activity;
pub mod agents;
pub mod branch_ops;
pub mod branch_view;
pub mod details;
pub mod diff;
pub mod docker;
pub mod editor;
pub mod env;
pub mod generator;
pub mod github;
pub mod ids;
pub mod merge;
pub mod persist;
pub mod providers;
pub mod queries;
pub mod registry;
pub mod remote;
mod repo_path;
pub mod repo_state;
pub mod runtime;
pub mod settings;
pub mod snapshot;
pub mod stash;
pub mod terminals;
pub mod worktree_add;

pub use activity::{
    compute_activity, ActivityInputs, ActivityReason, RepoActivity, DEACTIVATION_GRACE,
};
pub use agents::{
    AgentDetail, AgentEvent, AgentEventKind, AgentInfo, AgentList, AgentState, AgentWait,
    FileTouched, HooksStatus, ACTIVITY_LIMIT,
};
pub use branch_ops::{
    checkout_remote, create_branch, switch_branch, DeleteImpact, DeleteResult, SwitchError,
    SwitchMode,
};
pub use branch_view::FileGroupMatcher;
pub use details::{
    host_of, parse_count_objects, read_commits, read_stats, BranchDetails, CommitSummary,
    RemoteInfo, RepoStats, StatsError,
};
pub use editor::{EditorError, KnownEditor};
pub use env::{resolve_login_env, EnvError, ProcEnv};
pub use generator::GeneratorAvailability;
pub use github::{
    parse_github_remote, read_remote_urls, BranchGitHub, BranchPr, CreatePrBlocked, GitHubAuth,
    GitHubError, GitHubHealth, GitHubInterest, GitHubRepo, GitHubRepoStatus, HealthError,
    HistoryInterest, OpenPr, OpenPrList, ParentRepo, PrState, PrStatus, RemotePr, RemoteRef,
    RepoGitHubState, RepoSlug,
};
pub use ids::{RepoId, TerminalId};
pub use persist::{quarantine, read_json, write_json_atomic, LoadOutcome};
pub use providers::{
    AgentProvider, ChecksState, ContainerChange, ContainerProvider, ExitMarker, Foreground,
    NoAgents, NoContainers, NoTerminals, TerminalInfo, TerminalList, TerminalProvider,
};
pub use queries::{
    check_name, file_view, last_commit_for_path, list_files, worktree_files, write_file,
    FileContent, FileListing, FileStatus, FileView, GutterMark, LastCommit, LineCounts, MarkKind,
    NameCheck, WorktreeFile, WorktreeFiles, WriteOutcome,
};
pub use registry::{AddResult, Registry, RegistryError, RepoInfo, SkipReason, Skipped};
pub use remote::{GitErrorKind, OpError};
pub use repo_state::{
    base_override_changed, delete_repo_files, load_repo_state, repo_dir, update_repo_state,
    FetchFailure, LastFetch, RepoState,
};
pub use runtime::{
    Core, CoreEvent, CoreOptions, ErrorKind as SnapshotErrorKind, EventSink, GenFailKind, GenPhase,
    GeneratorJobEvent, GitJobEvent, GitOutput, JobId, JobKind, JobPhase, QueryCtx,
    RepoActivityEntry, RepoHandle, RepoSnapshot, RepoStateError, RunError, RunOpts, ScanFn,
    SnapshotStatus, StartError, Tuning, Versioned, WorktreeError,
};
pub use settings::{
    default_file_groups, load_settings, update_settings, CommitGenerator, DetailsPosition,
    ExternalEditor, FileGroup, GeneratorModel, PullMode, Settings, SettingsError, StagedPosition,
    Theme, UiSettings, AUTO_FETCH_INTERVALS, AUTO_FETCH_INTERVAL_DEFAULT,
    COLLAPSE_THRESHOLD_DEFAULT, COLLAPSE_THRESHOLD_MAX, COLLAPSE_THRESHOLD_MIN, SOURCE_GROUP,
};
pub use snapshot::{
    scan_repo, BaseInfo, BaseSource, Head, LinkedWorktree, LocalBranch, Operation, RemoteBranch,
    RepoData, ScanError, Upstream, WorktreeCounts,
};
pub use stash::{StashEntry, StashList};
pub use terminals::{
    OutputSink, RunningProcess, TerminalBuffer, TerminalCommand, TerminalError, Terminals,
    TerminalsConfig,
};
