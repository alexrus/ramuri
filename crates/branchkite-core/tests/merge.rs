//! Merge, conflict state and rebase continue / abort through `Core`.

mod support;

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use branchkite_core::{
    Core, CoreEvent, CoreOptions, GitErrorKind, OpError, Operation, RepoId, SnapshotStatus, Tuning,
};
use support::sink::RecordingSink;
use support::TestRepo;

const WAIT: Duration = Duration::from_secs(15);

struct Fixture {
    rt: tokio::runtime::Runtime,
    core: Core,
    id: RepoId,
    sink: Arc<RecordingSink>,
    _data: tempfile::TempDir,
}

impl Fixture {
    fn shutdown(self) {
        self.rt.block_on(self.core.shutdown());
    }

    fn rescan(&self) {
        self.core.rescan_repo(self.id).unwrap();
        let start = self.sink.len();
        self.sink.wait_for_after(
            start,
            |e| {
                matches!(e, CoreEvent::RepoSnapshot(s)
                    if s.repo_id == self.id && s.status == SnapshotStatus::Fresh && !s.scanning)
            },
            WAIT,
        );
    }

    fn operation(&self) -> Operation {
        self.rescan();
        self.core.get_operation_info(self.id).unwrap().value.kind
    }
}

fn open(repo: &TestRepo) -> Fixture {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let options = CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        ..CoreOptions::default()
    };
    let core = {
        let _guard = rt.enter();
        Core::start_with(data.path().to_path_buf(), sink.clone(), None, options).unwrap()
    };
    // No unrequested fetch job racing this file's job and lastFetch assertions
    // (auto-fetch has its own tests).
    core.update_settings(serde_json::json!({ "autoFetchIntervalMin": 0 }))
        .unwrap();
    let result = core.add_repos(&[repo.path().to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    let id = result.added[0].id;
    sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );
    Fixture {
        rt,
        core,
        id,
        sink,
        _data: data,
    }
}

fn kind(err: Result<(), OpError>) -> GitErrorKind {
    err.expect_err("expected a failure").kind
}

fn parents(repo: &TestRepo) -> usize {
    repo.git(&["rev-list", "--parents", "-n", "1", "HEAD"])
        .split_whitespace()
        .count()
        - 1
}

/// `main` and `feature` both changed `a.txt` differently; on `main`.
fn conflicting() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("a.txt", "theirs\n");
    repo.commit("feature change");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", "ours\n");
    repo.commit("main change");
    repo
}

/// `main` with a disjoint `feature` branch ahead of it.
fn ahead_feature() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("f.txt", "f\n");
    repo.commit("feature work");
    repo.git(&["checkout", "-q", "main"]);
    repo
}

#[test]
fn merge_fast_forward() {
    let repo = ahead_feature();
    let f = open(&repo);
    f.core.merge_into_active(f.id, "feature", false).unwrap();
    assert_eq!(
        repo.git(&["rev-parse", "HEAD"]),
        repo.git(&["rev-parse", "feature"])
    );
    assert_eq!(parents(&repo), 1);
    f.shutdown();
}

#[test]
fn merge_honors_merge_ff_config() {
    let repo = ahead_feature();
    repo.git(&["config", "merge.ff", "false"]);
    let f = open(&repo);
    f.core.merge_into_active(f.id, "feature", false).unwrap();
    assert_eq!(parents(&repo), 2);
    f.shutdown();
}

#[test]
fn merge_conflict_sets_operation() {
    let repo = conflicting();
    let f = open(&repo);
    assert_eq!(
        kind(f.core.merge_into_active(f.id, "feature", false)),
        GitErrorKind::Conflicts
    );
    assert_eq!(f.operation(), Operation::Merge);
    assert_eq!(f.core.get_operation_info(f.id).unwrap().value.conflicted, 1);
    f.shutdown();
}

#[test]
fn merge_info_names_their_branch() {
    let repo = conflicting();
    let f = open(&repo);
    let _ = f.core.merge_into_active(f.id, "feature", false);
    f.rescan();
    let info = f.core.get_operation_info(f.id).unwrap().value;
    assert_eq!(info.their_name.as_deref(), Some("feature"));
    f.shutdown();
}

#[test]
fn merge_message_drops_comments() {
    let repo = conflicting();
    let f = open(&repo);
    let _ = f.core.merge_into_active(f.id, "feature", false);
    // git appends a "# Conflicts:" comment block to MERGE_MSG
    let raw = fs::read_to_string(repo.path().join(".git/MERGE_MSG")).unwrap();
    assert!(raw.lines().any(|l| l.starts_with('#')), "{raw}");
    f.rescan();
    let msg = f
        .core
        .get_operation_info(f.id)
        .unwrap()
        .value
        .merge_message
        .unwrap();
    assert!(!msg.lines().any(|l| l.starts_with('#')), "{msg}");
    assert!(msg.starts_with("Merge branch 'feature'"), "{msg}");
    assert_eq!(msg, msg.trim());
    f.shutdown();
}

#[test]
fn resolve_and_commit_merge() {
    let repo = conflicting();
    let f = open(&repo);
    let _ = f.core.merge_into_active(f.id, "feature", false);
    f.rescan();
    let msg = f
        .core
        .get_operation_info(f.id)
        .unwrap()
        .value
        .merge_message
        .unwrap();
    repo.write("a.txt", "resolved\n");
    f.core.stage(f.id, vec!["a.txt".into()]).unwrap();
    f.core.commit(f.id, msg, false).unwrap();
    assert_eq!(parents(&repo), 2);
    assert_eq!(f.operation(), Operation::None);
    f.shutdown();
}

#[test]
fn abort_merge_restores_head() {
    let repo = conflicting();
    let before = repo.git(&["rev-parse", "HEAD"]);
    let f = open(&repo);
    let _ = f.core.merge_into_active(f.id, "feature", false);
    f.rescan();
    f.core.abort_operation(f.id).unwrap();
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), before);
    assert_eq!(f.operation(), Operation::None);
    f.shutdown();
}

#[test]
fn merge_local_changes_then_stash_first() {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.write("a.txt", "theirs\n");
    repo.commit("feature change");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", "dirty\n");
    let f = open(&repo);
    assert_eq!(
        kind(f.core.merge_into_active(f.id, "feature", false)),
        GitErrorKind::LocalChanges
    );
    f.core.merge_into_active(f.id, "feature", true).unwrap();
    assert_eq!(
        repo.git(&["stash", "list", "--format=%s"]),
        "On main: BranchKite: main before merge"
    );
    f.shutdown();
}

#[test]
fn merge_refused_during_operation() {
    let repo = conflicting();
    let f = open(&repo);
    let _ = f.core.merge_into_active(f.id, "feature", false);
    f.rescan();
    let err = f
        .core
        .merge_into_active(f.id, "feature", false)
        .unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    repo.git(&["branch", "other", "feature"]);
    let err = f.core.merge_into_active(f.id, "other", false).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert!(err.message.contains("in progress"), "{}", err.message);
    f.shutdown();
}

#[test]
fn merge_refused_for_active_branch() {
    let repo = ahead_feature();
    let f = open(&repo);
    assert_eq!(
        kind(f.core.merge_into_active(f.id, "main", false)),
        GitErrorKind::Other
    );
    f.shutdown();
}

/// Local clone with a local commit per `files` entry on `main`, origin
/// advanced by a conflicting commit on every file; pull mode rebase.
/// Returns `(origin, local, pre-pull tip)`.
fn rebase_setup(local_files: &[&str]) -> (TestRepo, TestRepo, String) {
    let (origin, local) = TestRepo::with_bare_origin();
    for f in local_files {
        local.write(f, "base\n");
    }
    local.commit("add files");
    local.git(&["push", "-q", "origin", "main"]);
    let other = TestRepo::clone_of(&origin);
    for f in local_files {
        other.write(f, "remote\n");
    }
    other.commit("remote change");
    other.git(&["push", "-q", "origin", "main"]);
    for f in local_files {
        local.write(f, &format!("local {f}\n"));
        local.commit(&format!("local {f}"));
    }
    let tip = local.git(&["rev-parse", "HEAD"]);
    (origin, local, tip)
}

fn start_rebase(f: &Fixture) {
    f.core
        .update_settings(serde_json::json!({ "pullMode": "rebase" }))
        .unwrap();
    let err = f.core.pull_branch(f.id, "main", false).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Conflicts, "{err:?}");
}

#[test]
fn rebase_conflict_info_names_onto_upstream() {
    let (_o, local, _) = rebase_setup(&["x.txt"]);
    let f = open(&local);
    start_rebase(&f);
    f.rescan();
    let info = f.core.get_operation_info(f.id).unwrap().value;
    assert_eq!(info.kind, Operation::Rebase);
    assert_eq!(info.branch.as_deref(), Some("main"));
    assert_eq!(info.onto_name.as_deref(), Some("origin/main"));
    assert_eq!(info.conflicted, 1);
    f.shutdown();
}

#[test]
fn rebase_continue_after_resolve() {
    let (_o, local, _) = rebase_setup(&["x.txt"]);
    let f = open(&local);
    start_rebase(&f);
    f.rescan();
    local.write("x.txt", "resolved\n");
    f.core.stage(f.id, vec!["x.txt".into()]).unwrap();
    f.core.continue_rebase(f.id).unwrap();
    assert_eq!(local.git(&["log", "-1", "--format=%s"]), "local x.txt");
    assert_eq!(f.operation(), Operation::None);
    f.shutdown();
}

#[test]
fn rebase_stops_twice_refreshes_info() {
    let (_o, local, _) = rebase_setup(&["x.txt", "y.txt"]);
    let f = open(&local);
    start_rebase(&f);
    f.rescan();
    local.write("x.txt", "resolved\n");
    f.core.stage(f.id, vec!["x.txt".into()]).unwrap();
    assert_eq!(kind(f.core.continue_rebase(f.id)), GitErrorKind::Conflicts);
    f.rescan();
    let info = f.core.get_operation_info(f.id).unwrap().value;
    assert_eq!(info.kind, Operation::Rebase);
    assert_eq!(info.conflicted, 1);
    assert_eq!(
        local.git(&["diff", "--name-only", "--diff-filter=U"]),
        "y.txt"
    );
    use branchkite_core::merge::ConflictRegion::{Marker, Ours, Theirs};
    let y = f.core.get_conflict_file(f.id, "y.txt").unwrap().value;
    for r in [Marker, Ours, Theirs] {
        assert!(y.lines.iter().any(|l| l.region == r), "{r:?} missing");
    }
    let x = f.core.get_conflict_file(f.id, "x.txt").unwrap().value;
    assert!(x.lines.iter().all(|l| l.region != Marker));
    f.shutdown();
}

#[test]
fn abort_rebase() {
    let (_o, local, tip) = rebase_setup(&["x.txt"]);
    let f = open(&local);
    start_rebase(&f);
    f.rescan();
    f.core.abort_operation(f.id).unwrap();
    assert_eq!(local.git(&["rev-parse", "HEAD"]), tip);
    assert_eq!(f.operation(), Operation::None);
    f.shutdown();
}

#[test]
fn continue_refused_without_rebase() {
    let repo = ahead_feature();
    let f = open(&repo);
    assert_eq!(kind(f.core.continue_rebase(f.id)), GitErrorKind::Other);
    f.shutdown();
}

#[test]
fn abort_refused_for_cherry_pick() {
    let repo = conflicting();
    let f = open(&repo);
    assert!(!repo.git_may_fail(&["cherry-pick", "feature"]));
    f.rescan();
    let err = f.core.abort_operation(f.id).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert!(err.message.contains("terminal"), "{}", err.message);
    f.shutdown();
}

#[test]
fn conflict_file_markers() {
    let repo = conflicting();
    let f = open(&repo);
    let _ = f.core.merge_into_active(f.id, "feature", false);
    let file = f.core.get_conflict_file(f.id, "a.txt").unwrap().value;
    assert!(file.lines.iter().any(|l| l.text == "ours"));
    assert!(file.lines.iter().any(|l| l.text == "theirs"));
    f.shutdown();
}

#[test]
fn abort_refused_when_no_operation() {
    let repo = ahead_feature();
    let f = open(&repo);
    assert_eq!(kind(f.core.abort_operation(f.id)), GitErrorKind::Other);
    f.shutdown();
}

#[test]
fn conflict_file_rejects_escaping_paths() {
    let repo = ahead_feature();
    let f = open(&repo);
    assert!(f.core.get_conflict_file(f.id, "../a.txt").is_err());
    assert!(f.core.get_conflict_file(f.id, "/etc/hosts").is_err());
    f.shutdown();
}
