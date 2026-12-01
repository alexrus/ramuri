//! Stash list, apply and drop through `Core`.

mod support;

use std::sync::Arc;
use std::time::Duration;

use ramuri_core::{
    Core, CoreEvent, CoreOptions, FileStatus, GitErrorKind, OpError, Operation, RepoId,
    SnapshotStatus, Tuning,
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

/// One commit with `a.txt`.
fn base() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("base");
    repo
}

fn sha(repo: &TestRepo, n: u32) -> String {
    repo.git(&["rev-parse", &format!("stash@{{{n}}}")])
}

#[test]
fn list_two_stashes_with_files() {
    let repo = base();
    repo.write("a.txt", "one\n");
    repo.git(&["stash", "push", "-m", "first"]);
    repo.write("a.txt", "two\n");
    repo.write("new.txt", "untracked\n");
    repo.git(&["stash", "push", "-u", "-m", "second"]);
    let f = open(&repo);
    let list = f.core.list_stashes(f.id).unwrap().value;
    assert_eq!(list.stashes.len(), 2);
    let (s0, s1) = (&list.stashes[0], &list.stashes[1]);
    assert_eq!((s0.index, s1.index), (0, 1));
    assert_eq!(s0.sha, sha(&repo, 0));
    assert_eq!(s1.sha, sha(&repo, 1));
    assert_eq!(s0.branch.as_deref(), Some("main"));
    assert_eq!(s0.message, "second");
    assert_eq!(s1.message, "first");
    assert_eq!(s0.file_count, Some(2));
    assert_eq!(s1.file_count, Some(1));
    assert!(s0.created_at > 0);
    f.shutdown();
}

#[test]
fn detached_stash_has_no_branch() {
    let repo = base();
    repo.git(&["checkout", "-q", "--detach"]);
    repo.write("a.txt", "changed\n");
    repo.git(&["stash", "push"]);
    let f = open(&repo);
    let list = f.core.list_stashes(f.id).unwrap().value;
    assert_eq!(list.stashes.len(), 1);
    assert_eq!(list.stashes[0].branch, None);
    f.shutdown();
}

#[test]
fn list_empty() {
    let repo = base();
    let f = open(&repo);
    assert!(f.core.list_stashes(f.id).unwrap().value.stashes.is_empty());
    f.shutdown();
}

#[test]
fn apply_keeps_stash() {
    let repo = base();
    repo.write("a.txt", "changed\n");
    repo.git(&["stash", "push"]);
    let f = open(&repo);
    let s = f.core.list_stashes(f.id).unwrap().value.stashes.remove(0);
    f.core.apply_stash(f.id, s.index, &s.sha).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "changed\n"
    );
    assert_eq!(f.core.list_stashes(f.id).unwrap().value.stashes.len(), 1);
    f.shutdown();
}

#[test]
fn apply_conflict_leaves_c_rows_no_operation() {
    let repo = base();
    repo.write("a.txt", "stashed\n");
    repo.git(&["stash", "push"]);
    repo.write("a.txt", "committed\n");
    repo.commit("diverge");
    let f = open(&repo);
    let s = f.core.list_stashes(f.id).unwrap().value.stashes.remove(0);
    f.core.apply_stash(f.id, s.index, &s.sha).unwrap();
    f.rescan();
    let files = f.core.get_worktree_files(f.id).unwrap().value.files;
    assert!(
        files
            .iter()
            .any(|w| w.conflicted && w.status == FileStatus::Conflicted),
        "{files:?}"
    );
    assert_eq!(f.operation(), Operation::None);
    f.shutdown();
}

#[test]
fn apply_refused_dirty() {
    let repo = base();
    repo.write("a.txt", "stashed\n");
    repo.git(&["stash", "push"]);
    repo.write("a.txt", "dirty\n");
    let f = open(&repo);
    let s = f.core.list_stashes(f.id).unwrap().value.stashes.remove(0);
    let err = f.core.apply_stash(f.id, s.index, &s.sha).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::LocalChanges);
    assert_eq!(err.message, "Commit or stash your changes first");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "dirty\n"
    );
    f.shutdown();
}

#[test]
fn drop_removes_entry() {
    let repo = base();
    repo.write("a.txt", "changed\n");
    repo.git(&["stash", "push"]);
    let f = open(&repo);
    let s = f.core.list_stashes(f.id).unwrap().value.stashes.remove(0);
    f.core.drop_stash(f.id, s.index, &s.sha).unwrap();
    assert!(f.core.list_stashes(f.id).unwrap().value.stashes.is_empty());
    assert_eq!(repo.git(&["stash", "list"]), "");
    f.shutdown();
}

#[test]
fn sha_mismatch_rejected() {
    let repo = base();
    repo.write("a.txt", "changed\n");
    repo.git(&["stash", "push"]);
    let f = open(&repo);
    let stale = "0".repeat(40);
    let err = f.core.apply_stash(f.id, 0, &stale).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert_eq!(err.message, "Stash list changed");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "base\n"
    );
    let err = f.core.drop_stash(f.id, 5, &stale).unwrap_err();
    assert_eq!(err.message, "Stash list changed");
    assert_eq!(f.core.list_stashes(f.id).unwrap().value.stashes.len(), 1);
    f.shutdown();
}

/// `(origin, repo, fixture)` right after a conflicting `stash apply`: `C`
/// rows, no operation. `main` tracks `origin/main`; branch `side` exists.
fn unmerged_without_operation() -> (TestRepo, TestRepo, Fixture) {
    let (origin, repo) = TestRepo::with_bare_origin();
    repo.git(&["branch", "side"]);
    repo.write("a.txt", "stashed\n");
    repo.git(&["stash", "push"]);
    repo.write("a.txt", "committed\n");
    repo.commit("diverge");
    let f = open(&repo);
    let s = f.core.list_stashes(f.id).unwrap().value.stashes.remove(0);
    f.core.apply_stash(f.id, s.index, &s.sha).unwrap();
    assert_eq!(f.operation(), Operation::None);
    (origin, repo, f)
}

/// Fails with "Resolve the conflicts first" and starts no git job.
fn assert_refused_unmerged(f: &Fixture, run: impl FnOnce() -> Result<(), OpError>) {
    let start = f.sink.len();
    let err = run().unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert_eq!(err.message, "Resolve the conflicts first");
    assert!(
        !f.sink.events()[start..]
            .iter()
            .any(|e| matches!(e, CoreEvent::GitJob(_))),
        "a git job started"
    );
}

#[test]
fn merge_refused_with_unmerged_index() {
    let (_origin, _repo, f) = unmerged_without_operation();
    assert_refused_unmerged(&f, || f.core.merge_into_active(f.id, "side", false));
    f.shutdown();
}

#[test]
fn active_pull_refused_with_unmerged_index() {
    let (_origin, _repo, f) = unmerged_without_operation();
    assert_refused_unmerged(&f, || f.core.pull_branch(f.id, "main", false));
    f.shutdown();
}

#[test]
fn apply_refused_with_unmerged_index() {
    let (_origin, _repo, f) = unmerged_without_operation();
    let s = f.core.list_stashes(f.id).unwrap().value.stashes.remove(0);
    assert_refused_unmerged(&f, || f.core.apply_stash(f.id, s.index, &s.sha));
    f.shutdown();
}
