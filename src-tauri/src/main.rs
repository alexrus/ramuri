// Prevents an extra console window on Windows in release; harmless on macOS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ramuri_app::{menu, quit, windows};
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(ramuri_app::invoke_handler())
        .menu(menu::build)
        .on_menu_event(menu::on_menu_event)
        .on_window_event(windows::on_window_event)
        .setup(|app| {
            // `~/Library/Application Support/Ramuri/` (spec), not the bundle-id dir;
            // moved once from `BranchKite/` (the name before the rename).
            let data_dir = ramuri_app::data_dir::resolve(&app.path().data_dir()?);
            ramuri_app::setup_core(app.handle(), data_dir);
            // Dock → Quit confirms like ⌘Q (no-op outside macOS).
            quit::install_should_terminate(app.handle().clone());
            // Tell a dev instance apart from an installed release build.
            #[cfg(debug_assertions)]
            if let Some(window) = app.get_webview_window(windows::MAIN) {
                window.set_title("Ramuri dev")?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Ramuri")
        .run(|app, event| windows::on_run_event(app, &event));
}
