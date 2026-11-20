// Prevents an extra console window on Windows in release; harmless on macOS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(branchkite_app::invoke_handler())
        .setup(|app| {
            // `~/Library/Application Support/BranchKite/` (spec), not the bundle-id dir.
            let data_dir = app.path().data_dir()?.join("BranchKite");
            branchkite_app::setup_core(app.handle(), data_dir);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running BranchKite");
}
