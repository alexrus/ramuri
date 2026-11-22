use branchkite_core::remote::{GitErrorKind, OpError};
use branchkite_core::repo_state::{load_repo_state, update_repo_state, RepoState};
use branchkite_core::settings::{
    load_settings, update_settings, ExternalEditor, PullMode, Settings, AUTO_FETCH_INTERVALS,
    AUTO_FETCH_INTERVAL_DEFAULT,
};
use branchkite_core::{RepoId, RunError};
use serde_json::json;

fn patched(patch: serde_json::Value) -> Settings {
    let dir = tempfile::tempdir().unwrap();
    update_settings(dir.path(), &Settings::default(), patch).unwrap()
}

#[test]
fn defaults() {
    let s = Settings::default();
    assert_eq!(s.auto_fetch_interval_min, 5);
    assert_eq!(AUTO_FETCH_INTERVAL_DEFAULT, 5);
    assert_eq!(AUTO_FETCH_INTERVALS, [0, 1, 5, 10, 15, 30]);
    assert_eq!(s.pull_mode, PullMode::Merge);
    assert_eq!(s.external_editor, None);
    let r = RepoState::default();
    assert!(r.auto_fetch_enabled);
    assert_eq!(r.last_fetch, None);
}

#[test]
fn interval_normalized() {
    assert_eq!(
        patched(json!({"autoFetchIntervalMin": 7})).auto_fetch_interval_min,
        5
    );
    assert_eq!(
        patched(json!({"autoFetchIntervalMin": 0})).auto_fetch_interval_min,
        0
    );
    assert_eq!(
        patched(json!({"autoFetchIntervalMin": 30})).auto_fetch_interval_min,
        30
    );
}

#[test]
fn pull_mode_lenient() {
    assert_eq!(
        patched(json!({"pullMode": "rebase"})).pull_mode,
        PullMode::Rebase
    );
    assert_eq!(
        patched(json!({"pullMode": "squash"})).pull_mode,
        PullMode::Merge
    );
}

#[test]
fn editor_roundtrip() {
    let s = patched(json!({"externalEditor": {"kind": "custom", "command": "nvim {file}"}}));
    assert_eq!(
        s.external_editor,
        Some(ExternalEditor::Custom {
            command: "nvim {file}".into()
        })
    );
    let s = patched(json!({"externalEditor": {"kind": "known", "id": "code"}}));
    assert_eq!(
        s.external_editor,
        Some(ExternalEditor::Known { id: "code".into() })
    );
    let s = patched(json!({"externalEditor": {"kind": "none"}}));
    assert_eq!(s.external_editor, Some(ExternalEditor::None));
    let s = update_settings(
        tempfile::tempdir().unwrap().path(),
        &s,
        json!({"externalEditor": null}),
    )
    .unwrap();
    assert_eq!(s.external_editor, None);
}

#[test]
fn last_fetch_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(4);
    let cur = load_repo_state(dir.path(), id);
    let patch = json!({"lastFetch": {
        "at": "2026-11-20T10:00:00Z", "ok": false, "auto": true,
        "error": {"kind": "network", "message": "offline", "stderr": "could not resolve host"}
    }});
    let next = update_repo_state(dir.path(), id, &cur, patch).unwrap();
    let lf = next.last_fetch.clone().unwrap();
    assert!(!lf.ok && lf.auto);
    let err = lf.error.unwrap();
    assert_eq!(err.kind, GitErrorKind::Network);
    assert_eq!(err.stderr, "could not resolve host");
    assert_eq!(load_repo_state(dir.path(), id), next);
}

#[test]
fn old_file_loads() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("repos/9")).unwrap();
    std::fs::write(
        dir.path().join("repos/9/state.json"),
        r#"{"schema":1,"data":{"grouping":false}}"#,
    )
    .unwrap();
    let r = load_repo_state(dir.path(), RepoId(9));
    assert!(r.auto_fetch_enabled);
    assert!(!r.grouping);
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{"schema":1,"data":{"theme":"dark"}}"#,
    )
    .unwrap();
    assert_eq!(load_settings(dir.path()).auto_fetch_interval_min, 5);
}

#[test]
fn op_error_wire_shape() {
    let e = OpError {
        kind: GitErrorKind::Rejected,
        message: "m".into(),
        stderr: "s".into(),
        remote: None,
        cancelled: false,
    };
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        json!({"kind": "rejected", "message": "m", "stderr": "s", "remote": null})
    );
    assert_eq!(e.to_string(), "m");
    assert_eq!(
        OpError::from(RunError::RepoRemoved).kind,
        GitErrorKind::Other
    );
}
