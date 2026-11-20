//! BranchKite app glue: holds the [`Core`] in managed state, binds one Tauri
//! command per `Core` method and forwards core events to every window.

pub mod commands;
pub mod sink;

use std::path::PathBuf;
use std::sync::Arc;

use branchkite_core::{load_settings, Core, RepoId};
use tauri::ipc::Invoke;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::watch;

use crate::sink::TauriSink;

/// The outcome of starting the core.
#[derive(Clone)]
pub enum Ready {
    Core(Arc<Core>),
    /// The core could not start (git missing); holds the message for the UI.
    Fatal(FatalState),
}

/// Why the core could not start. The app keeps running and shows it.
#[derive(Clone, Debug)]
pub struct FatalState(pub String);

/// Managed state: empty until `Core::start` finishes on its blocking thread.
pub struct AppState {
    ready: watch::Receiver<Option<Ready>>,
}

impl AppState {
    /// Waits until the core started (or failed to).
    pub async fn ready(&self) -> Ready {
        let mut rx = self.ready.clone();
        let ready = match rx.wait_for(Option::is_some).await {
            Ok(ready) => ready.clone().expect("checked by wait_for"),
            // The startup thread panicked before publishing.
            Err(_) => Ready::Fatal(FatalState("BranchKite failed to start its core".into())),
        };
        ready
    }

    /// The running core, or `Err("fatal")` when it failed to start.
    pub async fn core(&self) -> Result<Arc<Core>, String> {
        match self.ready().await {
            Ready::Core(core) => Ok(core),
            Ready::Fatal(_) => Err("fatal".into()),
        }
    }
}

/// Manages [`AppState`] and starts the core on `data_dir` on a blocking
/// thread, so the window opens at once. Commands wait for the outcome.
///
/// The selected repo of the persisted `ui.lastSelection` (its `repoId`) gets
/// the first scan.
pub fn setup_core<R: Runtime>(app: &AppHandle<R>, data_dir: PathBuf) {
    let (tx, rx) = watch::channel(None);
    app.manage(AppState { ready: rx });
    let sink = Arc::new(TauriSink(app.clone()));
    // `Core::start` needs the multi-thread runtime but must not run inside
    // an async task; Tauri's runtime blocking pool satisfies both.
    tauri::async_runtime::spawn_blocking(move || {
        let selected = last_selected_repo(&data_dir);
        let ready = match Core::start(data_dir, sink, selected) {
            Ok(core) => Ready::Core(Arc::new(core)),
            Err(err) => Ready::Fatal(FatalState(err.to_string())),
        };
        tx.send_replace(Some(ready));
    });
}

/// `repoId` of the persisted selection, if any.
fn last_selected_repo(data_dir: &std::path::Path) -> Option<RepoId> {
    let selection = load_settings(data_dir).ui.last_selection?;
    serde_json::from_value(selection.get("repoId")?.clone()).ok()
}

/// The invoke handler with every BranchKite command.
pub fn invoke_handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::list_repos,
        commands::add_repos,
        commands::remove_repo,
        commands::locate_repo,
        commands::get_snapshots,
        commands::get_settings,
        commands::update_settings,
        commands::get_repo_state,
        commands::update_repo_state,
        commands::set_selection,
        commands::cancel_git_job,
        commands::get_fatal,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fatal_state_fails_core_calls() {
        let (_tx, rx) = watch::channel(Some(Ready::Fatal(FatalState(
            "git was not found on PATH".into(),
        ))));
        let state = AppState { ready: rx };

        let core = tauri::async_runtime::block_on(state.core());

        assert_eq!(core.err(), Some("fatal".to_string()));
        match tauri::async_runtime::block_on(state.ready()) {
            Ready::Fatal(FatalState(message)) => assert_eq!(message, "git was not found on PATH"),
            Ready::Core(_) => panic!("expected fatal"),
        }
    }
}
