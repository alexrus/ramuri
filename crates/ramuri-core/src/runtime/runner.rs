//! Serialized git write runner (spec: Write runner).
//!
//! Each repo actor keeps a FIFO [`WriteQueue`]. The head write moves through
//! [`Stage`]s: it waits for the shared write lock of its common dir (scans
//! still run), waits for a running scan to end, runs git, then lets watcher
//! events settle for one debounce window and runs exactly one post-write
//! scan before the next write is dequeued. The actor drives the stages; this
//! module owns the queue, the lock registry and the child process.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use nix::sys::signal::{killpg, Signal};
use nix::unistd::Pid;
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::{oneshot, OwnedMutexGuard};
use tokio::task::JoinHandle;

use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::runtime::events::{
    CommandEvent, CommandPhase, CoreEvent, EventSink, GitJobEvent, JobId, JobKind, JobPhase,
};

/// Options of one `run_git` call.
#[derive(Clone, Debug)]
pub struct RunOpts {
    pub kind: JobKind,
    /// The job was started automatically (e.g. auto-fetch); copied to its events.
    pub auto: bool,
    /// Written to the child's stdin, which is then closed. `None`: stdin is null.
    pub stdin: Option<Vec<u8>>,
    /// Extra environment, applied last.
    pub env: Vec<(OsString, OsString)>,
    /// Kills the job (same path as cancel) when it runs longer than this.
    pub timeout: Option<Duration>,
}

impl Default for RunOpts {
    fn default() -> Self {
        RunOpts {
            kind: JobKind::Other,
            auto: false,
            stdin: None,
            env: Vec::new(),
            timeout: None,
        }
    }
}

/// Result of a job that ran. On the wire stdout / stderr are lossy UTF-8
/// strings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GitOutput {
    /// `None` when the process was killed by a signal.
    pub exit_code: Option<i32>,
    #[serde(serialize_with = "lossy_utf8")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub stdout: Vec<u8>,
    #[serde(serialize_with = "lossy_utf8")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub stderr: Vec<u8>,
    pub cancelled: bool,
    pub timed_out: bool,
}

fn lossy_utf8<S: serde::Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&String::from_utf8_lossy(bytes))
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// The repo's actor stopped before the job ran (or while it was queued).
    #[error("the repository was removed")]
    RepoRemoved,
    #[error("cannot start git: {0}")]
    Spawn(#[source] io::Error),
    /// git started but exited non-zero; the text is its stderr.
    #[error("git failed: {0}")]
    GitFailed(String),
    /// A query closure panicked; the message is the panic payload. The
    /// actor keeps running.
    #[error("query panicked: {0}")]
    QueryPanicked(String),
    /// The write was refused before it ran; the text is shown as-is.
    #[error("{0}")]
    Refused(String),
    /// A local (non-git) write failed, e.g. moving a file to the Trash.
    #[error("file operation failed: {0}")]
    Local(#[source] io::Error),
}

/// Job ids are unique across all repos within a run.
static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_job_id() -> JobId {
    JobId(NEXT_JOB.fetch_add(1, Ordering::Relaxed))
}

/// Write locks keyed by canonical common dir: linked worktrees of one
/// repository share refs, so their writes share one lock.
#[derive(Debug, Default)]
pub struct WriteLocks {
    locks: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

impl WriteLocks {
    pub fn lock_for(&self, common_dir: &Path) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(|p| p.into_inner());
        // Drop locks nobody holds or waits for, so the map tracks live writes only.
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        locks.entry(common_dir.to_path_buf()).or_default().clone()
    }
}

/// The write-lock key of the repo at `root`: its canonical common dir, or
/// the canonical root when the repo cannot be opened. Blocking (gix).
fn lock_key(root: &Path) -> PathBuf {
    gix::open(root)
        .ok()
        .and_then(|repo| repo.common_dir().canonicalize().ok())
        .or_else(|| root.canonicalize().ok())
        .unwrap_or_else(|| root.to_path_buf())
}

/// A local (non-git) write: gets the work-tree root, runs on the blocking pool.
pub(crate) type LocalFn = Box<dyn FnOnce(&Path) -> io::Result<()> + Send>;

/// A local job that also runs git: gets a [`LocalGit`] and returns git's output.
pub(crate) type LocalGitFn = Box<dyn FnOnce(&LocalGit) -> io::Result<GitOutput> + Send>;

/// Blocking git access for a [`WriteWork::LocalGit`] job: runs git in the
/// repo root with the same environment as the runner's own git jobs.
pub struct LocalGit<'a> {
    root: &'a Path,
    env: &'a ProcEnv,
}

impl LocalGit<'_> {
    /// The work-tree root.
    pub fn root(&self) -> &Path {
        self.root
    }

    /// Runs `git <args>` and waits. `opts.kind` and `opts.timeout` are
    /// ignored; a non-zero exit is `Ok` with that exit code.
    pub fn git(&self, args: Vec<OsString>, opts: &RunOpts) -> io::Result<GitOutput> {
        let mut cmd = git_command(self.env, self.root, &args, opts);
        let mut child = cmd.spawn()?;
        let writer = match (&opts.stdin, child.stdin.take()) {
            (Some(data), Some(mut stdin)) => {
                no_sigpipe(&stdin);
                let data = data.clone();
                // A thread, so a child that fills its pipes cannot deadlock us.
                Some(std::thread::spawn(move || {
                    use std::io::Write;
                    // EPIPE: git exited without reading it all; its exit code tells.
                    let _ = stdin.write_all(&data);
                }))
            }
            _ => None,
        };
        let out = child.wait_with_output()?;
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        Ok(GitOutput {
            exit_code: out.status.code(),
            stdout: out.stdout,
            stderr: out.stderr,
            cancelled: false,
            timed_out: false,
        })
    }
}

/// What a queued write runs.
pub(crate) enum WriteWork {
    /// `git <args>`.
    Git(Vec<OsString>),
    /// A local job: no `GitJob` events, cancel is a no-op.
    Local(LocalFn),
    /// A local job that runs git itself: no `GitJob` events, cancel is a no-op.
    LocalGit(LocalGitFn),
}

impl std::fmt::Debug for WriteWork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteWork::Git(args) => f.debug_tuple("Git").field(args).finish(),
            WriteWork::Local(_) => f.write_str("Local"),
            WriteWork::LocalGit(_) => f.write_str("LocalGit"),
        }
    }
}

/// One queued `run_git` / `run_local` call.
#[derive(Debug)]
pub(crate) struct WriteRequest {
    pub id: JobId,
    pub work: WriteWork,
    pub opts: RunOpts,
    pub reply: oneshot::Sender<Result<GitOutput, RunError>>,
    /// Counts the request in [`RepoHandle::write_busy`](super::actor::RepoHandle::write_busy)
    /// until it is answered (or dropped).
    pub busy: BusyGuard,
}

/// One unit of a repo's write-busy counter; releases it on drop.
#[derive(Debug)]
pub(crate) struct BusyGuard(Arc<AtomicUsize>);

impl BusyGuard {
    pub fn new(counter: &Arc<AtomicUsize>) -> BusyGuard {
        counter.fetch_add(1, Ordering::SeqCst);
        BusyGuard(counter.clone())
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

type LockFuture = Pin<Box<dyn Future<Output = OwnedMutexGuard<()>> + Send>>;

/// The dequeued head write. Until git spawns it counts as queued: a cancel
/// for it is a no-op.
struct Head {
    req: WriteRequest,
}

/// Where the head write is.
enum Stage {
    Idle,
    /// Waiting for the shared write lock. The repo's scans run normally.
    Locking(Head, LockFuture),
    /// Lock held; waiting for the repo's running scan to end.
    Ready(Head, OwnedMutexGuard<()>),
    /// Git runs. Scans only mark the repo dirty (the post-write scan covers them).
    Running {
        id: JobId,
        /// Set once git spawned (just before `Started`); cancel acts only then.
        spawned: Arc<AtomicBool>,
        cancel_tx: Option<oneshot::Sender<()>>,
        task: JoinHandle<()>,
    },
    /// Write done; watcher events settle for one debounce window.
    Settling,
    /// The post-write scan runs. The next write waits for it.
    Scanning,
}

pub(crate) enum WriteEvent {
    Locked(OwnedMutexGuard<()>),
    Done,
}

pub(crate) struct WriteQueue {
    queue: VecDeque<WriteRequest>,
    stage: Stage,
}

/// What a write task needs from the actor.
pub(crate) struct JobCtx {
    pub env: ProcEnv,
    pub sink: Arc<dyn EventSink>,
    pub repo_id: RepoId,
    pub root: PathBuf,
    pub grace: Duration,
}

impl WriteQueue {
    pub fn new() -> Self {
        WriteQueue {
            queue: VecDeque::new(),
            stage: Stage::Idle,
        }
    }

    pub fn push(&mut self, req: WriteRequest) {
        self.queue.push_back(req);
    }

    /// No scan may start: the write holds the lock or runs, or its events
    /// are settling before the post-write scan.
    pub fn blocks_scans(&self) -> bool {
        matches!(
            self.stage,
            Stage::Ready(..) | Stage::Running { .. } | Stage::Settling
        )
    }

    /// Watcher events and requests are dropped: the post-write scan reads
    /// everything they would. While settling they still extend the window.
    pub fn absorbs_events(&self) -> bool {
        matches!(self.stage, Stage::Ready(..) | Stage::Running { .. })
    }

    pub fn is_settling(&self) -> bool {
        matches!(self.stage, Stage::Settling)
    }

    /// The head write's git task runs (from spawn to `Finished`): queries
    /// wait for it.
    pub fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Running { .. })
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.stage, Stage::Ready(..))
    }

    /// The settle window ended; the post-write scan starts now.
    pub fn post_scan_started(&mut self) {
        debug_assert!(self.is_settling());
        self.stage = Stage::Scanning;
    }

    /// A scan finished. Ends the post-write stage if this was its scan.
    pub fn scan_finished(&mut self) {
        if matches!(self.stage, Stage::Scanning) {
            self.stage = Stage::Idle;
        }
    }

    /// Dequeues the next write when the head slot is free. It starts
    /// waiting for its lock (resolved off the loop: other worktrees may hold it).
    pub fn pump(&mut self, locks: &Arc<WriteLocks>, root: &Path) {
        if !matches!(self.stage, Stage::Idle) {
            return;
        }
        let Some(req) = self.queue.pop_front() else {
            return;
        };
        let locks = locks.clone();
        let root = root.to_path_buf();
        let fut = Box::pin(async move {
            let key = tokio::task::spawn_blocking({
                let root = root.clone();
                move || lock_key(&root)
            })
            .await
            .unwrap_or(root);
            locks.lock_for(&key).lock_owned().await
        });
        self.stage = Stage::Locking(Head { req }, fut);
    }

    /// Holds the lock until the running scan ends ([`Self::start`] then).
    pub fn hold(&mut self, guard: OwnedMutexGuard<()>) {
        if let Stage::Locking(head, _) = std::mem::replace(&mut self.stage, Stage::Idle) {
            self.stage = Stage::Ready(head, guard);
        }
    }

    /// Spawns the head write: from `Ready`, or from `Locking` with `guard`.
    pub fn start(&mut self, ctx: JobCtx, guard: Option<OwnedMutexGuard<()>>) {
        let (head, guard) = match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Ready(head, guard) => (head, guard),
            Stage::Locking(head, _) => match guard {
                Some(guard) => (head, guard),
                None => unreachable!("start from Locking needs the lock guard"),
            },
            other => {
                self.stage = other;
                return;
            }
        };
        let id = head.req.id;
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let spawned = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn(run_job(ctx, head.req, cancel_rx, spawned.clone(), guard));
        self.stage = Stage::Running {
            id,
            spawned,
            cancel_tx: Some(cancel_tx),
            task,
        };
    }

    /// The write task ended: start the settle window.
    pub fn write_done(&mut self) {
        self.stage = Stage::Settling;
    }

    /// Cancels `job` if it is the running job (git spawned, `Started`
    /// emitted). Queued jobs (including a head still waiting for its lock or
    /// for a scan), local jobs and unknown ids are a no-op.
    pub fn cancel(&mut self, job: JobId) {
        if let Stage::Running {
            id,
            spawned,
            cancel_tx,
            ..
        } = &mut self.stage
        {
            if *id == job && spawned.load(Ordering::Acquire) {
                if let Some(tx) = cancel_tx.take() {
                    let _ = tx.send(());
                }
            }
        }
    }

    /// Resolves when the head advances. Never resolves in other stages.
    pub async fn advance(&mut self) -> WriteEvent {
        match &mut self.stage {
            Stage::Locking(_, fut) => WriteEvent::Locked(fut.await),
            Stage::Running { task, .. } => {
                // A panicked task already dropped its reply: the caller sees
                // `RepoRemoved`. The queue moves on either way.
                let _ = task.await;
                WriteEvent::Done
            }
            _ => std::future::pending().await,
        }
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.stage, Stage::Locking(..) | Stage::Running { .. })
    }

    /// Actor shutdown: kills the running job through the kill path and
    /// waits for it; every other write resolves with `RepoRemoved`.
    pub async fn shutdown(&mut self) {
        match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Running {
                cancel_tx, task, ..
            } => {
                if let Some(tx) = cancel_tx {
                    let _ = tx.send(());
                }
                let _ = task.await;
            }
            Stage::Locking(head, _) | Stage::Ready(head, _) => {
                let _ = head.req.reply.send(Err(RunError::RepoRemoved));
            }
            Stage::Idle | Stage::Settling | Stage::Scanning => {}
        }
        for req in self.queue.drain(..) {
            let _ = req.reply.send(Err(RunError::RepoRemoved));
        }
    }
}

/// Runs one job and replies. The write lock is held until git ends.
async fn run_job(
    ctx: JobCtx,
    req: WriteRequest,
    cancel: oneshot::Receiver<()>,
    spawned: Arc<AtomicBool>,
    guard: OwnedMutexGuard<()>,
) {
    let WriteRequest {
        id,
        work,
        opts,
        reply,
        busy,
    } = req;
    let result = match work {
        WriteWork::Git(args) => execute(&ctx, id, args, opts, cancel, &spawned).await,
        // Never marked spawned, so cancel stays a no-op for it.
        WriteWork::Local(f) => run_local_fn(&ctx.root, f).await,
        WriteWork::LocalGit(f) => run_local_git_fn(&ctx.root, &ctx.env, f).await,
    };
    drop(guard);
    // Released before the reply, so a caller woken by it sees the counter down.
    drop(busy);
    let _ = reply.send(result);
}

/// Git environment the runner sets on every git it starts (never on the app
/// process); terminals drop these pairs from the shell's environment.
pub const APP_GIT_ENV: &[(&str, &str)] = &[("GIT_TERMINAL_PROMPT", "0"), ("LC_MESSAGES", "C")];

/// The git command every runner job starts from: PATH, `APP_GIT_ENV`, the
/// repo-redirecting variables cleared, `opts.env` last, stdin and stdout/stderr
/// piped, cwd = `root`, git in a new session. Shared by `execute` and
/// [`LocalGit::git`].
fn git_command(
    env: &ProcEnv,
    root: &Path,
    args: &[OsString],
    opts: &RunOpts,
) -> std::process::Command {
    let mut cmd = std::process::Command::new(&env.git);
    cmd.args(args)
        .current_dir(root)
        .env("PATH", &env.path)
        .envs(APP_GIT_ENV.iter().copied())
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .envs(opts.env.iter().map(|(k, v)| (k, v)))
        .stdin(if opts.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Git leads a new session (so also its own process group, pgid == pid):
    // with no controlling terminal a child such as ssh or a filter cannot
    // open `/dev/tty` and stop on SIGTTIN when the app runs from a terminal.
    // SAFETY: `setsid` is async-signal-safe and touches no parent state.
    unsafe {
        cmd.pre_exec(|| {
            nix::unistd::setsid().map_err(std::io::Error::from)?;
            Ok(())
        });
    }
    cmd
}

async fn execute(
    ctx: &JobCtx,
    id: JobId,
    args: Vec<OsString>,
    opts: RunOpts,
    mut cancel: oneshot::Receiver<()>,
    spawned: &AtomicBool,
) -> Result<GitOutput, RunError> {
    // `git_command` makes git lead a new session (pgid == pid), so cancel
    // can signal git and its children with `killpg`.
    let mut cmd = Command::from(git_command(&ctx.env, &ctx.root, &args, &opts));
    cmd.kill_on_drop(true);
    // User commands only: auto jobs (auto-fetch) stay off the status bar.
    let emit_command = {
        let sink = ctx.sink.clone();
        let repo_id = ctx.repo_id;
        let args: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let auto = opts.auto;
        move |phase: CommandPhase| {
            if !auto {
                sink.emit(CoreEvent::Command(CommandEvent {
                    id,
                    repo_id,
                    program: "git".to_owned(),
                    args: args.clone(),
                    phase,
                }))
            }
        }
    };
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            // The user still sees the command fail on the status bar.
            emit_command(CommandPhase::Started);
            emit_command(CommandPhase::Finished { ok: false });
            return Err(RunError::Spawn(e));
        }
    };
    let pgid = child.id();

    let emit = {
        let sink = ctx.sink.clone();
        let (repo_id, kind, auto) = (ctx.repo_id, opts.kind, opts.auto);
        move |phase: JobPhase| {
            sink.emit(CoreEvent::GitJob(GitJobEvent {
                job_id: id,
                repo_id,
                kind,
                auto,
                phase,
            }))
        }
    };
    spawned.store(true, Ordering::Release);
    emit(JobPhase::Started);
    emit_command(CommandPhase::Started);

    if let (Some(data), Some(mut stdin)) = (opts.stdin, child.stdin.take()) {
        no_sigpipe(&stdin);
        tokio::spawn(async move {
            // EPIPE: the child exited or closed stdin without reading it all.
            // Not an error for the job; its exit code tells the outcome.
            let _ = stdin.write_all(&data).await;
        });
    }
    let stdout_buf = Arc::new(Mutex::new(Vec::new()));
    let stderr_buf = Arc::new(Mutex::new(Vec::new()));
    let stdout = child
        .stdout
        .take()
        .map(|out| tokio::spawn(read_all(out, stdout_buf.clone(), |_| {})));
    let stderr = child.stderr.take().map(|err| {
        let emit = emit.clone();
        let mut lines = LineSplitter::default();
        tokio::spawn(read_all(err, stderr_buf.clone(), move |chunk| {
            for line in lines.push(chunk) {
                emit(JobPhase::Progress { line });
            }
        }))
    });

    let timeout = async {
        match opts.timeout {
            Some(limit) => tokio::time::sleep(limit).await,
            None => std::future::pending().await,
        }
    };
    let (mut cancelled, mut timed_out) = (false, false);
    let status = tokio::select! {
        status = child.wait() => status,
        _ = &mut cancel => {
            cancelled = true;
            kill_group(&mut child, pgid, ctx.grace).await
        }
        () = timeout => {
            timed_out = true;
            kill_group(&mut child, pgid, ctx.grace).await
        }
    };

    // Git wrote everything before it exited; only a stray child that left
    // the group could keep a pipe open, so the drain is bounded.
    for reader in [stdout, stderr].into_iter().flatten() {
        let abort = reader.abort_handle();
        if tokio::time::timeout(ctx.grace, reader).await.is_err() {
            abort.abort();
        }
    }
    let exit_code = status.ok().and_then(|s| s.code());
    emit(JobPhase::Finished {
        exit_code,
        cancelled,
    });
    emit_command(CommandPhase::Finished {
        ok: exit_code == Some(0) && !cancelled && !timed_out,
    });
    let stdout = std::mem::take(&mut *lock(&stdout_buf));
    let stderr = std::mem::take(&mut *lock(&stderr_buf));
    Ok(GitOutput {
        exit_code,
        stdout,
        stderr,
        cancelled,
        timed_out,
    })
}

/// Runs a local job on the blocking pool. Success looks like a git exit 0.
async fn run_local_fn(root: &Path, f: LocalFn) -> Result<GitOutput, RunError> {
    let root = root.to_path_buf();
    match tokio::task::spawn_blocking(move || f(&root)).await {
        Ok(Ok(())) => Ok(GitOutput {
            exit_code: Some(0),
            ..GitOutput::default()
        }),
        Ok(Err(e)) => Err(RunError::Local(e)),
        Err(join) => Err(RunError::Local(io::Error::other(format!(
            "local job failed: {join}"
        )))),
    }
}

/// Runs a local git job on the blocking pool.
async fn run_local_git_fn(
    root: &Path,
    env: &ProcEnv,
    f: LocalGitFn,
) -> Result<GitOutput, RunError> {
    let (root, env) = (root.to_path_buf(), env.clone());
    match tokio::task::spawn_blocking(move || {
        f(&LocalGit {
            root: &root,
            env: &env,
        })
    })
    .await
    {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(RunError::Local(e)),
        Err(join) => Err(RunError::Local(io::Error::other(format!(
            "local job failed: {join}"
        )))),
    }
}

/// Writes to `pipe` fail with EPIPE instead of raising SIGPIPE, whose
/// default action would kill an embedding host that does not ignore it.
#[cfg(target_vendor = "apple")]
pub(crate) fn no_sigpipe(pipe: &impl AsRawFd) {
    // nix has no `FcntlArg` for this flag; its libc re-export does.
    // SAFETY: plain fcntl on a pipe fd this process owns; no memory is passed.
    unsafe {
        nix::libc::fcntl(pipe.as_raw_fd(), nix::libc::F_SETNOSIGPIPE, 1);
    }
}

#[cfg(not(target_vendor = "apple"))]
pub(crate) fn no_sigpipe(_pipe: &impl AsRawFd) {}

/// The shared kill path of cancel and timeout: SIGTERM to the group (git
/// removes its lock files), then SIGKILL after `grace`.
pub(crate) async fn kill_group(
    child: &mut Child,
    pgid: Option<u32>,
    grace: Duration,
) -> io::Result<ExitStatus> {
    signal_group(pgid, Signal::SIGTERM);
    match tokio::time::timeout(grace, child.wait()).await {
        Ok(status) => status,
        Err(_) => {
            signal_group(pgid, Signal::SIGKILL);
            child.wait().await
        }
    }
}

fn signal_group(pgid: Option<u32>, signal: Signal) {
    let Some(pgid) = pgid.and_then(|p| i32::try_from(p).ok()) else {
        return;
    };
    // The group may already be gone.
    let _ = killpg(Pid::from_raw(pgid), signal);
}

/// Reads `pipe` to the end into `buf`, handing each chunk to `on_chunk`.
async fn read_all(
    mut pipe: impl AsyncRead + Unpin,
    buf: Arc<Mutex<Vec<u8>>>,
    mut on_chunk: impl FnMut(&[u8]),
) {
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                lock(&buf).extend_from_slice(&chunk[..n]);
                on_chunk(&chunk[..n]);
            }
        }
    }
    on_chunk(&[]);
}

/// Splits stderr into progress lines on `\n` and `\r` (git redraws progress
/// with `\r`). An empty chunk marks the end and flushes the last line.
#[derive(Default)]
struct LineSplitter {
    line: Vec<u8>,
}

impl LineSplitter {
    fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &b in chunk {
            if b == b'\n' || b == b'\r' {
                self.take(&mut lines);
            } else {
                self.line.push(b);
            }
        }
        if chunk.is_empty() {
            self.take(&mut lines);
        }
        lines
    }

    fn take(&mut self, lines: &mut Vec<String>) {
        if !self.line.is_empty() {
            lines.push(String::from_utf8_lossy(&self.line).into_owned());
            self.line.clear();
        }
    }
}

fn lock(buf: &Mutex<Vec<u8>>) -> MutexGuard<'_, Vec<u8>> {
    buf.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_newline_and_carriage_return() {
        let mut s = LineSplitter::default();
        assert_eq!(s.push(b"a: 10%\ra: 50%"), vec!["a: 10%"]);
        assert_eq!(
            s.push(b"\ra: 100%, done.\n\nb"),
            vec!["a: 50%", "a: 100%, done."]
        );
        assert_eq!(s.push(b""), vec!["b"]);
        assert!(s.push(b"").is_empty());
    }

    #[test]
    fn job_ids_are_unique() {
        let (a, b) = (next_job_id(), next_job_id());
        assert_ne!(a, b);
    }

    #[test]
    fn worktrees_share_a_lock_key() {
        let locks = WriteLocks::default();
        let a = locks.lock_for(Path::new("/r/.git"));
        let b = locks.lock_for(Path::new("/r/.git"));
        let c = locks.lock_for(Path::new("/s/.git"));
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, &c));
    }
}
