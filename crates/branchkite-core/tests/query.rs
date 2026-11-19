//! Versioned on-demand queries through the repo actor (spec: Snapshot,
//! "Every query runs through the repo's actor and returns the snapshot
//! version it was computed against").

mod support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::time::{Duration, Instant};

use branchkite_core::runtime::actor::{ActorCtx, RepoHandle};
use branchkite_core::runtime::{
    CoreEvent, EventSink, JobId, JobPhase, RunError, RunOpts, ScanLimiter,
};
use branchkite_core::snapshot::{scan_repo, RepoData, ScanError};
use branchkite_core::{resolve_login_env, ProcEnv, RepoId, RepoInfo, RepoState, SnapshotStatus};
use support::TestRepo;
use tokio::runtime::Runtime;

/// Upper bound for any single wait in these tests.
const WAIT: Duration = Duration::from_secs(10);

/// Records every event with the time it arrived.
#[derive(Default)]
struct TimedSink {
    events: Mutex<Vec<(Instant, CoreEvent)>>,
    changed: Condvar,
}

impl TimedSink {
    /// Waits until some event matches `pred`; returns when it arrived.
    fn wait_for(&self, pred: impl Fn(&CoreEvent) -> bool) -> Instant {
        let deadline = Instant::now() + WAIT;
        let mut events = self.events.lock().unwrap();
        loop {
            if let Some((t, _)) = events.iter().find(|(_, e)| pred(e)) {
                return *t;
            }
            let now = Instant::now();
            assert!(now < deadline, "timed out waiting; got {events:#?}");
            events = self.changed.wait_timeout(events, deadline - now).unwrap().0;
        }
    }

    fn job_phase(&self, job: JobId, pred: impl Fn(&JobPhase) -> bool) -> Instant {
        self.wait_for(|e| matches!(e, CoreEvent::GitJob(j) if j.job_id == job && pred(&j.phase)))
    }
}

impl EventSink for TimedSink {
    fn emit(&self, e: CoreEvent) {
        self.events.lock().unwrap().push((Instant::now(), e));
        self.changed.notify_all();
    }
}

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn ctx(data_dir: &Path, sink: &Arc<TimedSink>) -> ActorCtx {
    ActorCtx::new(
        resolve_login_env().expect("git on PATH"),
        data_dir.to_path_buf(),
        Arc::new(ScanLimiter::new(2)),
        sink.clone(),
    )
}

fn spawn(ctx: &ActorCtx, root: &Path, id: RepoId) -> RepoHandle {
    let info = RepoInfo {
        id,
        root: root.to_path_buf(),
        name: root.file_name().unwrap().to_string_lossy().into_owned(),
        identity: None,
    };
    RepoHandle::spawn(ctx.clone(), info, RepoState::default())
}

/// Waits for a finished, successful scan of `id`.
fn fresh(sink: &TimedSink, id: RepoId) {
    sink.wait_for(|e| {
        matches!(e, CoreEvent::RepoSnapshot(s)
            if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
    });
}

fn repo_with_commit() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("first");
    repo
}

/// An empty commit whose editor sleeps 0.5 s: a write that takes a while.
fn slow_commit() -> (Vec<OsString>, RunOpts) {
    let opts = RunOpts {
        env: vec![
            ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_EDITOR".into(), "sh -c 'sleep 0.5'".into()),
        ],
        ..RunOpts::default()
    };
    let args = ["commit", "-q", "--allow-empty", "--allow-empty-message"]
        .iter()
        .map(OsString::from)
        .collect();
    (args, opts)
}

#[test]
fn query_returns_current_version() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(1);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    fresh(&sink, id);
    // Let the watcher's startup events settle so the version stays put.
    std::thread::sleep(Duration::from_millis(500));

    let before = handle.current().version;
    let got = rt
        .block_on(handle.query(|q| {
            let head = std::process::Command::new(&q.env.git)
                .args(["rev-parse", "HEAD"])
                .current_dir(q.root)
                .output()
                .unwrap();
            (
                q.root.to_path_buf(),
                q.git_dir.to_path_buf(),
                String::from_utf8_lossy(&head.stdout).trim().to_owned(),
            )
        }))
        .unwrap();
    let after = handle.current().version;

    assert!(
        got.version >= before && got.version <= after,
        "{before} <= {} <= {after}",
        got.version
    );
    assert!(got.version > 1, "computed against a scanned snapshot");
    let (root, git_dir, head) = got.value;
    assert_eq!(root, repo.path());
    assert_eq!(git_dir, repo.path().join(".git").canonicalize().unwrap());
    assert_eq!(head, repo.git(&["rev-parse", "HEAD"]));
    rt.block_on(handle.shutdown());
}

#[test]
fn query_waits_for_write() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(2);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    fresh(&sink, id);

    let (args, opts) = slow_commit();
    let (job, write) = handle.run_git(args, opts);
    let write = rt.spawn(write);
    sink.job_phase(job, |p| *p == JobPhase::Started);

    let got = rt.block_on(handle.query(|_| Instant::now())).unwrap();
    let finished = sink.job_phase(job, |p| matches!(p, JobPhase::Finished { .. }));
    assert!(
        got.value > finished,
        "the query started before the write finished"
    );
    assert!(rt.block_on(write).unwrap().is_ok());
    rt.block_on(handle.shutdown());
}

#[test]
fn query_after_remove_errors() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(3);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    fresh(&sink, id);

    // A query parked behind a running write when the actor stops.
    let (args, opts) = slow_commit();
    let (job, _write) = handle.run_git(args, opts);
    sink.job_phase(job, |p| *p == JobPhase::Started);
    let parked = rt.spawn({
        let handle = handle.clone();
        async move { handle.query(|_| ()).await }
    });
    std::thread::sleep(Duration::from_millis(100));
    rt.block_on(handle.shutdown());
    assert!(matches!(
        rt.block_on(parked).unwrap(),
        Err(RunError::RepoRemoved)
    ));

    // A query sent after the actor stopped.
    let late = rt.block_on(handle.query(|_| ()));
    assert!(matches!(late, Err(RunError::RepoRemoved)));
}

#[test]
fn queries_run_in_parallel() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(4);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    fresh(&sink, id);

    // Each query waits for the other: serialized queries would time out.
    let barrier = Arc::new(Barrier::new(2));
    let query = |b: Arc<Barrier>| {
        let handle = handle.clone();
        async move { handle.query(move |_| b.wait()).await }
    };
    let both = rt.block_on(async {
        let (a, b) = (query(barrier.clone()), query(barrier.clone()));
        tokio::time::timeout(WAIT, async { tokio::join!(a, b) }).await
    });
    let (a, b) = both.expect("queries ran one after the other");
    assert!(a.is_ok() && b.is_ok());
    rt.block_on(handle.shutdown());
}

/// A scan that takes 1.5 s.
fn slow_scan(env: &ProcEnv, root: &Path, base: Option<&str>) -> Result<RepoData, ScanError> {
    std::thread::sleep(Duration::from_millis(1500));
    scan_repo(env, root, base)
}

#[test]
fn query_does_not_wait_for_scan() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(5);
    let mut ctx = ctx(data.path(), &sink);
    ctx.scan_fn = slow_scan;
    let handle = spawn(&ctx, repo.path(), id);
    // The spawn-time scan is running.
    sink.wait_for(|e| matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == id && s.scanning));

    let started = Instant::now();
    let got = rt.block_on(handle.query(|_| ())).unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "the query waited for the scan"
    );
    assert!(handle.current().scanning);
    assert_eq!(got.version, 2, "the scanning snapshot's version");
    rt.block_on(handle.shutdown());
}

#[test]
fn panicking_query_keeps_actor() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(6);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    fresh(&sink, id);

    let bad = rt.block_on(handle.query(|_| -> u8 { panic!("query bug") }));
    assert!(matches!(bad, Err(RunError::QueryPanicked(_))), "{bad:?}");
    let good = rt.block_on(handle.query(|q| q.root.to_path_buf())).unwrap();
    assert_eq!(good.value, PathBuf::from(repo.path()));
    rt.block_on(handle.shutdown());
}

/// Opened by `query_on_linked_worktree_before_first_scan` once it is done.
static WORKTREE_GATE: AtomicBool = AtomicBool::new(false);

/// A scan held until [`WORKTREE_GATE`] opens (at most [`WAIT`]).
fn gated_scan(env: &ProcEnv, root: &Path, base: Option<&str>) -> Result<RepoData, ScanError> {
    let deadline = Instant::now() + WAIT;
    while !WORKTREE_GATE.load(Ordering::Acquire) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    scan_repo(env, root, base)
}

#[test]
fn query_on_linked_worktree_before_first_scan() {
    let rt = runtime();
    let _guard = rt.enter();
    let main = repo_with_commit();
    let parent = tempfile::tempdir().unwrap();
    let wt = parent.path().canonicalize().unwrap().join("wt");
    main.git(&["worktree", "add", "-q", "-b", "wt", wt.to_str().unwrap()]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(7);
    let mut ctx = ctx(data.path(), &sink);
    ctx.scan_fn = gated_scan;
    let handle = spawn(&ctx, &wt, id);
    // The first scan is held: the actor has not resolved the dirs yet.
    sink.wait_for(|e| matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == id && s.scanning));

    let got = rt
        .block_on(handle.query(|q| (q.root.to_path_buf(), q.git_dir.to_path_buf())))
        .unwrap();
    let unscanned = handle.current().data.is_none();
    WORKTREE_GATE.store(true, Ordering::Release);
    assert!(unscanned, "no scan finished before the query");
    let (root, git_dir) = got.value;
    assert_eq!(root, wt.canonicalize().unwrap());
    assert_eq!(
        git_dir,
        main.path()
            .join(".git/worktrees/wt")
            .canonicalize()
            .unwrap()
    );
    rt.block_on(handle.shutdown());
}
