mod support;

use std::fs;

use ramuri_core::runtime::{cache, ErrorKind, RepoSnapshot, SnapshotStatus};
use ramuri_core::{Head, Operation, RepoData, RepoId, WorktreeCounts};
use serde_json::json;
use time::OffsetDateTime;

fn sample_data() -> RepoData {
    RepoData {
        head: Head::Branch {
            name: "main".into(),
        },
        operation: Operation::None,
        base: None,
        local_branches: vec![],
        remote_branches: vec![],
        worktree: WorktreeCounts {
            staged: 1,
            ..WorktreeCounts::default()
        },
        stash_count: 2,
        linked_worktrees: vec![],
        last_activity: Some(OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap()),
    }
}

#[test]
fn cache_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(4);
    assert!(cache::load(dir.path(), id).is_none());

    let data = sample_data();
    let at = OffsetDateTime::from_unix_timestamp(1_700_000_123).unwrap();
    cache::save(dir.path(), id, &data, at).unwrap();
    assert!(dir.path().join("repos/4/snapshot.json").is_file());

    let (loaded, loaded_at) = cache::load(dir.path(), id).expect("cached snapshot");
    assert_eq!(loaded, data);
    assert_eq!(loaded_at, at);
}

#[test]
fn cache_corrupt_returns_none_and_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(9);
    let path = dir.path().join("repos/9/snapshot.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"{ not json").unwrap();

    assert!(cache::load(dir.path(), id).is_none());
    assert!(!path.exists(), "corrupt cache file must be deleted");
}

#[test]
fn snapshot_serializes_camel_case() {
    let snap = RepoSnapshot {
        repo_id: RepoId(3),
        version: 7,
        status: SnapshotStatus::Error {
            kind: ErrorKind::FolderMissing,
            message: "gone".into(),
        },
        scanning: false,
        data: Some(sample_data()),
        scanned_at: Some(OffsetDateTime::from_unix_timestamp(0).unwrap()),
    };
    let v = serde_json::to_value(&snap).unwrap();
    assert_eq!(v["repoId"], json!(3));
    assert_eq!(v["version"], json!(7));
    assert_eq!(v["scanning"], json!(false));
    assert_eq!(v["scannedAt"], json!("1970-01-01T00:00:00Z"));
    assert_eq!(
        v["status"],
        json!({"kind": "error", "errorKind": "folderMissing", "message": "gone"})
    );
    assert_eq!(v["data"]["stashCount"], json!(2));

    let first = RepoSnapshot {
        status: SnapshotStatus::FirstLoad,
        data: None,
        scanned_at: None,
        ..snap
    };
    let v = serde_json::to_value(&first).unwrap();
    assert_eq!(v["status"], json!({"kind": "firstLoad"}));
    assert_eq!(v["scannedAt"], json!(null));
}
