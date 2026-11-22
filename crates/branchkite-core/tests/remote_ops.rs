//! Fetch, pull and push through `Core`, against a bare origin.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use branchkite_core::{
    Core, CoreEvent, CoreOptions, GitErrorKind, JobKind, JobPhase, OpError, RepoId, SnapshotStatus,
    Tuning,
};
use support::sink::RecordingSink;
use support::TestRepo;

const WAIT: Duration = Duration::from_secs(15);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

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

    /// Requests a rescan and waits until it finished.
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
}

fn open(repo: &TestRepo) -> Fixture {
    let rt = runtime();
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

/// `(origin, local clone, second clone)` with `main` pushed.
fn trio() -> (TestRepo, TestRepo, TestRepo) {
    let (origin, local) = TestRepo::with_bare_origin();
    let other = TestRepo::clone_of(&origin);
    (origin, local, other)
}

/// Commits `file` = `content` in `repo` and pushes `main`.
fn push_commit(repo: &TestRepo, file: &str, content: &str) {
    repo.write(file, content);
    repo.commit(&format!("edit {file}"));
    repo.git(&["push", "-q", "origin", "main"]);
}

fn read(repo: &TestRepo, rel: &str) -> String {
    fs::read_to_string(repo.path().join(rel)).unwrap()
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

#[test]
fn fetch_prunes_remote_tracking_only() {
    let (_origin, local, other) = trio();
    other.git(&["checkout", "-q", "-b", "x"]);
    other.write("x.txt", "x\n");
    other.commit("x");
    other.git(&["push", "-q", "origin", "x"]);
    local.git(&["fetch", "-q", "origin"]);
    local.git(&["branch", "x", "origin/x"]);
    other.git(&["push", "-q", "origin", "--delete", "x"]);
    let f = open(&local);
    f.core.fetch_repo(f.id).unwrap();
    assert!(!local.git_may_fail(&["rev-parse", "-q", "--verify", "refs/remotes/origin/x"]));
    assert!(local.git_may_fail(&["rev-parse", "-q", "--verify", "refs/heads/x"]));
    f.shutdown();
}

#[test]
fn fetch_sets_last_fetch_ok() {
    let (_origin, local, _other) = trio();
    let f = open(&local);
    let start = f.sink.len();
    f.core.fetch_repo(f.id).unwrap();
    let last = f.core.get_repo_state(f.id).unwrap().last_fetch.unwrap();
    assert!(last.ok && !last.auto);
    assert_eq!(last.error, None);
    f.sink.wait_for_after(
        start,
        |e| {
            matches!(e, CoreEvent::RepoStateChanged { repo_id, state }
            if *repo_id == f.id && state.last_fetch.as_ref().is_some_and(|l| l.ok))
        },
        WAIT,
    );
    f.shutdown();
}

#[test]
fn fetch_failure_sets_last_fetch_error() {
    let (_origin, local, _other) = trio();
    local.git(&["remote", "set-url", "origin", "https://127.0.0.1:9/x.git"]);
    let f = open(&local);
    let err = f.core.fetch_repo(f.id).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Network);
    let last = f.core.get_repo_state(f.id).unwrap().last_fetch.unwrap();
    assert!(!last.ok);
    let failure = last.error.unwrap();
    assert_eq!(failure.kind, GitErrorKind::Network);
    assert_eq!(failure.remote.as_deref(), Some("origin"));
    f.shutdown();
}

#[test]
fn fetch_success_clears_previous_error() {
    let (origin, local, _other) = trio();
    let good = origin.path().to_str().unwrap().to_owned();
    local.git(&["remote", "set-url", "origin", "https://127.0.0.1:9/x.git"]);
    let f = open(&local);
    f.core.fetch_repo(f.id).unwrap_err();
    assert!(f
        .core
        .get_repo_state(f.id)
        .unwrap()
        .last_fetch
        .unwrap()
        .error
        .is_some());
    local.git(&["remote", "set-url", "origin", &good]);
    f.core.fetch_repo(f.id).unwrap();
    let last = f.core.get_repo_state(f.id).unwrap().last_fetch.unwrap();
    assert!(last.ok);
    assert_eq!(last.error, None);
    f.shutdown();
}

#[test]
fn cancelled_fetch_records_nothing() {
    let (_origin, local, _other) = trio();
    let scripts = tempfile::tempdir().unwrap();
    let slow = scripts.path().join("slow-upload-pack");
    fs::write(&slow, "#!/bin/sh\nsleep 30\nexec git-upload-pack \"$@\"\n").unwrap();
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o755)).unwrap();
    local.git(&["config", "remote.origin.uploadpack", slow.to_str().unwrap()]);
    let f = open(&local);
    let start = f.sink.len();
    let err = std::thread::scope(|s| {
        let fetch = s.spawn(|| f.core.fetch_repo(f.id));
        let started = f.sink.wait_for_after(
            start,
            |e| {
                matches!(e, CoreEvent::GitJob(j)
                    if j.kind == JobKind::Fetch && j.phase == JobPhase::Started)
            },
            WAIT,
        );
        let CoreEvent::GitJob(job) = started else {
            unreachable!()
        };
        std::thread::sleep(Duration::from_millis(300));
        f.core.cancel_git_job(f.id, job.job_id).unwrap();
        fetch.join().unwrap().unwrap_err()
    });
    assert_eq!(err.message, "Cancelled");
    assert_eq!(f.core.get_repo_state(f.id).unwrap().last_fetch, None);
    f.shutdown();
}

#[test]
fn pull_merge_mode() {
    let (_origin, local, other) = trio();
    push_commit(&other, "remote.txt", "r\n");
    local.write("local.txt", "l\n");
    local.commit("local");
    let f = open(&local);
    f.core.pull_branch(f.id, "main", false).unwrap();
    assert_eq!(parents(&local), 2);
    assert_eq!(read(&local, "remote.txt"), "r\n");
    f.shutdown();
}

#[test]
fn pull_rebase_mode() {
    let (_origin, local, other) = trio();
    push_commit(&other, "remote.txt", "r\n");
    local.write("local.txt", "l\n");
    local.commit("local");
    let f = open(&local);
    f.core
        .update_settings(serde_json::json!({ "pullMode": "rebase" }))
        .unwrap();
    f.core.pull_branch(f.id, "main", false).unwrap();
    assert_eq!(parents(&local), 1);
    assert_eq!(local.git(&["log", "-1", "--format=%s"]), "local");
    assert_eq!(read(&local, "remote.txt"), "r\n");
    f.shutdown();
}

/// Remote changed `a.txt`; local has an uncommitted edit of it.
fn dirty_conflict() -> (TestRepo, TestRepo, TestRepo) {
    let (origin, local, other) = trio();
    push_commit(&other, "a.txt", "remote\n");
    local.write("a.txt", "dirty\n");
    (origin, local, other)
}

#[test]
fn pull_local_changes_classified() {
    let (_origin, local, _other) = dirty_conflict();
    let f = open(&local);
    assert_eq!(
        kind(f.core.pull_branch(f.id, "main", false)),
        GitErrorKind::LocalChanges
    );
    assert_eq!(read(&local, "a.txt"), "dirty\n");
    f.shutdown();
}

#[test]
fn pull_stash_first_retries() {
    let (_origin, local, _other) = dirty_conflict();
    let f = open(&local);
    f.core.pull_branch(f.id, "main", true).unwrap();
    assert!(local
        .git(&["stash", "list"])
        .contains("BranchKite: main before pull"));
    assert_eq!(read(&local, "a.txt"), "remote\n");
    f.shutdown();
}

#[test]
fn pull_stash_retry_fails_keeps_stash() {
    // `stash -u` takes every kind of local change, so the retry is made to
    // fail another way: the remote is unreachable once the stash exists.
    let (_origin, local, _other) = trio();
    local.git(&["remote", "set-url", "origin", "https://127.0.0.1:9/x.git"]);
    local.write("a.txt", "dirty\n");
    local.write("untracked.txt", "u\n");
    let f = open(&local);
    assert_eq!(
        kind(f.core.pull_branch(f.id, "main", true)),
        GitErrorKind::Network
    );
    assert!(local
        .git(&["stash", "list"])
        .contains("BranchKite: main before pull"));
    // Nothing popped: the changes stay in the stash.
    assert_eq!(read(&local, "a.txt"), "a\n");
    assert!(!local.path().join("untracked.txt").exists());
    f.shutdown();
}

/// `feature` pushed from `other`, tracked by a local `feature`.
fn feature_pair() -> (TestRepo, TestRepo, TestRepo) {
    let (origin, local, other) = trio();
    other.git(&["checkout", "-q", "-b", "feature"]);
    other.write("f.txt", "1\n");
    other.commit("f1");
    other.git(&["push", "-q", "origin", "feature"]);
    local.git(&["fetch", "-q", "origin"]);
    local.git(&["branch", "--track", "feature", "origin/feature"]);
    (origin, local, other)
}

fn push_feature(other: &TestRepo, file: &str) {
    other.write(file, "2\n");
    other.commit("f2");
    other.git(&["push", "-q", "origin", "feature"]);
}

#[test]
fn pull_nonactive_fast_forwards() {
    let (_origin, local, other) = feature_pair();
    push_feature(&other, "f2.txt");
    let tip = other.git(&["rev-parse", "HEAD"]);
    let head = local.git(&["rev-parse", "HEAD"]);
    let f = open(&local);
    f.core.pull_branch(f.id, "feature", false).unwrap();
    assert_eq!(local.git(&["rev-parse", "feature"]), tip);
    assert_eq!(local.git(&["rev-parse", "HEAD"]), head);
    assert!(!local.path().join("f2.txt").exists());
    f.shutdown();
}

#[test]
fn pull_nonactive_diverged() {
    let (_origin, local, other) = feature_pair();
    push_feature(&other, "f2.txt");
    local.git(&["checkout", "-q", "feature"]);
    local.write("mine.txt", "m\n");
    local.commit("mine");
    local.git(&["checkout", "-q", "main"]);
    let f = open(&local);
    let err = f.core.pull_branch(f.id, "feature", false).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Diverged);
    assert_eq!(
        err.message,
        "Diverged from origin/feature: switch to it to pull"
    );
    f.shutdown();
}

#[test]
fn pull_nonactive_checked_out_elsewhere_is_other() {
    let (_origin, local, other) = feature_pair();
    push_feature(&other, "f2.txt");
    let wt = tempfile::tempdir().unwrap();
    let wt_path: PathBuf = wt.path().join("wt");
    local.git(&[
        "worktree",
        "add",
        "-q",
        wt_path.to_str().unwrap(),
        "feature",
    ]);
    let f = open(&local);
    assert_eq!(
        kind(f.core.pull_branch(f.id, "feature", false)),
        GitErrorKind::Other
    );
    f.shutdown();
}

#[test]
fn pull_refused_without_upstream() {
    let (_origin, local, _other) = trio();
    local.git(&["checkout", "-q", "-b", "solo"]);
    let f = open(&local);
    let err = f.core.pull_branch(f.id, "solo", false).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert!(err.message.contains("No upstream"));
    f.shutdown();
}

#[test]
fn pull_refused_during_merge() {
    let (_origin, local, _other) = trio();
    local.git(&["checkout", "-q", "-b", "side"]);
    local.write("a.txt", "side\n");
    local.commit("side");
    local.git(&["checkout", "-q", "main"]);
    local.write("a.txt", "main\n");
    local.commit("main");
    assert!(!local.git_may_fail(&["merge", "side"]));
    let f = open(&local);
    f.rescan();
    let start = f.sink.len();
    let err = f.core.pull_branch(f.id, "main", false).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert!(err.message.contains("in progress"));
    let events = f.sink.events();
    assert!(
        !events[start..]
            .iter()
            .any(|e| matches!(e, CoreEvent::GitJob(_))),
        "a git job started"
    );
    f.shutdown();
}

fn remote_tip(origin: &TestRepo, r: &str) -> String {
    origin.git(&["rev-parse", r])
}

#[test]
fn push_with_upstream() {
    let (origin, local, _other) = trio();
    local.write("b.txt", "b\n");
    let tip = local.commit("ahead");
    let f = open(&local);
    f.core.push_branch(f.id, "main").unwrap();
    assert_eq!(remote_tip(&origin, "main"), tip);
    f.shutdown();
}

#[test]
fn push_sets_upstream() {
    let (origin, local, _other) = trio();
    local.git(&["checkout", "-q", "-b", "topic"]);
    local.write("t.txt", "t\n");
    let tip = local.commit("topic");
    let f = open(&local);
    f.core.push_branch(f.id, "topic").unwrap();
    assert_eq!(
        local.git(&["config", "branch.topic.merge"]),
        "refs/heads/topic"
    );
    assert_eq!(remote_tip(&origin, "topic"), tip);
    f.shutdown();
}

#[test]
fn push_different_upstream_name() {
    let (origin, local, other) = trio();
    other.git(&["checkout", "-q", "-b", "feature/wip"]);
    other.git(&["push", "-q", "origin", "feature/wip"]);
    local.git(&["fetch", "-q", "origin"]);
    local.git(&["checkout", "-q", "-b", "wip", "origin/feature/wip"]);
    assert_eq!(
        local.git(&["config", "branch.wip.merge"]),
        "refs/heads/feature/wip"
    );
    local.write("w.txt", "w\n");
    let tip = local.commit("wip");
    let f = open(&local);
    f.core.push_branch(f.id, "wip").unwrap();
    assert_eq!(remote_tip(&origin, "feature/wip"), tip);
    assert!(!origin.git_may_fail(&["rev-parse", "-q", "--verify", "refs/heads/wip"]));
    f.shutdown();
}

#[test]
fn push_rejected_when_remote_moved() {
    let (_origin, local, other) = trio();
    push_commit(&other, "r.txt", "r\n");
    local.write("l.txt", "l\n");
    local.commit("local");
    let f = open(&local);
    assert_eq!(
        kind(f.core.push_branch(f.id, "main")),
        GitErrorKind::Rejected
    );
    f.shutdown();
}

#[test]
fn push_no_origin() {
    let (_origin, local, _other) = trio();
    local.git(&["remote", "rename", "origin", "upstream"]);
    local.git(&["checkout", "-q", "-b", "lonely"]);
    let f = open(&local);
    let err = f.core.push_branch(f.id, "lonely").unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert!(err.message.contains("No origin remote"));
    f.shutdown();
}

#[test]
fn get_remote_names_lists() {
    let (_origin, local, _other) = trio();
    let f = open(&local);
    assert_eq!(f.core.get_remote_names(f.id).unwrap(), vec!["origin"]);
    f.shutdown();
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn never_force() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src.join("remote"), &mut files);
    rs_files(&src.join("merge"), &mut files);
    files.push(src.join("stash.rs"));
    files.push(src.join("branch_ops.rs"));
    assert!(files.len() >= 8, "{files:?}");
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        for banned in ["--force", "--autostash"] {
            assert!(
                !text.contains(banned),
                "{} contains {banned}",
                file.display()
            );
        }
    }
}
