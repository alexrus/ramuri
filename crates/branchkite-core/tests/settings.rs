use std::fs;

use branchkite_core::settings::{load_settings, update_settings, Settings};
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
