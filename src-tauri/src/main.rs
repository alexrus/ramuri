// Prevents an extra console window on Windows in release; harmless on macOS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use branchkite_app::{menu, quit, windows};
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(branchkite_app::invoke_handler())
        .menu(menu::build)
        .on_menu_event(menu::on_menu_event)
        .on_window_event(windows::on_window_event)
        .setup(|app| {
            // `~/Library/Application Support/BranchKite/` (spec), not the bundle-id dir.
            let data_dir = app.path().data_dir()?.join("BranchKite");
            branchkite_app::setup_core(app.handle(), data_dir);
            // Dock → Quit confirms like ⌘Q (no-op outside macOS).
            quit::install_should_terminate(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building BranchKite")
        .run(|app, event| windows::on_run_event(app, &event));
}
