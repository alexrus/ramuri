//! One Tauri command per `Core` method. Every core call runs on the blocking
//! pool, so the UI never waits on Git. Errors are the core error's `Display`.

use std::path::PathBuf;
use std::sync::Arc;

use branchkite_core::{
    AddResult, Core, JobId, RepoId, RepoInfo, RepoSnapshot, RepoState, Settings,
};
use serde_json::{json, Value};
use tauri::{AppHandle, Runtime, State};

use crate::{AppState, Ready};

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

/// The startup failure message, or `None` once the core runs. Waits for
/// startup to finish, so the answer is definite.
#[tauri::command]
pub async fn get_fatal(state: State<'_, AppState>) -> Result<Option<String>, String> {
    Ok(match state.ready().await {
        Ready::Core(_) => None,
        Ready::Fatal(fatal) => Some(fatal.0),
    })
}

/// Focuses the Settings window, or opens it (same as "Settings…" in the app menu).
#[tauri::command]
pub async fn open_settings<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    crate::windows::open_settings(&app)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
