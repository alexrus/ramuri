//! One Tauri command per `Core` method. Every core call runs on the blocking
//! pool, so the UI never waits on Git. Errors are the core error's `Display`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use ramuri_core::agents::{AgentDetail, AgentList, HooksDirStatus};
use ramuri_core::branch_view::commit::CommitInfo;
use ramuri_core::branch_view::graph::{GraphScope, RepoGraphPage};
use ramuri_core::branch_view::history::BranchHistory;
use ramuri_core::branch_view::writes::DiscardSide;
use ramuri_core::diff::{DiffSide, FileDiff, FileDiffResult};
use ramuri_core::docker::{
    ContainerAction, ContainerDetails, ContainerKey, ContainerList, ContainerStats, GroupAction,
    LogRange, LogStreamId, LogTarget,
};
use ramuri_core::merge::{ConflictFile, OperationInfo};
use ramuri_core::worktree_add::NewWorktree;
use ramuri_core::{
    AddResult, BranchDetails, ChecksState, Core, CreatePrBlocked, DeleteImpact, DeleteResult,
    FileListing, FileView, GeneratorAvailability, GitHubAuth, GitHubError, GitHubHealth,
    GitHubInterest, GitHubRepoStatus, GitOutput, JobId, KnownEditor, LastCommit, NameCheck,
    OpError, OpenPrList, RemotePr, RemoteRef, RepoActivityEntry, RepoId, RepoInfo, RepoSnapshot,
    RepoState, RepoStats, RunningProcess, Settings, StashList, SwitchError, SwitchMode, TerminalId,
    TerminalList, Versioned, WorktreeFiles, WriteOutcome,
};
use serde_json::{json, Value};
use tauri::ipc::JavaScriptChannelId;
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Runtime, State, Webview};
use tauri_plugin_opener::OpenerExt;

use crate::terminals::{is_web_link, with_header, ChannelSink};
use crate::{AppState, Ready};
use ramuri_core::OutputSink;

/// Runs `f` with the core on the blocking pool.
async fn with_core<T, F>(state: &AppState, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Core) -> Result<T, String> + Send + 'static,
{
    let core: Arc<Core> = state.core().await?;
    tauri::async_runtime::spawn_blocking(move || f(&core))
        .await
        .map_err(|err| err.to_string())?
}

/// Like [`with_core`], for operations whose error is the tagged [`OpError`].
async fn with_op_core<T, F>(state: &AppState, f: F) -> Result<T, OpError>
where
    T: Send + 'static,
    F: FnOnce(&Core) -> Result<T, OpError> + Send + 'static,
{
    let core: Arc<Core> = state.core().await.map_err(OpError::other)?;
    tauri::async_runtime::spawn_blocking(move || f(&core))
        .await
        .map_err(|err| OpError::other(err.to_string()))?
}

#[tauri::command]
pub async fn list_repos(state: State<'_, AppState>) -> Result<Vec<RepoInfo>, String> {
    with_core(&state, |core| Ok(core.list_repos())).await
}

#[tauri::command]
pub async fn add_repos(
    state: State<'_, AppState>,
    paths: Vec<PathBuf>,
) -> Result<AddResult, String> {
    with_core(&state, move |core| Ok(core.add_repos(&paths))).await
}

#[tauri::command]
pub async fn remove_repo(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), String> {
    with_core(&state, move |core| {
        core.remove_repo(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn remove_worktree(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), String> {
    with_core(&state, move |core| {
        core.remove_worktree(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn add_worktree(
    state: State<'_, AppState>,
    repo_id: RepoId,
    spec: NewWorktree,
) -> Result<PathBuf, String> {
    with_core(&state, move |core| {
        core.add_worktree(repo_id, spec).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn prune_worktrees(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), String> {
    with_core(&state, move |core| {
        core.prune_worktrees(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn locate_repo(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: PathBuf,
) -> Result<RepoInfo, String> {
    with_core(&state, move |core| {
        core.locate_repo(repo_id, &path).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_snapshots(state: State<'_, AppState>) -> Result<Vec<RepoSnapshot>, String> {
    with_core(&state, |core| Ok(core.get_snapshots())).await
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    with_core(&state, |core| Ok(core.get_settings())).await
}

/// Applies an RFC 7386 merge patch to the settings.
#[tauri::command]
pub async fn update_settings(state: State<'_, AppState>, patch: Value) -> Result<Settings, String> {
    with_core(&state, move |core| {
        core.update_settings(patch).map_err(|e| e.to_string())
    })
    .await
}

/// `None` for an unknown repo id.
#[tauri::command]
pub async fn get_repo_state(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Option<RepoState>, String> {
    with_core(&state, move |core| Ok(core.get_repo_state(repo_id))).await
}

/// Applies an RFC 7386 merge patch to the repo's state.
#[tauri::command]
pub async fn update_repo_state(
    state: State<'_, AppState>,
    repo_id: RepoId,
    patch: Value,
) -> Result<RepoState, String> {
    with_core(&state, move |core| {
        core.update_repo_state(repo_id, patch)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Gives `repo_id` scan priority and persists `selection` as `ui.lastSelection`.
#[tauri::command]
pub async fn set_selection(
    state: State<'_, AppState>,
    selection: Value,
    repo_id: Option<RepoId>,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.set_selected_repo(repo_id);
        core.update_settings(json!({ "ui": { "lastSelection": selection } }))
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn cancel_git_job(
    state: State<'_, AppState>,
    repo_id: RepoId,
    job_id: JobId,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.cancel_git_job(repo_id, job_id)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Every repo's activity (for a window that just opened).
#[tauri::command]
pub async fn get_activity(state: State<'_, AppState>) -> Result<Vec<RepoActivityEntry>, String> {
    with_core(&state, |core| Ok(core.get_activity())).await
}

#[tauri::command]
pub async fn activate_repo(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<RepoState, String> {
    with_core(&state, move |core| {
        core.activate_repo(repo_id).map_err(|e| e.to_string())
    })
    .await
}

/// Closes the repo's terminals, then marks it deactivated.
#[tauri::command]
pub async fn deactivate_repo(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<RepoState, String> {
    with_core(&state, move |core| {
        core.deactivate_repo(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn rescan_repo(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), String> {
    with_core(&state, move |core| {
        core.rescan_repo(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_worktree_files(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Versioned<WorktreeFiles>, String> {
    with_core(&state, move |core| {
        core.get_worktree_files(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_file_listing(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Versioned<FileListing>, String> {
    with_core(&state, move |core| {
        core.get_file_listing(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_file_view(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: String,
) -> Result<Versioned<FileView>, String> {
    with_core(&state, move |core| {
        core.get_file_view(repo_id, &path)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_last_commit_for_path(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: String,
) -> Result<Option<LastCommit>, String> {
    with_core(&state, move |core| {
        core.get_last_commit_for_path(repo_id, &path)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn write_file(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: String,
    text: String,
    expected_stamp: String,
) -> Result<WriteOutcome, String> {
    with_core(&state, move |core| {
        core.write_file(repo_id, &path, text, expected_stamp)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_file_diff(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: String,
    orig_path: Option<String>,
    side: DiffSide,
    full: bool,
) -> Result<Versioned<FileDiffResult>, String> {
    with_core(&state, move |core| {
        core.get_file_diff(repo_id, &path, orig_path.as_deref(), side, full)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_commit_file_diff(
    state: State<'_, AppState>,
    repo_id: RepoId,
    sha: String,
    path: String,
    orig_path: Option<String>,
    full: bool,
) -> Result<FileDiff, String> {
    with_core(&state, move |core| {
        core.get_commit_file_diff(repo_id, &sha, &path, orig_path.as_deref(), full)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn stage(
    state: State<'_, AppState>,
    repo_id: RepoId,
    paths: Vec<String>,
) -> Result<GitOutput, String> {
    with_core(&state, move |core| {
        core.stage(repo_id, paths).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn unstage(
    state: State<'_, AppState>,
    repo_id: RepoId,
    paths: Vec<String>,
) -> Result<GitOutput, String> {
    with_core(&state, move |core| {
        core.unstage(repo_id, paths).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn discard(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: String,
    orig_path: Option<String>,
    side: DiscardSide,
) -> Result<GitOutput, String> {
    with_core(&state, move |core| {
        core.discard(repo_id, path, orig_path, side)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn commit(
    state: State<'_, AppState>,
    repo_id: RepoId,
    message: String,
    amend: bool,
) -> Result<GitOutput, String> {
    with_core(&state, move |core| {
        core.commit(repo_id, message, amend)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_branch_history(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
    cursor: Option<String>,
) -> Result<Versioned<BranchHistory>, String> {
    with_core(&state, move |core| {
        core.get_branch_history(repo_id, &branch, cursor.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_commit(
    state: State<'_, AppState>,
    repo_id: RepoId,
    sha: String,
) -> Result<CommitInfo, String> {
    with_core(&state, move |core| {
        core.get_commit(repo_id, &sha).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_repo_graph(
    state: State<'_, AppState>,
    repo_id: RepoId,
    scope: GraphScope,
    tips: Option<Vec<String>>,
    offset: u32,
) -> Result<RepoGraphPage, String> {
    with_core(&state, move |core| {
        core.get_repo_graph(repo_id, scope, tips, offset)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn detect_generators(
    state: State<'_, AppState>,
) -> Result<GeneratorAvailability, String> {
    with_core(&state, |core| Ok(core.detect_generators())).await
}

#[tauri::command]
pub async fn generate_commit_message(
    state: State<'_, AppState>,
    repo_id: RepoId,
    amend: bool,
) -> Result<JobId, String> {
    with_core(&state, move |core| {
        core.generate_commit_message(repo_id, amend)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn cancel_generation(state: State<'_, AppState>, job_id: JobId) -> Result<(), String> {
    with_core(&state, move |core| {
        core.cancel_generation(job_id);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn check_branch_name(
    state: State<'_, AppState>,
    repo_id: RepoId,
    name: String,
) -> Result<NameCheck, String> {
    with_core(&state, move |core| {
        core.check_branch_name(repo_id, &name)
            .map_err(|e| e.to_string())
    })
    .await
}

/// The error is the tagged [`SwitchError`] object, not a string.
#[tauri::command]
pub async fn switch_branch(
    state: State<'_, AppState>,
    repo_id: RepoId,
    name: String,
    mode: SwitchMode,
) -> Result<(), SwitchError> {
    let core = state.core().await.map_err(git_error)?;
    tauri::async_runtime::spawn_blocking(move || core.switch_branch(repo_id, &name, mode))
        .await
        .map_err(|e| git_error(e.to_string()))?
}

/// The error is the tagged [`SwitchError`] object, not a string.
#[tauri::command]
pub async fn checkout_remote_branch(
    state: State<'_, AppState>,
    repo_id: RepoId,
    remote: String,
    name: String,
    local_name: String,
    mode: SwitchMode,
) -> Result<(), SwitchError> {
    let core = state.core().await.map_err(git_error)?;
    tauri::async_runtime::spawn_blocking(move || {
        core.checkout_remote_branch(repo_id, &remote, &name, &local_name, mode)
    })
    .await
    .map_err(|e| git_error(e.to_string()))?
}

/// The error is the tagged [`SwitchError`] object, not a string.
#[tauri::command]
pub async fn create_branch(
    state: State<'_, AppState>,
    repo_id: RepoId,
    name: String,
    from: Option<String>,
    mode: SwitchMode,
) -> Result<(), SwitchError> {
    let core = state.core().await.map_err(git_error)?;
    tauri::async_runtime::spawn_blocking(move || core.create_branch(repo_id, &name, from, mode))
        .await
        .map_err(|e| git_error(e.to_string()))?
}

/// A failure outside Git itself (no core, join error) as a `SwitchError`.
fn git_error(stderr: String) -> SwitchError {
    SwitchError::Git {
        stderr,
        stashed: None,
    }
}

#[tauri::command]
pub async fn list_terminals(state: State<'_, AppState>) -> Result<TerminalList, String> {
    with_core(&state, |core| Ok(core.list_terminals())).await
}

#[tauri::command]
pub async fn close_terminals(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), String> {
    with_core(&state, move |core| {
        core.close_terminals(repo_id);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn get_github_statuses(
    state: State<'_, AppState>,
) -> Result<Vec<GitHubRepoStatus>, String> {
    with_core(&state, |core| Ok(core.get_github_statuses())).await
}

/// Like [`with_core`], for GitHub operations whose error is a tagged object.
/// `fatal` is the error when the core failed to start.
async fn with_tagged_core<T, E, F>(state: &AppState, fatal: E, f: F) -> Result<T, E>
where
    T: Send + 'static,
    E: Send + 'static,
    F: FnOnce(&Core) -> Result<T, E> + Send + 'static,
{
    let Ok(core) = state.core().await else {
        return Err(fatal);
    };
    match tauri::async_runtime::spawn_blocking(move || f(&core)).await {
        Ok(result) => result,
        Err(_) => Err(fatal),
    }
}

fn fatal_github() -> GitHubError {
    GitHubError::Request {
        message: "Ramuri core is not running".into(),
    }
}

#[tauri::command]
pub async fn get_github_auth(state: State<'_, AppState>) -> Result<GitHubAuth, String> {
    with_core(&state, |core| Ok(core.get_github_auth())).await
}

#[tauri::command]
pub async fn get_github_health(state: State<'_, AppState>) -> Result<GitHubHealth, String> {
    with_core(&state, |core| Ok(core.get_github_health())).await
}

#[tauri::command]
pub async fn github_check_again(state: State<'_, AppState>) -> Result<(), String> {
    with_core(&state, |core| {
        core.github_check_again();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn get_commit_checks(
    state: State<'_, AppState>,
    repo_id: RepoId,
    shas: Vec<String>,
) -> Result<BTreeMap<String, ChecksState>, GitHubError> {
    with_tagged_core(&state, fatal_github(), move |core| {
        core.get_commit_checks(repo_id, shas)
    })
    .await
}

#[tauri::command]
pub async fn get_open_prs(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Option<OpenPrList>, GitHubError> {
    with_tagged_core(&state, fatal_github(), move |core| {
        core.get_open_prs(repo_id)
    })
    .await
}

#[tauri::command]
pub async fn get_branch_prs(
    state: State<'_, AppState>,
    repo_id: RepoId,
    refs: Vec<RemoteRef>,
) -> Result<BTreeMap<String, Option<RemotePr>>, GitHubError> {
    with_tagged_core(&state, fatal_github(), move |core| {
        core.get_branch_prs(repo_id, refs)
    })
    .await
}

#[tauri::command]
pub async fn set_github_interest(
    state: State<'_, AppState>,
    repo_id: RepoId,
    interest: GitHubInterest,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.set_github_interest(repo_id, interest);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn clear_github_interest(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.clear_github_interest(repo_id);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn create_pr_url(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
) -> Result<String, CreatePrBlocked> {
    with_tagged_core(&state, CreatePrBlocked::Hidden, move |core| {
        core.create_pr_url(repo_id, &branch)
    })
    .await
}

/// Opens `url` in the default browser; only `https://github.com/` URLs pass.
#[tauri::command]
pub fn open_github_url<R: Runtime>(app: AppHandle<R>, url: String) -> Result<(), String> {
    if !ramuri_core::github::links::is_openable_github_url(&url) {
        return Err("Not a GitHub URL".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| err.to_string())
}

/// Remote and merge operations: the error is the tagged [`OpError`] object.
#[tauri::command]
pub async fn fetch_repo(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), OpError> {
    with_op_core(&state, move |core| core.fetch_repo(repo_id)).await
}

#[tauri::command]
pub async fn pull_branch(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
    stash_first: bool,
) -> Result<(), OpError> {
    with_op_core(&state, move |core| {
        core.pull_branch(repo_id, &branch, stash_first)
    })
    .await
}

#[tauri::command]
pub async fn push_branch(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
) -> Result<(), OpError> {
    with_op_core(&state, move |core| core.push_branch(repo_id, &branch)).await
}

#[tauri::command]
pub async fn merge_into_active(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
    stash_first: bool,
) -> Result<(), OpError> {
    with_op_core(&state, move |core| {
        core.merge_into_active(repo_id, &branch, stash_first)
    })
    .await
}

#[tauri::command]
pub async fn continue_rebase(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), OpError> {
    with_op_core(&state, move |core| core.continue_rebase(repo_id)).await
}

#[tauri::command]
pub async fn abort_operation(state: State<'_, AppState>, repo_id: RepoId) -> Result<(), OpError> {
    with_op_core(&state, move |core| core.abort_operation(repo_id)).await
}

#[tauri::command]
pub async fn delete_branch(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
    also_remote: bool,
) -> Result<DeleteResult, OpError> {
    with_op_core(&state, move |core| {
        core.delete_branch(repo_id, &branch, also_remote)
    })
    .await
}

#[tauri::command]
pub async fn rename_branch(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
    new_name: String,
) -> Result<(), OpError> {
    with_op_core(&state, move |core| {
        core.rename_branch(repo_id, &branch, &new_name)
    })
    .await
}

#[tauri::command]
pub async fn apply_stash(
    state: State<'_, AppState>,
    repo_id: RepoId,
    index: u32,
    sha: String,
) -> Result<(), OpError> {
    with_op_core(&state, move |core| core.apply_stash(repo_id, index, &sha)).await
}

#[tauri::command]
pub async fn drop_stash(
    state: State<'_, AppState>,
    repo_id: RepoId,
    index: u32,
    sha: String,
) -> Result<(), OpError> {
    with_op_core(&state, move |core| core.drop_stash(repo_id, index, &sha)).await
}

#[tauri::command]
pub async fn get_remote_names(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Vec<String>, String> {
    with_core(&state, move |core| {
        core.get_remote_names(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_operation_info(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Versioned<OperationInfo>, String> {
    with_core(&state, move |core| {
        core.get_operation_info(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_conflict_file(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: String,
) -> Result<Versioned<ConflictFile>, String> {
    with_core(&state, move |core| {
        core.get_conflict_file(repo_id, &path)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_delete_impact(
    state: State<'_, AppState>,
    repo_id: RepoId,
    branch: String,
    also_remote: bool,
) -> Result<Versioned<DeleteImpact>, String> {
    with_core(&state, move |core| {
        core.get_delete_impact(repo_id, &branch, also_remote)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn list_stashes(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Versioned<StashList>, String> {
    with_core(&state, move |core| {
        core.list_stashes(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_repo_stats(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Versioned<RepoStats>, String> {
    with_core(&state, move |core| {
        core.get_repo_stats(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_branch_details(
    state: State<'_, AppState>,
    repo_id: RepoId,
    shas: Vec<String>,
) -> Result<Versioned<BranchDetails>, String> {
    with_core(&state, move |core| {
        core.get_branch_details(repo_id, shas)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Reveals the repo root in the system file manager.
#[tauri::command]
pub async fn reveal_repo<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<(), String> {
    let root = with_core(&state, move |core| {
        core.list_repos()
            .into_iter()
            .find(|r| r.id == repo_id)
            .map(|r| r.root)
            .ok_or_else(|| "Unknown repository".to_string())
    })
    .await?;
    app.opener()
        .reveal_item_in_dir(root)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn detect_editors(state: State<'_, AppState>) -> Result<Vec<KnownEditor>, String> {
    with_core(&state, |core| Ok(core.detect_editors())).await
}

/// `path` is relative to the repo root.
#[tauri::command]
pub async fn open_in_editor(
    state: State<'_, AppState>,
    repo_id: RepoId,
    path: String,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.open_in_editor(repo_id, std::path::Path::new(&path))
            .map_err(|e| e.to_string())
    })
    .await
}

/// The startup failure message, or `None` once the core runs. Waits for
/// startup to finish, so the answer is definite.
#[tauri::command]
pub async fn get_fatal(state: State<'_, AppState>) -> Result<Option<String>, String> {
    Ok(match state.ready().await {
        Ready::Core(_) => None,
        Ready::Fatal(fatal) => Some(fatal.0),
    })
}

/// Focuses the Settings window, or opens it (same as "Settings…" in the app
/// menu). With `section`, the window also scrolls to that section.
#[tauri::command]
pub async fn open_settings<R: Runtime>(
    app: AppHandle<R>,
    section: Option<String>,
) -> Result<(), String> {
    crate::windows::open_settings_at(&app, section.as_deref())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_terminal(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<TerminalId, String> {
    with_core(&state, move |core| {
        core.open_terminal(repo_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn write_terminal(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
    data: String,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.write_terminal(terminal_id, data.as_bytes())
            .map_err(|e| e.to_string())
    })
    .await
}

/// xterm `onBinary`: raw bytes, not UTF-8 text.
#[tauri::command]
pub async fn write_terminal_binary(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
    data: Vec<u8>,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.write_terminal(terminal_id, &data)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn resize_terminal(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.resize_terminal(terminal_id, cols, rows)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn interrupt_terminal(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.interrupt_terminal(terminal_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn clear_terminal(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.clear_terminal(terminal_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn close_terminal(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.close_terminal(terminal_id).map_err(|e| e.to_string())
    })
    .await
}

/// Raw bytes: the 8-byte little-endian offset of the first byte, then the
/// buffer (JSON would inflate 2 MiB to about 8 MB).
#[tauri::command]
pub async fn get_terminal_buffer(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
) -> Result<Response, String> {
    with_core(&state, move |core| {
        let buffer = core
            .get_terminal_buffer(terminal_id)
            .map_err(|e| e.to_string())?;
        Ok(Response::new(with_header(buffer.offset, &buffer.bytes)))
    })
    .await
}

#[tauri::command]
pub async fn mark_terminal_seen(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.mark_terminal_seen(terminal_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn set_shown_terminal(
    state: State<'_, AppState>,
    terminal_id: Option<TerminalId>,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.set_shown_terminal(terminal_id)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Frames then arrive on `channel`, starting at the returned offset.
#[tauri::command]
pub async fn attach_terminal_output(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
    channel: Channel<Response>,
) -> Result<u64, String> {
    with_core(&state, move |core| {
        core.attach_terminal_output(terminal_id, Arc::new(ChannelSink(channel)))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn ack_terminal_output(
    state: State<'_, AppState>,
    terminal_id: TerminalId,
    offset: u64,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.ack_terminal_output(terminal_id, offset)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn running_processes(state: State<'_, AppState>) -> Result<Vec<RunningProcess>, String> {
    with_core(&state, |core| Ok(core.running_processes())).await
}

/// The sink of an optional JS channel. `Option<Channel>` is not a valid
/// command argument, so the id is resolved on the calling webview here.
fn output_sink<R: Runtime>(
    webview: &Webview<R>,
    id: Option<JavaScriptChannelId>,
) -> Option<Arc<dyn OutputSink>> {
    id.map(|id| {
        let channel: Channel<Response> = id.channel_on(webview.clone());
        Arc::new(ChannelSink(channel)) as Arc<dyn OutputSink>
    })
}

#[tauri::command]
pub async fn list_containers(state: State<'_, AppState>) -> Result<ContainerList, String> {
    with_core(&state, |core| Ok(core.list_containers())).await
}

/// Command output (if any) streams to `channel` in the terminal framing.
#[tauri::command]
pub async fn container_action<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
    repo_id: RepoId,
    key: ContainerKey,
    action: ContainerAction,
    channel: Option<JavaScriptChannelId>,
) -> Result<(), String> {
    let core: Arc<Core> = state.core().await?;
    let sink = output_sink(&webview, channel);
    core.container_action(repo_id, &key, action, sink)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn group_action<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
    repo_id: RepoId,
    project: String,
    action: GroupAction,
    channel: Option<JavaScriptChannelId>,
) -> Result<(), String> {
    let core: Arc<Core> = state.core().await?;
    let sink = output_sink(&webview, channel);
    core.group_action(repo_id, &project, action, sink)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn attach_container_logs(
    state: State<'_, AppState>,
    target: LogTarget,
    range: LogRange,
    timestamps: bool,
    channel: Channel<Response>,
) -> Result<LogStreamId, String> {
    with_core(&state, move |core| {
        core.attach_container_logs(target, range, timestamps, Arc::new(ChannelSink(channel)))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn detach_container_logs(
    state: State<'_, AppState>,
    id: LogStreamId,
) -> Result<(), String> {
    with_core(&state, move |core| {
        core.detach_container_logs(id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn container_details(
    state: State<'_, AppState>,
    repo_id: RepoId,
    key: ContainerKey,
) -> Result<ContainerDetails, String> {
    let core: Arc<Core> = state.core().await?;
    core.container_details(repo_id, &key)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn container_stats(
    state: State<'_, AppState>,
    repo_id: RepoId,
    key: ContainerKey,
) -> Result<ContainerStats, String> {
    let core: Arc<Core> = state.core().await?;
    core.container_stats(repo_id, &key)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn running_containers(
    state: State<'_, AppState>,
    repo_id: RepoId,
) -> Result<Vec<String>, String> {
    with_core(&state, move |core| Ok(core.running_containers(repo_id))).await
}

#[tauri::command]
pub async fn open_container_shell(
    state: State<'_, AppState>,
    repo_id: RepoId,
    key: ContainerKey,
) -> Result<TerminalId, String> {
    with_core(&state, move |core| core.open_container_shell(repo_id, &key)).await
}

#[tauri::command]
pub async fn list_agents(state: State<'_, AppState>) -> Result<AgentList, String> {
    with_core(&state, |core| Ok(core.list_agents())).await
}

#[tauri::command]
pub async fn agent_detail(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<AgentDetail>, String> {
    with_core(&state, move |core| Ok(core.agent_detail(&session_id))).await
}

/// Brings the app hosting a running session to the front.
#[tauri::command]
pub async fn focus_agent(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    with_core(&state, move |core| core.focus_agent(&session_id)).await
}

#[tauri::command]
pub async fn hide_agent(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    with_core(&state, move |core| {
        core.hide_agent(&session_id);
        Ok(())
    })
    .await
}

/// Opens a terminal running `claude --resume <id>` for a finished agent.
#[tauri::command]
pub async fn resume_agent(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<TerminalId, String> {
    with_core(&state, move |core| core.resume_agent(&session_id)).await
}

/// Hooks status of every watched Claude Code folder, the default one first.
#[tauri::command]
pub async fn agent_hooks_status(state: State<'_, AppState>) -> Result<Vec<HooksDirStatus>, String> {
    with_core(&state, |core| Ok(core.agent_hooks_status())).await
}

#[tauri::command]
pub async fn agent_hooks_preview(
    state: State<'_, AppState>,
    dir: String,
) -> Result<ramuri_core::agents::HooksPreview, String> {
    with_core(&state, move |core| core.agent_hooks_preview(&dir)).await
}

#[tauri::command]
pub async fn install_agent_hooks(state: State<'_, AppState>, dir: String) -> Result<(), String> {
    with_core(&state, move |core| core.install_agent_hooks(&dir)).await
}

#[tauri::command]
pub async fn remove_agent_hooks(state: State<'_, AppState>, dir: String) -> Result<(), String> {
    with_core(&state, move |core| core.remove_agent_hooks(&dir)).await
}

/// Opens a link clicked in a terminal; only `http://` and `https://` pass.
#[tauri::command]
pub fn open_terminal_link<R: Runtime>(app: AppHandle<R>, url: String) -> Result<(), String> {
    if !is_web_link(&url) {
        return Err("Not a web link".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| err.to_string())
}

/// The user confirmed "Quit Ramuri?": quits; the exit path closes every
/// terminal through `Core::shutdown`.
#[tauri::command]
pub fn confirm_quit<R: Runtime>(app: AppHandle<R>) {
    crate::quit::confirm_quit(&app);
}

/// Files gained or lost its last unsaved edit; a quit asks while it has one.
#[tauri::command]
pub fn set_unsaved_edits(state: State<'_, AppState>, has: bool) {
    state
        .unsaved_edits
        .store(has, std::sync::atomic::Ordering::SeqCst);
}

/// Hides the main window (File → Close with no terminal selected).
#[tauri::command]
pub fn hide_main_window<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    crate::windows::hide_main(&app).map_err(|err| err.to_string())
}
