//! Window lifecycle: hiding `main` on close,
//! reopening it from the Dock, and drag & drop of repos onto `main`.

use std::path::PathBuf;

use tauri::{AppHandle, DragDropEvent, Manager, RunEvent, Runtime, Window, WindowEvent};

use crate::AppState;

/// Label of the main window (from `tauri.conf.json`).
pub const MAIN: &str = "main";
/// Shows and focuses the main window (Dock click while it is hidden).
pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Hides the main window (File → Close on a branch or repo, like its close button).
pub fn hide_main<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    match app.get_webview_window(MAIN) {
        Some(window) => window.hide(),
        None => Ok(()),
    }
}

/// True when the window `label` exists and has keyboard focus.
pub fn is_focused<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.get_webview_window(label)
        .and_then(|window| window.is_focused().ok())
        .unwrap_or(false)
}

/// True when the window `label` exists and is visible (not hidden).
pub fn is_visible<R: Runtime>(app: &AppHandle<R>, label: &str) -> bool {
    app.get_webview_window(label)
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false)
}

/// Window events: closing `main` only hides it (the app keeps running until
/// Quit); dropping paths on `main` adds them as repos.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if window.label() != MAIN {
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let _ = window.hide();
        }
        WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
            add_dropped(window.app_handle().clone(), paths.clone());
        }
        // Enter / over / leave are not forwarded; Spec 2 draws the overlay.
        _ => {}
    }
}

/// Adds `paths` on the blocking pool. Core emits `repos-added` itself, so the
/// result reaches every window without a second emit here.
fn add_dropped<R: Runtime>(app: AppHandle<R>, paths: Vec<PathBuf>) {
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        // A fatal core has no registry; the UI already shows the error.
        let Ok(core) = state.core().await else {
            return;
        };
        let _ = tauri::async_runtime::spawn_blocking(move || core.add_repos(&paths)).await;
    });
}

/// App run events: the Dock icon reopens `main`; any exit path shuts the
/// core down first, once.
///
/// On macOS, ⌘Q / app menu Quit are the custom `quit` item and Dock → Quit
/// passes `applicationShouldTerminate:` (both in [`crate::quit`]); a quit
/// that goes through then arrives as [`RunEvent::ExitRequested`]
/// (`AppHandle::exit`, the last window closing) or as [`RunEvent::Exit`]
/// (`applicationWillTerminate`). Both run on the event-loop thread, outside
/// any async task, so blocking there is allowed.
pub fn on_run_event<R: Runtime>(app: &AppHandle<R>, event: &RunEvent) {
    match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main(app),
        RunEvent::ExitRequested { .. } | RunEvent::Exit => {
            // Hide first: shutdown blocks while terminals close, and a
            // frozen visible window looks like a hang.
            for w in app.webview_windows().values() {
                let _ = w.hide();
            }
            if let Some(state) = app.try_state::<AppState>() {
                state.shutdown_blocking();
            }
        }
        _ => {}
    }
}
