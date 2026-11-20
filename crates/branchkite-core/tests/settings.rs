use std::fs;

use branchkite_core::settings::{load_settings, update_settings, Settings, Theme};
use serde_json::json;

#[test]
fn defaults_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let s = load_settings(dir.path());
    assert_eq!(s.ui.sidebar_width, 350);
    assert_eq!(s, Settings::default());
}

#[test]
fn unknown_fields_ignored() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("settings.json"),
        r#"{"schema":1,"data":{"future":1,"ui":{"sidebarWidth":400}}}"#,
    )
    .unwrap();
    let s = load_settings(dir.path());
    assert_eq!(s.ui.sidebar_width, 400);
}

#[test]
fn missing_fields_default() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("settings.json"),
        r#"{"schema":1,"data":{}}"#,
    )
    .unwrap();
    assert_eq!(load_settings(dir.path()), Settings::default());
}

#[test]
fn corrupt_is_quarantined() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("settings.json"), "not json {{{").unwrap();
    assert_eq!(load_settings(dir.path()), Settings::default());
    assert!(dir.path().join("settings.json.bak").exists());
    assert!(!dir.path().join("settings.json").exists());
}

#[test]
fn patch_merges_nested() {
    let dir = tempfile::tempdir().unwrap();
    let mut current = Settings::default();
    current.ui.last_selection = Some(json!({"kind": "repo", "id": "abc"}));
    let next = update_settings(dir.path(), &current, json!({"ui":{"sidebarWidth":300}})).unwrap();
    assert_eq!(next.ui.sidebar_width, 300);
    assert_eq!(
        next.ui.last_selection,
        Some(json!({"kind": "repo", "id": "abc"}))
    );
}

#[test]
fn width_clamped() {
    let dir = tempfile::tempdir().unwrap();
    let next = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"ui":{"sidebarWidth":9999}}),
    )
    .unwrap();
    assert_eq!(next.ui.sidebar_width, 560);
}

#[test]
fn patch_persists() {
    let dir = tempfile::tempdir().unwrap();
    let next = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"ui":{"sidebarWidth":420,"lastSelection":{"kind":"none"}}}),
    )
    .unwrap();
    assert_eq!(load_settings(dir.path()), next);
    assert_eq!(next.ui.sidebar_width, 420);
}

fn write_data(dir: &std::path::Path, data: &str) {
    fs::write(
        dir.join("settings.json"),
        format!(r#"{{"schema":1,"data":{data}}}"#),
    )
    .unwrap();
}

#[test]
fn activity_window_clamped() {
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), "{}");
    assert_eq!(load_settings(dir.path()).activity_window_days, 2);
    write_data(dir.path(), r#"{"activityWindowDays":0}"#);
    assert_eq!(load_settings(dir.path()).activity_window_days, 1);
    write_data(dir.path(), r#"{"activityWindowDays":99}"#);
    assert_eq!(load_settings(dir.path()).activity_window_days, 30);
    let next = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"activityWindowDays": 0}),
    )
    .unwrap();
    assert_eq!(next.activity_window_days, 1);
}

#[test]
fn theme_default_system() {
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), "{}");
    assert_eq!(load_settings(dir.path()).theme, Theme::System);
    write_data(dir.path(), r#"{"theme":"dark"}"#);
    assert_eq!(load_settings(dir.path()).theme, Theme::Dark);
    write_data(dir.path(), r#"{"theme":"neon"}"#);
    assert_eq!(load_settings(dir.path()).theme, Theme::System);
    assert_eq!(serde_json::to_value(Theme::Light).unwrap(), json!("light"));
}

#[test]
fn sidebar_defaults() {
    let d = Settings::default();
    assert!(d.ui.repo_order.is_empty());
    assert!(d.ui.inactive_collapsed);
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), r#"{"ui":{"sidebarWidth":400}}"#);
    let s = load_settings(dir.path());
    assert_eq!(s.ui.sidebar_width, 400);
    assert!(s.ui.repo_order.is_empty());
    assert!(s.ui.inactive_collapsed);
}
