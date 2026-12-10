use ramuri_core::repo_state::{
    base_override_changed, delete_repo_files, load_repo_state, update_repo_state, RepoState,
};
use ramuri_core::RepoId;
use serde_json::json;

#[test]
fn defaults_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let s = load_repo_state(dir.path(), RepoId(1));
    assert_eq!(s, RepoState::default());
    assert_eq!(s.base_override, None);
    assert_eq!(s.watcher_activity_at, None);
}

#[test]
fn patch_sets_base_override() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(7);
    let cur = load_repo_state(dir.path(), id);
    let next = update_repo_state(dir.path(), id, &cur, json!({"baseOverride": "develop"})).unwrap();
    assert_eq!(next.base_override.as_deref(), Some("develop"));
    assert!(dir.path().join("repos/7/state.json").is_file());
    assert_eq!(load_repo_state(dir.path(), id), next);
}

#[test]
fn null_patch_clears_override() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(3);
    let cur = RepoState::default();
    let set = update_repo_state(dir.path(), id, &cur, json!({"baseOverride": "main"})).unwrap();
    let cleared = update_repo_state(dir.path(), id, &set, json!({"baseOverride": null})).unwrap();
    assert_eq!(cleared.base_override, None);
    assert_eq!(load_repo_state(dir.path(), id).base_override, None);
}

#[test]
fn delete_removes_dir() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(42);
    update_repo_state(
        dir.path(),
        id,
        &RepoState::default(),
        json!({"baseOverride": "x"}),
    )
    .unwrap();
    let repo_dir = dir.path().join("repos/42");
    assert!(repo_dir.is_dir());
    delete_repo_files(dir.path(), id).unwrap();
    assert!(!repo_dir.exists());
    assert!(dir.path().join("repos").is_dir());
}

#[test]
fn base_override_changed_detects() {
    let a = RepoState::default();
    let b = RepoState {
        base_override: Some("develop".into()),
        ..RepoState::default()
    };
    let c = RepoState {
        watcher_activity_at: Some(time::OffsetDateTime::UNIX_EPOCH),
        ..RepoState::default()
    };
    assert!(base_override_changed(&a, &b));
    assert!(base_override_changed(&b, &a));
    assert!(!base_override_changed(&a, &a));
    assert!(!base_override_changed(&a, &c));
}

#[test]
fn repo_dir_is_public_and_matches_state_location() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(3);
    let cur = load_repo_state(dir.path(), id);
    update_repo_state(dir.path(), id, &cur, json!({ "baseOverride": "dev" })).unwrap();
    let rdir = ramuri_core::repo_dir(dir.path(), id);
    assert_eq!(rdir, dir.path().join("repos").join("3"));
    assert!(rdir.join("state.json").is_file());
}

#[test]
fn error_message_does_not_say_settings() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(4);
    let cur = load_repo_state(dir.path(), id);
    let err = update_repo_state(dir.path(), id, &cur, json!({ "baseOverride": 5 })).unwrap_err();
    let msg = err.to_string();
    assert!(!msg.to_lowercase().contains("settings"), "{msg}");
}

#[test]
fn sidebar_defaults() {
    let d = RepoState::default();
    assert!(d.grouping);
    assert!(!d.card_collapsed);
    assert!(d.collapsed_folders.is_empty());
    assert_eq!(d.manual_activated_at, None);
    assert_eq!(d.manual_deactivated_at, None);

    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(9);
    let rdir = dir.path().join("repos/9");
    std::fs::create_dir_all(&rdir).unwrap();
    std::fs::write(
        rdir.join("state.json"),
        r#"{"schema":1,"data":{"baseOverride":"dev"}}"#,
    )
    .unwrap();
    let s = load_repo_state(dir.path(), id);
    assert_eq!(s.base_override.as_deref(), Some("dev"));
    assert!(s.grouping);
    assert!(!s.card_collapsed);
    assert!(s.collapsed_folders.is_empty());
    assert!(s.collapsed_sections.is_empty());

    let next = update_repo_state(
        dir.path(),
        id,
        &s,
        json!({"manualActivatedAt": "2026-11-19T10:00:00Z"}),
    )
    .unwrap();
    assert!(next.manual_activated_at.is_some());
    let raw = std::fs::read_to_string(rdir.join("state.json")).unwrap();
    assert!(raw.contains("2026-11-19T10:00:00Z"));
    assert_eq!(load_repo_state(dir.path(), id), next);
}

#[test]
fn expanded_compose_groups_defaults_empty_for_old_json() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(11);
    let rdir = dir.path().join("repos/11");
    std::fs::create_dir_all(&rdir).unwrap();
    std::fs::write(
        rdir.join("state.json"),
        r#"{"schema":1,"data":{"collapsedComposeGroups":["a"]}}"#,
    )
    .unwrap();
    let s = load_repo_state(dir.path(), id);
    assert_eq!(s.collapsed_compose_groups, vec!["a".to_string()]);
    assert!(s.expanded_compose_groups.is_empty());
}

#[test]
fn collapsed_sections_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(12);
    let cur = load_repo_state(dir.path(), id);
    assert!(cur.collapsed_sections.is_empty());
    let next = update_repo_state(
        dir.path(),
        id,
        &cur,
        json!({ "collapsedSections": ["agents"] }),
    )
    .unwrap();
    assert_eq!(next.collapsed_sections, vec!["agents".to_string()]);
    assert_eq!(
        load_repo_state(dir.path(), id).collapsed_sections,
        vec!["agents".to_string()]
    );
}
