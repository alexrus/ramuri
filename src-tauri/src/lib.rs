//! Ramuri app glue: holds the [`Core`] in managed state, binds one Tauri
//! command per `Core` method and forwards core events to every window.

pub mod commands;
pub mod data_dir;
pub mod menu;
pub mod quit;
pub mod sink;
pub mod terminals;
pub mod windows;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use ramuri_core::agents::AgentsConfig;
use ramuri_core::docker::DockerConfig;
use ramuri_core::github::service::GitHubConfig;
use ramuri_core::{load_settings, Core, CoreOptions, RepoId, TerminalsConfig};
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
    /// Set by the first [`AppState::shutdown_blocking`]; exit events can repeat.
    shut_down: AtomicBool,
    /// Set once a quit was confirmed (or needed no confirmation), so a later
    /// `applicationShouldTerminate:` quits without asking again.
    pub quit_confirmed: AtomicBool,
    /// Files has unsaved edits (set by the UI): a quit asks first.
    pub unsaved_edits: AtomicBool,
}

impl AppState {
    fn new(ready: watch::Receiver<Option<Ready>>) -> Self {
        AppState {
            ready,
            shut_down: AtomicBool::new(false),
            quit_confirmed: AtomicBool::new(false),
            unsaved_edits: AtomicBool::new(false),
        }
    }

    /// Runs `Core::shutdown` once, blocking the caller. Waits for a startup
    /// still in progress first (the login env can take seconds); a fatal
    /// startup has nothing to shut down. Later calls return at once.
    ///
    /// Must not run inside an async task (it blocks on the runtime).
    pub fn shutdown_blocking(&self) {
        if self.shut_down.swap(true, Ordering::SeqCst) {
            return;
        }
        tauri::async_runtime::block_on(async {
            if let Ready::Core(core) = self.ready().await {
                core.shutdown().await;
            }
        });
    }

    /// The core when it already started; `None` while starting or fatal.
    /// Never waits (used on the main thread by the quit flow).
    pub fn core_if_ready(&self) -> Option<Arc<Core>> {
        match self.ready.borrow().as_ref() {
            Some(Ready::Core(core)) => Some(Arc::clone(core)),
            _ => None,
        }
    }

    /// Waits until the core started (or failed to).
    pub async fn ready(&self) -> Ready {
        let mut rx = self.ready.clone();
        let ready = match rx.wait_for(Option::is_some).await {
            Ok(ready) => ready.clone().expect("checked by wait_for"),
            // The startup thread panicked before publishing.
            Err(_) => Ready::Fatal(FatalState("Ramuri failed to start its core".into())),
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
    let agents = Some(AgentsConfig::from_process(&data_dir));
    setup_core_with(
        app,
        data_dir,
        Some(GitHubConfig::default()),
        Some(TerminalsConfig::default()),
        Some(DockerConfig::default()),
        agents,
    );
}

/// [`setup_core`] with injectable service configs. `github: None` starts no
/// GitHub service (no `gh`, no network): what the Tauri integration tests use.
/// `terminals: None` starts no terminal service; the integration tests pass a
/// config with a fixed shell and a temp `HOME`, so no user dotfiles are read.
/// `docker: None` starts no Docker service (no `docker` binary is run).
/// `agents: None` starts no agents service (the real `~/.claude` is never read).
pub fn setup_core_with<R: Runtime>(
    app: &AppHandle<R>,
    data_dir: PathBuf,
    github: Option<GitHubConfig>,
    terminals: Option<TerminalsConfig>,
    docker: Option<DockerConfig>,
    agents: Option<AgentsConfig>,
) {
    let (tx, rx) = watch::channel(None);
    app.manage(AppState::new(rx));
    let sink = Arc::new(TauriSink::new(app.clone()));
    // `Core::start_with` needs the multi-thread runtime but must not run inside
    // an async task; Tauri's runtime blocking pool satisfies both.
    tauri::async_runtime::spawn_blocking(move || {
        let selected = last_selected_repo(&data_dir);
        let options = CoreOptions {
            github,
            terminals_config: terminals,
            docker,
            agents_config: agents,
            ..CoreOptions::default()
        };
        let ready = match Core::start_with(data_dir, sink, selected, options) {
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

/// The invoke handler with every Ramuri command.
pub fn invoke_handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::list_repos,
        commands::add_repos,
        commands::remove_repo,
        commands::remove_worktree,
        commands::add_worktree,
        commands::prune_worktrees,
        commands::locate_repo,
        commands::get_snapshots,
        commands::get_settings,
        commands::update_settings,
        commands::get_repo_state,
        commands::update_repo_state,
        commands::set_selection,
        commands::cancel_git_job,
        commands::get_activity,
        commands::activate_repo,
        commands::deactivate_repo,
        commands::rescan_repo,
        commands::get_worktree_files,
        commands::get_file_listing,
        commands::get_file_view,
        commands::get_last_commit_for_path,
        commands::write_file,
        commands::get_file_diff,
        commands::get_commit_file_diff,
        commands::stage,
        commands::unstage,
        commands::discard,
        commands::commit,
        commands::get_branch_history,
        commands::get_commit,
        commands::get_repo_graph,
        commands::detect_generators,
        commands::generate_commit_message,
        commands::cancel_generation,
        commands::check_branch_name,
        commands::switch_branch,
        commands::checkout_remote_branch,
        commands::create_branch,
        commands::list_terminals,
        commands::close_terminals,
        commands::open_terminal,
        commands::write_terminal,
        commands::write_terminal_binary,
        commands::resize_terminal,
        commands::interrupt_terminal,
        commands::clear_terminal,
        commands::close_terminal,
        commands::get_terminal_buffer,
        commands::mark_terminal_seen,
        commands::set_shown_terminal,
        commands::attach_terminal_output,
        commands::ack_terminal_output,
        commands::running_processes,
        commands::list_containers,
        commands::container_action,
        commands::group_action,
        commands::attach_container_logs,
        commands::detach_container_logs,
        commands::container_details,
        commands::container_stats,
        commands::running_containers,
        commands::open_container_shell,
        commands::list_agents,
        commands::agent_detail,
        commands::focus_agent,
        commands::hide_agent,
        commands::resume_agent,
        commands::agent_hooks_status,
        commands::agent_hooks_preview,
        commands::install_agent_hooks,
        commands::remove_agent_hooks,
        commands::open_terminal_link,
        commands::confirm_quit,
        commands::set_unsaved_edits,
        commands::hide_main_window,
        commands::get_github_auth,
        commands::get_github_statuses,
        commands::get_github_health,
        commands::github_check_again,
        commands::get_commit_checks,
        commands::get_open_prs,
        commands::get_branch_prs,
        commands::set_github_interest,
        commands::clear_github_interest,
        commands::create_pr_url,
        commands::open_github_url,
        commands::get_fatal,
        commands::refresh_generators,
        commands::fetch_repo,
        commands::pull_branch,
        commands::push_branch,
        commands::merge_into_active,
        commands::continue_rebase,
        commands::abort_operation,
        commands::delete_branch,
        commands::rename_branch,
        commands::apply_stash,
        commands::drop_stash,
        commands::get_remote_names,
        commands::get_operation_info,
        commands::get_conflict_file,
        commands::get_delete_impact,
        commands::list_stashes,
        commands::get_repo_stats,
        commands::get_branch_details,
        commands::reveal_repo,
        commands::detect_editors,
        commands::open_in_editor,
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
        let state = AppState::new(rx);

        let core = tauri::async_runtime::block_on(state.core());

        assert_eq!(core.err(), Some("fatal".to_string()));
        match tauri::async_runtime::block_on(state.ready()) {
            Ready::Fatal(FatalState(message)) => assert_eq!(message, "git was not found on PATH"),
            Ready::Core(_) => panic!("expected fatal"),
        }
    }

    /// Runs `f` on its own thread; `None` when it does not finish in time.
    fn finishes_within<F: FnOnce() + Send + 'static>(f: F) -> bool {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            f();
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .is_ok()
    }

    #[test]
    fn shutdown_waits_for_startup_then_skips_fatal() {
        let (tx, rx) = watch::channel(None);
        let state = Arc::new(AppState::new(rx));
        let (started_tx, started_rx) = std::sync::mpsc::channel();

        let waiter = Arc::clone(&state);
        let finished = std::thread::spawn(move || {
            finishes_within(move || {
                started_tx.send(()).unwrap();
                waiter.shutdown_blocking();
            })
        });
        started_rx.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        tx.send_replace(Some(Ready::Fatal(FatalState("git missing".into()))));

        assert!(
            finished.join().unwrap(),
            "shutdown should finish once startup is fatal"
        );
    }

    #[test]
    fn shutdown_runs_once() {
        // Startup never finishes: only the guard keeps the second call from waiting.
        let (_tx, rx) = watch::channel(None);
        let state = Arc::new(AppState::new(rx));
        state.shut_down.store(true, Ordering::SeqCst);

        let again = Arc::clone(&state);
        assert!(finishes_within(move || again.shutdown_blocking()));
    }
}
