//! Write runner: serialized git writes per repo (and per shared common dir),
//! job events, post-write scan, cancel and timeout (spec: Write runner).

mod support;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ramuri_core::runtime::actor::{ActorCtx, RepoHandle};
use ramuri_core::runtime::{
    CommandEvent, CommandPhase, CoreEvent, EventSink, GitOutput, JobId, JobKind, JobPhase, RunOpts,
    ScanLimiter,
};
use ramuri_core::{resolve_login_env, RepoId, RepoInfo};
use support::TestRepo;
use tokio::runtime::Runtime;

/// Upper bound for any single wait in these tests.
const WAIT: Duration = Duration::from_secs(10);
/// Lets the watcher start and stray startup events settle.
const SETTLE: Duration = Duration::from_millis(500);
/// Window after a write in which every scan it causes must have started.
const AFTER_WRITE: Duration = Duration::from_millis(1500);

/// Records every event with the time it arrived.
#[derive(Default)]
struct TimedSink {
    events: Mutex<Vec<(Instant, CoreEvent)>>,
    changed: Condvar,
}

impl TimedSink {
    fn events(&self) -> Vec<(Instant, CoreEvent)> {
        self.events.lock().unwrap().clone()
    }

    /// Waits until some event matches `pred`; returns its index.
    fn wait_for(&self, pred: impl Fn(&CoreEvent) -> bool) -> usize {
        let deadline = Instant::now() + WAIT;
        let mut events = self.events.lock().unwrap();
        loop {
            if let Some(i) = events.iter().position(|(_, e)| pred(e)) {
                return i;
            }
            let now = Instant::now();
            assert!(now < deadline, "timed out waiting; got {events:#?}");
            events = self.changed.wait_timeout(events, deadline - now).unwrap().0;
        }
    }

    /// `(time, phase, kind)` of every event of `job`, oldest first.
    fn job(&self, job: JobId) -> Vec<(Instant, JobPhase, JobKind)> {
        self.events()
            .into_iter()
            .filter_map(|(t, e)| match e {
                CoreEvent::GitJob(j) if j.job_id == job => Some((t, j.phase, j.kind)),
                _ => None,
            })
            .collect()
    }

    fn started_at(&self, job: JobId) -> Instant {
        self.job(job)
            .into_iter()
            .find(|(_, p, _)| *p == JobPhase::Started)
            .expect("job started")
            .0
    }

    fn finished_at(&self, job: JobId) -> Instant {
        self.job(job)
            .into_iter()
            .find(|(_, p, _)| matches!(p, JobPhase::Finished { .. }))
            .expect("job finished")
            .0
    }

    /// Every `Command` event of `job`, oldest first.
    fn commands(&self, job: JobId) -> Vec<CommandEvent> {
        self.events()
            .into_iter()
            .filter_map(|(_, e)| match e {
                CoreEvent::Command(c) if c.id == job => Some(c),
                _ => None,
            })
            .collect()
    }

    /// Index of the job's event with the given phase predicate.
    fn index_of(&self, job: JobId, pred: impl Fn(&JobPhase) -> bool) -> usize {
        self.events()
            .iter()
            .position(
                |(_, e)| matches!(e, CoreEvent::GitJob(j) if j.job_id == job && pred(&j.phase)),
            )
            .expect("job event present")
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

fn info(id: RepoId, root: &Path) -> RepoInfo {
    RepoInfo {
        id,
        root: root.to_path_buf(),
        name: root.file_name().unwrap().to_string_lossy().into_owned(),
        identity: None,
        parent: None,
    }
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
    RepoHandle::spawn(ctx.clone(), info(id, root), Default::default())
}

/// Waits for the spawn-time scan to finish, then lets the watcher settle.
fn settled(sink: &TimedSink, id: RepoId) {
    sink.wait_for(|e| {
        matches!(e, CoreEvent::RepoSnapshot(s)
            if s.repo_id == id && s.status == ramuri_core::SnapshotStatus::Fresh && !s.scanning)
    });
    std::thread::sleep(SETTLE);
}

fn args(a: &[&str]) -> Vec<OsString> {
    a.iter().map(OsString::from).collect()
}

/// Hermetic env for test writes: no global or system git config.
fn iso_env() -> Vec<(OsString, OsString)> {
    vec![
        ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
    ]
}

fn opts() -> RunOpts {
    RunOpts {
        env: iso_env(),
        ..RunOpts::default()
    }
}

/// An empty commit whose editor sleeps 0.3 s: a write that takes a while.
fn slow_commit() -> (Vec<OsString>, RunOpts) {
    let mut o = opts();
    o.env
        .push(("GIT_EDITOR".into(), "sh -c 'sleep 0.3'".into()));
    (
        args(&[
            "-c",
            "core.editor=true",
            "commit",
            "-q",
            "--allow-empty",
            "--allow-empty-message",
        ]),
        o,
    )
}

fn repo_with_commit() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("first");
    repo
}

fn ok(out: &GitOutput) {
    assert_eq!(
        out.exit_code,
        Some(0),
        "git failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Snapshot events of `id` that start a scan, as event indices.
fn scan_starts(sink: &TimedSink, id: RepoId) -> Vec<usize> {
    sink.events()
        .iter()
        .enumerate()
        .filter(
            |(_, (_, e))| matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == id && s.scanning),
        )
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn runs_and_captures() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let head = repo.git(&["rev-parse", "HEAD"]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(1));

    let (_, fut) = handle.run_git(args(&["rev-parse", "HEAD"]), opts());
    let out = rt.block_on(fut).unwrap();
    ok(&out);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), head);
    assert!(!out.cancelled && !out.timed_out);
    rt.block_on(handle.shutdown());
}

#[test]
fn events_started_progress_finished() {
    let rt = runtime();
    let _guard = rt.enter();
    let origin = repo_with_commit();
    let clone = TestRepo::clone_of(&origin);
    for i in 0..20 {
        origin.write(&format!("f{i}.txt"), &format!("{i}\n"));
    }
    origin.commit("more");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), clone.path(), RepoId(2));

    let mut o = opts();
    o.kind = JobKind::Fetch;
    let (job, fut) = handle.run_git(args(&["fetch", "--progress", "origin"]), o);
    let out = rt.block_on(fut).unwrap();
    ok(&out);

    let events = sink.job(job);
    assert!(events.iter().all(|(_, _, k)| *k == JobKind::Fetch));
    assert_eq!(events.first().unwrap().1, JobPhase::Started);
    assert_eq!(
        events.last().unwrap().1,
        JobPhase::Finished {
            exit_code: Some(0),
            cancelled: false
        }
    );
    let progress = events
        .iter()
        .filter(|(_, p, _)| matches!(p, JobPhase::Progress { .. }))
        .count();
    assert!(progress > 0, "no progress lines: {events:#?}");
    assert_eq!(progress + 2, events.len());
    assert!(!out.stderr.is_empty());
    rt.block_on(handle.shutdown());
}

#[test]
fn serialized_per_repo() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(3));

    let (a1, o1) = slow_commit();
    let (a2, o2) = slow_commit();
    let (j1, f1) = handle.run_git(a1, o1);
    let (j2, f2) = handle.run_git(a2, o2);
    assert_ne!(j1, j2);
    let (r1, r2) = rt.block_on(async { tokio::join!(f1, f2) });
    ok(&r1.unwrap());
    ok(&r2.unwrap());

    assert!(
        sink.finished_at(j1) <= sink.started_at(j2),
        "writes on one repo overlapped"
    );
    rt.block_on(handle.shutdown());
}

#[test]
fn parallel_across_repos() {
    let rt = runtime();
    let _guard = rt.enter();
    let r1 = repo_with_commit();
    let r2 = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let ctx = ctx(data.path(), &sink);
    let h1 = spawn(&ctx, r1.path(), RepoId(4));
    let h2 = spawn(&ctx, r2.path(), RepoId(5));

    let (a1, o1) = slow_commit();
    let (a2, o2) = slow_commit();
    let (j1, f1) = h1.run_git(a1, o1);
    let (j2, f2) = h2.run_git(a2, o2);
    let (x, y) = rt.block_on(async { tokio::join!(f1, f2) });
    ok(&x.unwrap());
    ok(&y.unwrap());

    assert!(
        sink.started_at(j2) < sink.finished_at(j1) && sink.started_at(j1) < sink.finished_at(j2),
        "writes on different repos did not overlap"
    );
    rt.block_on(h1.shutdown());
    rt.block_on(h2.shutdown());
}

#[test]
fn linked_worktrees_share_lock() {
    let rt = runtime();
    let _guard = rt.enter();
    let main = repo_with_commit();
    let wt_parent = tempfile::tempdir().unwrap();
    let wt = wt_parent.path().canonicalize().unwrap().join("wt");
    main.git(&["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let ctx = ctx(data.path(), &sink);
    let h1 = spawn(&ctx, main.path(), RepoId(6));
    let h2 = spawn(&ctx, &wt, RepoId(7));

    let (a1, o1) = slow_commit();
    let (a2, o2) = slow_commit();
    let (j1, f1) = h1.run_git(a1, o1);
    let (j2, f2) = h2.run_git(a2, o2);
    let (x, y) = rt.block_on(async { tokio::join!(f1, f2) });
    ok(&x.unwrap());
    ok(&y.unwrap());

    let (s1, e1, s2, e2) = (
        sink.started_at(j1),
        sink.finished_at(j1),
        sink.started_at(j2),
        sink.finished_at(j2),
    );
    assert!(e1 <= s2 || e2 <= s1, "worktree writes overlapped");
    rt.block_on(h1.shutdown());
    rt.block_on(h2.shutdown());
}

#[test]
fn no_scan_during_write_and_one_after() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    repo.git(&["checkout", "-q", "-b", "many"]);
    for i in 0..200 {
        repo.write(&format!("d{}/f{i}.txt", i % 10), &format!("{i}\n"));
    }
    repo.commit("200 files");
    repo.git(&["checkout", "-q", "main"]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(8);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    settled(&sink, id);

    let (job, fut) = handle.run_git(args(&["checkout", "-q", "many"]), opts());
    ok(&rt.block_on(fut).unwrap());
    std::thread::sleep(AFTER_WRITE);

    let started = sink.index_of(job, |p| *p == JobPhase::Started);
    let finished = sink.index_of(job, |p| matches!(p, JobPhase::Finished { .. }));
    let starts = scan_starts(&sink, id);
    let during = starts
        .iter()
        .filter(|&&i| i > started && i < finished)
        .count();
    let after = starts.iter().filter(|&&i| i > finished).count();
    assert_eq!(during, 0, "a scan started during the write");
    assert_eq!(after, 1, "expected exactly one scan after the write");
    rt.block_on(handle.shutdown());
}

#[test]
fn post_write_scan_before_next_write() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(9);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    settled(&sink, id);

    let commit = args(&["commit", "-q", "--allow-empty", "-m", "x"]);
    let (j1, f1) = handle.run_git(commit.clone(), opts());
    let (j2, f2) = handle.run_git(commit, opts());
    let (r1, r2) = rt.block_on(async { tokio::join!(f1, f2) });
    ok(&r1.unwrap());
    ok(&r2.unwrap());

    let fin1 = sink.index_of(j1, |p| matches!(p, JobPhase::Finished { .. }));
    let start2 = sink.index_of(j2, |p| *p == JobPhase::Started);
    let events = sink.events();
    let between = &events[fin1..start2];
    let scan_started = between
        .iter()
        .any(|(_, e)| matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == id && s.scanning));
    let scan_done = between.iter().any(|(_, e)| {
        matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == id && !s.scanning
            && s.status == ramuri_core::SnapshotStatus::Fresh)
    });
    assert!(
        scan_started && scan_done,
        "post-write scan did not run between the writes"
    );
    rt.block_on(handle.shutdown());
}

#[test]
fn cancel_running_fetch() {
    let rt = runtime();
    let _guard = rt.enter();
    let origin = repo_with_commit();
    let clone = TestRepo::clone_of(&origin);
    origin.write("b.txt", "b\n");
    origin.commit("second");
    let scripts = tempfile::tempdir().unwrap();
    let slow = scripts.path().join("slow-upload-pack");
    fs::write(&slow, "#!/bin/sh\nsleep 30\nexec git-upload-pack \"$@\"\n").unwrap();
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o755)).unwrap();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), clone.path(), RepoId(10));

    let mut o = opts();
    o.kind = JobKind::Fetch;
    let upload_pack = format!("--upload-pack={}", slow.display());
    let (fetch, fetch_fut) = handle.run_git(args(&["fetch", &upload_pack, "origin"]), o);
    let (next, next_fut) = handle.run_git(args(&["rev-parse", "HEAD"]), opts());
    sink.wait_for(
        |e| matches!(e, CoreEvent::GitJob(j) if j.job_id == fetch && j.phase == JobPhase::Started),
    );
    std::thread::sleep(Duration::from_millis(300));
    // A queued job is not affected by cancel.
    handle.cancel(next);
    let t0 = Instant::now();
    handle.cancel(fetch);

    let (fetched, after) = rt.block_on(async { tokio::join!(fetch_fut, next_fut) });
    let fetched = fetched.unwrap();
    assert!(fetched.cancelled);
    assert_ne!(fetched.exit_code, Some(0));
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "cancel took too long"
    );
    let after = after.unwrap();
    ok(&after);
    assert!(!after.cancelled);
    assert!(!clone.path().join(".git/index.lock").exists());
    assert!(sink.job(fetch).iter().any(|(_, p, _)| matches!(
        p,
        JobPhase::Finished {
            cancelled: true,
            ..
        }
    )));
    rt.block_on(handle.shutdown());
}

#[test]
fn credential_prompt_fails_fast() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(11));

    let t0 = Instant::now();
    let (_, fut) = handle.run_git(args(&["ls-remote", "https://127.0.0.1:9/x.git"]), opts());
    let out = rt.block_on(fut).unwrap();
    assert!(t0.elapsed() < Duration::from_secs(10));
    assert_ne!(out.exit_code, Some(0));

    // Stdin is null: `cat` ends at once with no input.
    let (_, fut) = handle.run_git(args(&["-c", "alias.in=!cat", "in"]), opts());
    let out = rt.block_on(fut).unwrap();
    ok(&out);
    assert!(out.stdout.is_empty());

    // Unless the caller passes stdin.
    let mut o = opts();
    o.stdin = Some(b"hello".to_vec());
    let (_, fut) = handle.run_git(args(&["-c", "alias.in=!cat", "in"]), o);
    let out = rt.block_on(fut).unwrap();
    ok(&out);
    assert_eq!(out.stdout, b"hello");

    // The child env never prompts and keeps stderr in English.
    let (_, fut) = handle.run_git(
        args(&[
            "-c",
            "alias.env=!echo \"$GIT_TERMINAL_PROMPT $LC_MESSAGES\"",
            "env",
        ]),
        opts(),
    );
    let out = rt.block_on(fut).unwrap();
    ok(&out);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "0 C");
    rt.block_on(handle.shutdown());
}

#[test]
fn timeout_kills() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(12));

    let mut o = opts();
    o.timeout = Some(Duration::from_millis(300));
    let t0 = Instant::now();
    let (_, fut) = handle.run_git(args(&["-c", "alias.slow=!sleep 30", "slow"]), o);
    let out = rt.block_on(fut).unwrap();
    assert!(out.timed_out);
    assert!(!out.cancelled);
    assert_ne!(out.exit_code, Some(0));
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "timeout did not kill"
    );
    rt.block_on(handle.shutdown());
}

#[test]
fn cancel_of_job_waiting_for_lock_is_noop() {
    let rt = runtime();
    let _guard = rt.enter();
    let main = repo_with_commit();
    let wt_parent = tempfile::tempdir().unwrap();
    let wt = wt_parent.path().canonicalize().unwrap().join("wt");
    main.git(&["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let ctx = ctx(data.path(), &sink);
    let h1 = spawn(&ctx, main.path(), RepoId(13));
    let h2 = spawn(&ctx, &wt, RepoId(14));

    let (a1, o1) = slow_commit();
    let (j1, f1) = h1.run_git(a1, o1);
    sink.wait_for(
        |e| matches!(e, CoreEvent::GitJob(j) if j.job_id == j1 && j.phase == JobPhase::Started),
    );
    // The worktree's write waits for the shared lock: not started yet.
    let (j2, f2) = h2.run_git(args(&["commit", "-q", "--allow-empty", "-m", "x"]), opts());
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        sink.job(j2).is_empty(),
        "the second write started too early"
    );
    h2.cancel(j2);

    let (x, y) = rt.block_on(async { tokio::join!(f1, f2) });
    ok(&x.unwrap());
    let y = y.unwrap();
    ok(&y);
    assert!(!y.cancelled, "a cancel before Started must be a no-op");
    rt.block_on(h1.shutdown());
    rt.block_on(h2.shutdown());
}

#[test]
fn unread_stdin_does_not_raise_sigpipe() {
    // Like an embedding host: SIGPIPE keeps its default action (terminate).
    // SAFETY: restores the default disposition; no handler code runs.
    unsafe {
        nix::sys::signal::signal(
            nix::sys::signal::Signal::SIGPIPE,
            nix::sys::signal::SigHandler::SigDfl,
        )
        .unwrap();
    }
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(15));

    let mut o = opts();
    // Far larger than a pipe buffer; `rev-parse` never reads it.
    o.stdin = Some(vec![b'x'; 8 << 20]);
    let (_, fut) = handle.run_git(args(&["rev-parse", "HEAD"]), o);
    ok(&rt.block_on(fut).unwrap());
    rt.block_on(handle.shutdown());
}

#[test]
fn run_local_runs_in_queue_and_scans() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let id = RepoId(30);
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), id);
    settled(&sink, id);

    let (a, o) = slow_commit();
    let (job, git) = handle.run_git(a, o);
    let ran: Arc<Mutex<Option<(Instant, std::path::PathBuf)>>> = Arc::default();
    let local = handle.run_local({
        let ran = ran.clone();
        move |root| {
            fs::write(root.join("local.txt"), "x\n")?;
            *ran.lock().unwrap() = Some((Instant::now(), root.to_path_buf()));
            Ok(())
        }
    });
    let (g, l) = rt.block_on(async { tokio::join!(git, local) });
    ok(&g.unwrap());
    l.unwrap();
    let (ran_at, root) = ran.lock().unwrap().clone().expect("local job ran");
    assert_eq!(root, repo.path());
    assert!(repo.path().join("local.txt").exists());
    assert!(
        sink.finished_at(job) <= ran_at,
        "local job ran before the queued git write ended"
    );
    std::thread::sleep(AFTER_WRITE);

    let events = sink.events();
    let git_jobs: Vec<JobId> = events
        .iter()
        .filter_map(|(_, e)| match e {
            CoreEvent::GitJob(j) => Some(j.job_id),
            _ => None,
        })
        .collect();
    assert!(
        git_jobs.iter().all(|j| *j == job),
        "the local job emitted git job events: {git_jobs:?}"
    );
    let after_local = events
        .iter()
        .filter(|(t, e)| {
            *t >= ran_at && matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == id && s.scanning)
        })
        .count();
    assert_eq!(
        after_local, 1,
        "expected exactly one scan after the local job"
    );
    rt.block_on(handle.shutdown());
}

#[test]
fn run_local_git_runs_git_in_queue_with_stdin() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(32));
    let out = rt
        .block_on(handle.run_local_git(|g| {
            g.git(
                vec!["hash-object".into(), "--stdin".into()],
                &RunOpts {
                    stdin: Some(b"x".to_vec()),
                    ..Default::default()
                },
            )
        }))
        .unwrap();
    ok(&out);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "c1b0730e0133447badcfd47fd144e254807b06e1"
    );
    let bad =
        rt.block_on(handle.run_local_git(|g| {
            g.git(vec!["rev-parse".into(), "nope".into()], &RunOpts::default())
        }))
        .unwrap();
    assert!(matches!(bad.exit_code, Some(c) if c != 0), "{bad:?}");
    rt.block_on(handle.shutdown());
}

#[test]
fn run_local_error_maps_to_local() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(31));
    let err = rt
        .block_on(handle.run_local(|_| Err(std::io::Error::other("boom"))))
        .unwrap_err();
    assert!(
        matches!(err, ramuri_core::RunError::Local(ref e) if e.to_string() == "boom"),
        "{err:?}"
    );
    rt.block_on(handle.shutdown());
}

#[test]
fn write_busy_true_while_queued() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(30));
    settled(&sink, RepoId(30));
    assert!(!handle.write_busy());

    let (a_args, a_opts) = slow_commit();
    let (a, a_done) = handle.run_git(a_args, a_opts);
    let (b_args, b_opts) = slow_commit();
    let (_, b_done) = handle.run_git(b_args, b_opts);
    sink.wait_for(
        |e| matches!(e, CoreEvent::GitJob(j) if j.job_id == a && j.phase == JobPhase::Started),
    );
    // The first runs, the second is queued behind it.
    assert!(handle.write_busy());

    ok(&rt.block_on(a_done).unwrap());
    // One write is still queued.
    assert!(handle.write_busy());
    ok(&rt.block_on(b_done).unwrap());
    assert!(!handle.write_busy());
    rt.block_on(handle.shutdown());
}

#[test]
fn command_events_for_user_job() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(1));

    let (job, fut) = handle.run_git(args(&["rev-parse", "HEAD"]), opts());
    ok(&rt.block_on(fut).unwrap());

    let cmds = sink.commands(job);
    assert_eq!(cmds.len(), 2, "{cmds:#?}");
    assert_eq!(cmds[0].phase, CommandPhase::Started);
    assert_eq!(cmds[0].program, "git");
    assert_eq!(
        cmds[0].args,
        vec!["rev-parse".to_owned(), "HEAD".to_owned()]
    );
    assert_eq!(cmds[0].repo_id, RepoId(1));
    assert_eq!(cmds[1].phase, CommandPhase::Finished { ok: true });
    rt.block_on(handle.shutdown());
}

#[test]
fn command_failed_job_not_ok() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(1));

    let (job, fut) = handle.run_git(args(&["rev-parse", "no-such-ref"]), opts());
    rt.block_on(fut).unwrap();

    let cmds = sink.commands(job);
    assert_eq!(
        cmds.last().unwrap().phase,
        CommandPhase::Finished { ok: false }
    );
    rt.block_on(handle.shutdown());
}

#[test]
fn no_command_event_for_auto_job() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let handle = spawn(&ctx(data.path(), &sink), repo.path(), RepoId(1));

    let mut o = opts();
    o.auto = true;
    let (job, fut) = handle.run_git(args(&["rev-parse", "HEAD"]), o);
    ok(&rt.block_on(fut).unwrap());

    assert!(!sink.job(job).is_empty(), "GitJob events still sent");
    assert!(sink.commands(job).is_empty());
    rt.block_on(handle.shutdown());
}

#[test]
fn spawn_error_reports_failed_command() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(TimedSink::default());
    let mut c = ctx(data.path(), &sink);
    c.env.git = data.path().join("no-such-git");
    let handle = spawn(&c, repo.path(), RepoId(1));

    let (job, fut) = handle.run_git(args(&["push"]), opts());
    assert!(rt.block_on(fut).is_err());

    let cmds = sink.commands(job);
    assert_eq!(cmds.len(), 2, "{cmds:#?}");
    assert_eq!(cmds[0].phase, CommandPhase::Started);
    assert_eq!(cmds[0].args, ["push"]);
    assert_eq!(cmds[1].phase, CommandPhase::Finished { ok: false });
    rt.block_on(handle.shutdown());
}
