mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ramuri_core::runtime::actor::{ActorCtx, RepoHandle};
use ramuri_core::runtime::{
    cache, CoreEvent, ErrorKind, RepoSnapshot, ScanLimiter, SnapshotStatus, Tuning,
};
use ramuri_core::{
    resolve_login_env, Head, Operation, ProcEnv, RepoData, RepoId, RepoInfo, ScanError,
    WorktreeCounts,
};
use support::sink::RecordingSink;
use support::TestRepo;
use time::OffsetDateTime;
use tokio::runtime::Runtime;

const WAIT: Duration = Duration::from_secs(10);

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
        parent: None,
    }
}

fn ctx(data_dir: &Path, sink: &Arc<RecordingSink>) -> ActorCtx {
    ActorCtx::new(
        env(),
        data_dir.to_path_buf(),
        Arc::new(ScanLimiter::new(2)),
        sink.clone(),
    )
}

/// Short timings so retry tests run fast.
fn fast_tuning() -> Tuning {
    Tuning {
        debounce_quiet: Duration::from_millis(20),
        debounce_max: Duration::from_millis(50),
        ..Tuning::default()
    }
}

fn sample_data(head: &str) -> RepoData {
    RepoData {
        head: Head::Branch { name: head.into() },
        operation: Operation::None,
        base: None,
        local_branches: vec![],
        remote_branches: vec![],
        worktree: WorktreeCounts::default(),
        stash_count: 0,
        linked_worktrees: vec![],
        last_activity: None,
    }
}

fn snap(e: &CoreEvent) -> Option<&RepoSnapshot> {
    match e {
        CoreEvent::RepoSnapshot(s) => Some(s),
        _ => None,
    }
}

/// Waits for a snapshot of `id` with `version >= min` matching `pred`.
fn wait_snap(
    sink: &RecordingSink,
    id: RepoId,
    min: u64,
    pred: impl Fn(&RepoSnapshot) -> bool,
) -> RepoSnapshot {
    let e = sink.wait_for(
        |e| snap(e).is_some_and(|s| s.repo_id == id && s.version >= min && pred(s)),
        WAIT,
    );
    snap(&e).unwrap().clone()
}

fn is_fresh(s: &RepoSnapshot) -> bool {
    s.status == SnapshotStatus::Fresh && !s.scanning
}

fn repo_with_commit() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("first");
    repo
}

#[test]
fn first_load_then_fresh() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(1);

    let handle = RepoHandle::spawn(
        ctx(data_dir.path(), &sink),
        info(id, repo.path()),
        Default::default(),
    );
    assert_eq!(handle.id(), id);
    wait_snap(&sink, id, 3, |_| true);

    let snaps = sink.snapshots(id);
    let first = &snaps[0];
    assert_eq!(first.version, 1);
    assert_eq!(first.status, SnapshotStatus::FirstLoad);
    assert!(!first.scanning);
    assert!(first.data.is_none());
    assert!(first.scanned_at.is_none());

    let start = &snaps[1];
    assert_eq!(start.version, 2);
    assert!(start.scanning);
    assert_eq!(start.status, SnapshotStatus::FirstLoad);

    let fresh = &snaps[2];
    assert_eq!(fresh.version, 3);
    assert!(is_fresh(fresh));
    let data = fresh.data.as_ref().expect("fresh data");
    assert_eq!(
        data.head,
        Head::Branch {
            name: "main".into()
        }
    );
    assert!(fresh.scanned_at.is_some());
    assert_eq!(handle.current(), *fresh);

    // The cache is written after a Fresh result.
    let (cached, at) = cache::load(data_dir.path(), id).expect("cache written");
    assert_eq!(&cached, data);
    assert_eq!(Some(at), fresh.scanned_at);

    rt.block_on(handle.shutdown());
}

#[test]
fn cached_then_fresh() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(2);
    let seeded = sample_data("seeded");
    let seeded_at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
    cache::save(data_dir.path(), id, &seeded, seeded_at).unwrap();

    let handle = RepoHandle::spawn(
        ctx(data_dir.path(), &sink),
        info(id, repo.path()),
        Default::default(),
    );
    let fresh = wait_snap(&sink, id, 2, is_fresh);

    let first = sink.snapshots(id)[0].clone();
    assert_eq!(first.version, 1);
    assert_eq!(first.status, SnapshotStatus::Cached);
    assert!(!first.scanning);
    assert_eq!(first.data, Some(seeded));
    assert_eq!(first.scanned_at, Some(seeded_at));

    assert_eq!(
        fresh.data.unwrap().head,
        Head::Branch {
            name: "main".into()
        }
    );
    assert!(fresh.scanned_at.unwrap() > seeded_at);

    rt.block_on(handle.shutdown());
}

#[test]
fn versions_strictly_increase() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(3);

    let handle = RepoHandle::spawn(
        ctx(data_dir.path(), &sink),
        info(id, repo.path()),
        Default::default(),
    );
    let mut last = wait_snap(&sink, id, 1, is_fresh).version;
    for i in 0..5 {
        // Alternate debounced and priority requests.
        handle.request_scan(i % 2 == 0);
        last = wait_snap(&sink, id, last + 1, is_fresh).version;
    }

    let versions: Vec<u64> = sink.snapshots(id).iter().map(|s| s.version).collect();
    assert!(
        versions.windows(2).all(|w| w[1] > w[0]),
        "versions not strictly increasing: {versions:?}"
    );
    let fresh_count = sink.snapshots(id).iter().filter(|s| is_fresh(s)).count();
    assert_eq!(fresh_count, 6, "initial scan + 5 requested scans");
    // Same data each time still publishes Fresh with a new version.
    assert_eq!(handle.current().version, last);

    rt.block_on(handle.shutdown());
}

#[test]
fn missing_root_keeps_data() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(4);

    let handle = RepoHandle::spawn(
        ctx(data_dir.path(), &sink),
        info(id, repo.path()),
        Default::default(),
    );
    let fresh = wait_snap(&sink, id, 1, is_fresh);

    let moved = PathBuf::from(format!("{}-moved", repo.path().display()));
    fs::rename(repo.path(), &moved).unwrap();
    handle.reconcile();
    let err = wait_snap(&sink, id, fresh.version + 1, |s| {
        matches!(s.status, SnapshotStatus::Error { .. })
    });
    // Restore before asserting so the temp dir is cleaned up either way.
    fs::rename(&moved, repo.path()).unwrap();

    assert!(matches!(
        err.status,
        SnapshotStatus::Error {
            kind: ErrorKind::FolderMissing,
            ..
        }
    ));
    assert!(!err.scanning);
    assert!(err.data.is_some());
    assert_eq!(err.data, fresh.data);
    assert_eq!(err.scanned_at, fresh.scanned_at);

    rt.block_on(handle.shutdown());
}

static FAIL_CALLS: AtomicUsize = AtomicUsize::new(0);

fn always_transient(
    _env: &ProcEnv,
    _root: &Path,
    _base: Option<&str>,
) -> Result<RepoData, ScanError> {
    FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
    Err(ScanError::Transient("lock held".into()))
}

#[test]
fn three_failures_unreadable() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = TestRepo::new();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(5);
    let mut ctx = ctx(data_dir.path(), &sink);
    ctx.tuning = fast_tuning();
    ctx.scan_fn = always_transient;

    let handle = RepoHandle::spawn(ctx, info(id, repo.path()), Default::default());
    let err = wait_snap(&sink, id, 1, |s| {
        matches!(s.status, SnapshotStatus::Error { .. })
    });
    assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 3);
    assert!(matches!(
        err.status,
        SnapshotStatus::Error {
            kind: ErrorKind::Unreadable,
            ..
        }
    ));
    assert!(!err.scanning);

    // Failures 1 and 2 change nothing visible: only `scanning` toggles.
    let snaps = sink.snapshots(id);
    let shape: Vec<(u64, bool)> = snaps.iter().map(|s| (s.version, s.scanning)).collect();
    assert_eq!(
        shape,
        vec![
            (1, false),
            (2, true),
            (3, false),
            (4, true),
            (5, false),
            (6, true),
            (7, false)
        ]
    );
    for s in &snaps[..6] {
        assert_eq!(s.status, SnapshotStatus::FirstLoad);
        assert!(s.data.is_none());
    }

    // No auto-retry after Unreadable...
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(sink.snapshots(id).len(), 7);

    // ...until the next request.
    let before = sink.len();
    handle.request_scan(true);
    sink.wait_for_after(
        before,
        |e| snap(e).is_some_and(|s| s.version > 7 && !s.scanning),
        WAIT,
    );
    assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 4);

    // The explicit request resets the failure count: 3 more tries (versions
    // 8-13) before the actor stops retrying again. The status stays
    // `Unreadable` meanwhile; only `scanning` toggles.
    let last = wait_snap(&sink, id, 13, |s| !s.scanning);
    assert_eq!(last.version, 13);
    assert!(matches!(
        last.status,
        SnapshotStatus::Error {
            kind: ErrorKind::Unreadable,
            ..
        }
    ));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 6);
    assert_eq!(sink.snapshots(id).len(), 13);

    rt.block_on(handle.shutdown());
}

static GATE_OPEN: AtomicBool = AtomicBool::new(false);
static GATED_CALLS: AtomicUsize = AtomicUsize::new(0);

fn gated_scan(_env: &ProcEnv, _root: &Path, _base: Option<&str>) -> Result<RepoData, ScanError> {
    GATED_CALLS.fetch_add(1, Ordering::SeqCst);
    while !GATE_OPEN.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(sample_data("main"))
}

#[test]
fn pending_scans_collapse() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = TestRepo::new();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(6);
    let mut ctx = ctx(data_dir.path(), &sink);
    ctx.tuning = fast_tuning();
    ctx.scan_fn = gated_scan;

    let handle = RepoHandle::spawn(ctx, info(id, repo.path()), Default::default());
    // The first scan is running (and blocked on the gate).
    wait_snap(&sink, id, 2, |s| s.scanning);
    for i in 0..10 {
        handle.request_scan(i % 2 == 0);
    }
    GATE_OPEN.store(true, Ordering::SeqCst);

    let first = wait_snap(&sink, id, 3, is_fresh);
    let second = wait_snap(&sink, id, first.version + 1, is_fresh);
    // Give any extra (wrong) scan time to start: well past the debounce window.
    std::thread::sleep(Duration::from_millis(300));

    assert_eq!(GATED_CALLS.load(Ordering::SeqCst), 2);
    let starts = sink.snapshots(id).iter().filter(|s| s.scanning).count();
    assert_eq!(starts, 2, "exactly one more scan after the running one");
    assert_eq!(handle.current().version, second.version);

    rt.block_on(handle.shutdown());
    // Nothing is published after shutdown returns.
    let len = sink.len();
    handle.request_scan(true);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(sink.len(), len);
}

static SEEN_BASES: std::sync::Mutex<Vec<Option<String>>> = std::sync::Mutex::new(Vec::new());

fn base_recording_scan(
    _env: &ProcEnv,
    _root: &Path,
    base: Option<&str>,
) -> Result<RepoData, ScanError> {
    SEEN_BASES.lock().unwrap().push(base.map(str::to_owned));
    Ok(sample_data("main"))
}

/// A scan reads the base override from the shared state, not from a copy
/// taken at spawn: a `StateChanged` lost to a restarting actor cannot leave
/// it scanning with a stale base.
#[test]
fn scan_reads_base_override_from_shared_state() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = TestRepo::new();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let id = RepoId(7);
    let mut ctx = ctx(data_dir.path(), &sink);
    ctx.tuning = fast_tuning();
    ctx.scan_fn = base_recording_scan;
    let state: ramuri_core::runtime::actor::SharedRepoState = Default::default();

    let handle = RepoHandle::spawn(ctx, info(id, repo.path()), state.clone());
    let first = wait_snap(&sink, id, 3, is_fresh);
    assert_eq!(SEEN_BASES.lock().unwrap().last().cloned(), Some(None));

    // Updated without a `StateChanged` message reaching the actor.
    state.lock().unwrap().base_override = Some("dev".into());
    handle.request_scan(true);
    wait_snap(&sink, id, first.version + 1, is_fresh);
    assert_eq!(
        SEEN_BASES.lock().unwrap().last().cloned(),
        Some(Some("dev".to_string()))
    );
    rt.block_on(handle.shutdown());
}
