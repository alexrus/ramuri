//! Per-repo watcher: relevant events schedule scans, ignored paths are
//! dropped, activity is tracked and persisted (spec: Activity signal,
//! Watching and scanning).

mod support;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use branchkite_core::runtime::actor::{ActorCtx, RepoHandle};
use branchkite_core::runtime::{CoreEvent, ErrorKind, RepoSnapshot, ScanLimiter, SnapshotStatus};
use branchkite_core::{
    load_repo_state, resolve_login_env, scan_repo, ProcEnv, RepoData, RepoId, RepoInfo, RepoState,
    ScanError,
};
use support::sink::RecordingSink;
use support::TestRepo;
use tokio::runtime::Runtime;

/// FSEvents latency plus debounce plus scan.
const WAIT: Duration = Duration::from_secs(2);
/// Window in which an ignored write must not produce a new version.
const QUIET: Duration = Duration::from_secs(1);
/// Lets the watcher start and stray startup events settle.
const SETTLE: Duration = Duration::from_millis(500);

fn env() -> ProcEnv {
    resolve_login_env().expect("git on PATH")
}

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn info(id: RepoId, root: &Path) -> RepoInfo {
    RepoInfo {
        id,
        root: root.to_path_buf(),
        name: root.file_name().unwrap().to_string_lossy().into_owned(),
        identity: None,
    }
}

fn spawn(repo_root: &Path, data_dir: &Path, sink: &Arc<RecordingSink>, id: RepoId) -> RepoHandle {
    let ctx = ActorCtx::new(
        env(),
        data_dir.to_path_buf(),
        Arc::new(ScanLimiter::new(2)),
        sink.clone(),
    );
    RepoHandle::spawn(ctx, info(id, repo_root), RepoState::default())
}

fn snap(e: &CoreEvent) -> Option<&RepoSnapshot> {
    match e {
        CoreEvent::RepoSnapshot(s) => Some(s),
        _ => None,
    }
}

fn is_fresh(s: &RepoSnapshot) -> bool {
    s.status == SnapshotStatus::Fresh && !s.scanning
}

/// Waits (up to `timeout`) for a snapshot of `id` newer than `after` matching `pred`.
fn wait_snap(
    sink: &RecordingSink,
    id: RepoId,
    after: u64,
    timeout: Duration,
    pred: impl Fn(&RepoSnapshot) -> bool,
) -> RepoSnapshot {
    let e = sink.wait_for(
        |e| snap(e).is_some_and(|s| s.repo_id == id && s.version > after && pred(s)),
        timeout,
    );
    snap(&e).unwrap().clone()
}

/// Waits for the spawn-time scan's `Fresh` snapshot, then lets the watcher settle.
fn initial_fresh(sink: &RecordingSink, handle: &RepoHandle) -> RepoSnapshot {
    wait_snap(sink, handle.id(), 0, Duration::from_secs(10), is_fresh);
    std::thread::sleep(SETTLE);
    handle.current()
}

/// Asserts no snapshot newer than `version` is published within `QUIET`.
fn assert_quiet(handle: &RepoHandle, version: u64) {
    let deadline = Instant::now() + QUIET;
    while Instant::now() < deadline {
        let current = handle.current();
        assert_eq!(
            current.version, version,
            "unexpected new version: {current:#?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn repo_with_commit() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("first");
    repo
}

fn repo_ignoring_target() -> TestRepo {
    let repo = TestRepo::new();
    repo.write(".gitignore", "target/\n");
    repo.write("a.txt", "a\n");
    repo.commit("first");
    repo
}

#[test]
fn file_edit_triggers_fresh_scan() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(1);
    let handle = spawn(repo.path(), data_dir.path(), &sink, id);
    let base = initial_fresh(&sink, &handle);
    assert_eq!(base.data.as_ref().unwrap().worktree.untracked, 0);

    repo.write("new.txt", "new\n");

    wait_snap(&sink, id, base.version, WAIT, |s| {
        is_fresh(s) && s.data.as_ref().unwrap().worktree.untracked == 1
    });
    rt.block_on(handle.shutdown());
}

#[test]
fn ignored_path_no_scan() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_ignoring_target();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(2);
    let handle = spawn(repo.path(), data_dir.path(), &sink, id);
    let base = initial_fresh(&sink, &handle);

    repo.write("target/x", "build output\n");

    assert_quiet(&handle, base.version);
    rt.block_on(handle.shutdown());
}

#[test]
fn ignored_path_no_activity() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_ignoring_target();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(3);
    let handle = spawn(repo.path(), data_dir.path(), &sink, id);
    let base = initial_fresh(&sink, &handle);

    repo.write("target/x", "build output\n");
    std::thread::sleep(QUIET);

    // A later relevant git-dir change (no activity of its own) makes the
    // actor publish its current activity time.
    repo.git(&["branch", "side"]);
    let after = wait_snap(&sink, id, base.version, WAIT, |s| {
        is_fresh(s)
            && s.data
                .as_ref()
                .unwrap()
                .local_branches
                .iter()
                .any(|b| b.name == "side")
    });
    assert_eq!(
        after.data.as_ref().unwrap().last_activity,
        base.data.as_ref().unwrap().last_activity,
        "an ignored write must not count as activity"
    );

    rt.block_on(handle.shutdown());
    assert_eq!(
        load_repo_state(data_dir.path(), id).watcher_activity_at,
        None
    );
}

#[test]
fn commit_from_cli_triggers_scan() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(4);
    let handle = spawn(repo.path(), data_dir.path(), &sink, id);
    let base = initial_fresh(&sink, &handle);

    repo.git(&["commit", "-q", "--allow-empty", "-m", "second"]);
    let new_tip = repo.git(&["rev-parse", "HEAD"]);

    wait_snap(&sink, id, base.version, WAIT, |s| {
        is_fresh(s)
            && s.data
                .as_ref()
                .unwrap()
                .local_branches
                .iter()
                .any(|b| b.name == "main" && b.tip_sha == new_tip)
    });
    rt.block_on(handle.shutdown());
}

#[test]
fn activity_flushed_on_shutdown() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(5);
    let handle = spawn(repo.path(), data_dir.path(), &sink, id);
    let base = initial_fresh(&sink, &handle);
    let before = time::OffsetDateTime::now_utc();

    repo.write("new.txt", "new\n");
    let after = wait_snap(&sink, id, base.version, WAIT, |s| {
        is_fresh(s) && s.data.as_ref().unwrap().worktree.untracked == 1
    });
    let published = after.data.as_ref().unwrap().last_activity.unwrap();
    assert!(
        published >= before,
        "published activity {published} < {before}"
    );
    // The flush interval (60 s) has not elapsed: nothing on disk yet.
    assert_eq!(
        load_repo_state(data_dir.path(), id).watcher_activity_at,
        None
    );

    rt.block_on(handle.shutdown());
    let on_disk = load_repo_state(data_dir.path(), id)
        .watcher_activity_at
        .expect("activity flushed on shutdown");
    assert!(on_disk >= before, "flushed activity {on_disk} < {before}");
}

#[test]
fn root_removed_then_restored() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(6);
    let handle = spawn(repo.path(), data_dir.path(), &sink, id);
    let base = initial_fresh(&sink, &handle);

    let away = repo.path().with_file_name(format!(
        "{}-away",
        repo.path().file_name().unwrap().to_string_lossy()
    ));
    fs::rename(repo.path(), &away).unwrap();

    let missing = wait_snap(&sink, id, base.version, WAIT, |s| {
        matches!(
            s.status,
            SnapshotStatus::Error {
                kind: ErrorKind::FolderMissing,
                ..
            }
        )
    });
    assert!(missing.data.is_some(), "data kept on FolderMissing");

    fs::rename(&away, repo.path()).unwrap();
    handle.reconcile();
    let fresh = wait_snap(&sink, id, missing.version, WAIT, is_fresh);
    assert!(fresh.data.is_some());

    // The watcher is live again: a new file is seen.
    repo.write("new.txt", "new\n");
    wait_snap(&sink, id, fresh.version, WAIT, |s| {
        is_fresh(s) && s.data.as_ref().unwrap().worktree.untracked == 1
    });
    rt.block_on(handle.shutdown());
}

static FIRST_SCAN_READ: AtomicBool = AtomicBool::new(false);
static FIRST_SCAN_GATE: AtomicBool = AtomicBool::new(false);

/// Reads the repo, then (first call only) holds the result until the gate
/// opens: changes made meanwhile are not in that scan's result.
fn gated_first_scan(env: &ProcEnv, root: &Path, base: Option<&str>) -> Result<RepoData, ScanError> {
    let result = scan_repo(env, root, base);
    if !FIRST_SCAN_READ.swap(true, Ordering::SeqCst) {
        while !FIRST_SCAN_GATE.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    result
}

#[test]
fn edit_during_first_scan_triggers_follow_up() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(7);
    let mut ctx = ActorCtx::new(
        env(),
        data_dir.path().to_path_buf(),
        Arc::new(ScanLimiter::new(2)),
        sink.clone(),
    );
    ctx.scan_fn = gated_first_scan;
    let handle = RepoHandle::spawn(ctx, info(id, repo.path()), RepoState::default());

    // The first scan started its watcher, read the repo and now blocks.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !FIRST_SCAN_READ.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "first scan never ran");
        std::thread::sleep(Duration::from_millis(10));
    }
    repo.write("new.txt", "new\n");
    // Let the event reach the actor while the scan still runs.
    std::thread::sleep(QUIET);
    FIRST_SCAN_GATE.store(true, Ordering::SeqCst);

    let first = wait_snap(&sink, id, 0, WAIT, is_fresh);
    assert_eq!(first.data.as_ref().unwrap().worktree.untracked, 0);
    wait_snap(&sink, id, first.version, WAIT, |s| {
        is_fresh(s) && s.data.as_ref().unwrap().worktree.untracked == 1
    });
    rt.block_on(handle.shutdown());
}
