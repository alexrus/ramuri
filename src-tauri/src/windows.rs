//! Window lifecycle: the single Settings window, hiding `main` on close,
//! reopening it from the Dock, and drag & drop of repos onto `main`.

use std::path::PathBuf;

use serde_json::json;
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, RunEvent, Runtime, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

use crate::AppState;

/// Label of the main window (from `tauri.conf.json`).
pub const MAIN: &str = "main";
/// Label of the Settings window (listed in `capabilities/default.json`).
pub const SETTINGS: &str = "settings";

/// Re-detects the commit generators in the background, so the Settings
/// window shows fresh availability. No-op without a running core.
fn refresh_generators<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let Ok(core) = state.core().await else {
            return;
        };
        let _ = tauri::async_runtime::spawn_blocking(move || core.refresh_generators()).await;
    });
}

/// Focuses the Settings window, or builds it when none is open. Also
/// refreshes generator availability in the background (never awaited).
pub fn open_settings<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
    open_settings_at(app, None)
}

/// [`open_settings`], pointed at `section`: a new window loads
/// `settings.html#<section>`; an open one gets `settings-focus-section`.
pub fn open_settings_at<R: Runtime>(
    app: &AppHandle<R>,
    section: Option<&str>,
) -> tauri::Result<WebviewWindow<R>> {
    refresh_generators(app);
    if let Some(window) = app.get_webview_window(SETTINGS) {
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        if let Some(section) = section {
            window.emit("settings-focus-section", json!({ "section": section }))?;
        }
        return Ok(window);
    }
    let page = match section {
        Some(section) => format!("settings.html#{section}"),
        None => "settings.html".to_owned(),
    };
    WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App(page.into()))
        .title("Settings")
        .inner_size(640.0, 720.0)
        .resizable(true)
        .build()
}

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
/// Quit); dropping paths on `main` adds them as repos. Settings closes for real.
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

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};

    // Close-then-reopen is a manual smoke check: the mock runtime never emits
    // `Destroyed`, so a closed window stays registered in the manager.
    fn app() -> tauri::App<MockRuntime> {
        mock_builder()
            .build(mock_context(noop_assets()))
            .expect("mock app")
    }

    fn settings_count(app: &AppHandle<MockRuntime>) -> usize {
        app.webview_windows()
            .keys()
            .filter(|label| label.as_str() == SETTINGS)
            .count()
    }

    #[test]
    fn open_settings_twice_keeps_one_window() {
        let app = app();
        let handle = app.handle();

        open_settings(handle).expect("first open");
        open_settings(handle).expect("second open");

        assert_eq!(settings_count(handle), 1);
        assert_eq!(app.webview_windows().len(), 1);
    }
}
