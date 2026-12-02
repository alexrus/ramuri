//! Runs a generator CLI as a cancellable per-repo job, outside the write
//! queue (spec 3: Generator).
//!
//! The prompt goes to the CLI's stdin (never into a shell string), written
//! from its own task while stdout and stderr drain, so a prompt or answer
//! larger than a pipe buffer cannot deadlock. The CLI leads its own session
//! like the runner's git children: cancel and timeout signal the whole group
//! (SIGTERM, then SIGKILL after the grace period, also for a member that
//! outlives the CLI). One generation per repo; core shutdown waits for the
//! kills ([`GenRegistry::shutdown`]).

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use nix::errno::Errno;
use nix::sys::signal::{killpg, Signal};
use nix::unistd::Pid;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::env::ProcEnv;
use crate::generator::prompt::clean_output;
use crate::ids::RepoId;
use crate::runtime::events::{
    CoreEvent, EventSink, GenFailKind, GenPhase, GeneratorJobEvent, JobId,
};
use crate::runtime::runner::{kill_group, next_job_id, no_sigpipe};
use crate::settings::CommitGenerator;

/// Bytes of stderr kept for `Failed`.
const STDERR_TAIL: usize = 4 * 1024;

/// Most stdout bytes kept; more fails the job (`Exit`).
const STDOUT_CAP: usize = 1024 * 1024;

/// One generator CLI to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cli {
    pub kind: CommitGenerator,
    pub path: PathBuf,
    /// Passed as `--model` / `-m` unless blank.
    pub model: String,
}

/// The CLI's arguments; the prompt itself comes on stdin.
///
/// Claude: `-p --no-session-persistence --strict-mcp-config [--model <m>]
/// --tools ""` (`--tools` last: it takes several values). Codex: `exec
/// --sandbox read-only --skip-git-repo-check --ephemeral --color never -o
/// <out_file> [-m <m>] -`. `CommitGenerator::None` has none.
pub fn cli_args(cli: &Cli, out_file: &Path) -> Vec<OsString> {
    let model = cli.model.trim();
    let mut args: Vec<OsString> = Vec::new();
    let mut push = |a: &str| args.push(a.into());
    match cli.kind {
        CommitGenerator::None => {}
        CommitGenerator::Claude => {
            push("-p");
            push("--no-session-persistence");
            // Only the user's own settings: no project hooks or settings.
            push("--setting-sources");
            push("user");
            push("--strict-mcp-config");
            if !model.is_empty() {
                push("--model");
                push(model);
            }
            push("--tools");
            push("");
        }
        CommitGenerator::Codex => {
            for a in [
                "exec",
                "--sandbox",
                "read-only",
                "--skip-git-repo-check",
                "--ephemeral",
                "--color",
                "never",
                "-o",
            ] {
                push(a);
            }
            args.push(out_file.as_os_str().to_owned());
            if !model.is_empty() {
                args.push("-m".into());
                args.push(model.into());
            }
            args.push("-".into());
        }
    }
    args
}

/// The running generation of each repo, with the sender that cancels it.
#[derive(Debug, Default)]
pub struct GenRegistry {
    jobs: Mutex<HashMap<RepoId, (JobId, oneshot::Sender<()>)>>,
    /// The jobs' supervising tasks, awaited by [`Self::shutdown`].
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl GenRegistry {
    /// Cancels the generation with this id (SIGTERM to its group, SIGKILL
    /// after the grace period; it ends with `Failed { Cancelled }`). Its repo
    /// may start a new generation at once. Unknown id: no-op.
    pub fn cancel(&self, job: JobId) {
        let tx = {
            let mut jobs = self.lock();
            let repo = jobs
                .iter()
                .find(|(_, (id, _))| *id == job)
                .map(|(repo, _)| *repo);
            repo.and_then(|r| jobs.remove(&r)).map(|(_, tx)| tx)
        };
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
    }

    /// Cancels every running generation (core shutdown).
    pub fn cancel_all(&self) {
        let jobs: Vec<_> = self.lock().drain().collect();
        for (_, (_, tx)) in jobs {
            let _ = tx.send(());
        }
    }

    /// Core shutdown: cancels every running generation and waits, up to
    /// `wait`, for their tasks, so each CLI's group gets SIGTERM and, after
    /// the grace period, SIGKILL before the app exits. `wait` should exceed
    /// the jobs' grace period.
    pub async fn shutdown(&self, wait: Duration) {
        self.cancel_all();
        let tasks = std::mem::take(&mut *lock_tasks(&self.tasks));
        let deadline = tokio::time::Instant::now() + wait;
        for task in tasks {
            let _ = tokio::time::timeout_at(deadline, task).await;
        }
    }

    /// Keeps `task` for [`Self::shutdown`], dropping handles of ended jobs.
    fn track(&self, task: JoinHandle<()>) {
        let mut tasks = lock_tasks(&self.tasks);
        tasks.retain(|t| !t.is_finished());
        tasks.push(task);
    }

    /// Registers `job` for `repo`; false when the repo already runs one.
    fn claim(&self, repo: RepoId, job: JobId, cancel: oneshot::Sender<()>) -> bool {
        let mut jobs = self.lock();
        if jobs.contains_key(&repo) {
            return false;
        }
        jobs.insert(repo, (job, cancel));
        true
    }

    /// Frees the repo's slot if `job` still holds it (a cancel freed it already).
    fn release(&self, repo: RepoId, job: JobId) {
        let mut jobs = self.lock();
        if jobs.get(&repo).is_some_and(|(id, _)| *id == job) {
            jobs.remove(&repo);
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<RepoId, (JobId, oneshot::Sender<()>)>> {
        self.jobs.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Emits the `GeneratorJob` events of one job.
#[derive(Clone)]
struct Emitter {
    sink: Arc<dyn EventSink>,
    job_id: JobId,
    repo_id: RepoId,
}

impl Emitter {
    fn emit(&self, phase: GenPhase) {
        self.sink.emit(CoreEvent::GeneratorJob(GeneratorJobEvent {
            job_id: self.job_id,
            repo_id: self.repo_id,
            phase,
        }));
    }

    fn failed(&self, kind: GenFailKind, stderr: String) {
        self.emit(GenPhase::Failed { kind, stderr });
    }
}

/// Starts `cli` in an empty temp dir (never inside the repo, so repo-level
/// agent settings, hooks and instructions are not loaded) with `prompt` on
/// stdin and returns the job id at once; the outcome comes as `GeneratorJob`
/// events: `Started`, then one `Finished { message }` / `Failed`. When the
/// repo already runs a
/// generation (`AlreadyRunning`) or the CLI cannot be started (`NotFound`)
/// only `Failed` is emitted. Must be called within a tokio runtime context.
#[allow(clippy::too_many_arguments)]
pub fn start(
    reg: &Arc<GenRegistry>,
    sink: Arc<dyn EventSink>,
    env: &ProcEnv,
    repo_id: RepoId,
    cli: Cli,
    prompt: String,
    timeout: Duration,
    grace: Duration,
) -> JobId {
    let job_id = next_job_id();
    let emitter = Emitter {
        sink,
        job_id,
        repo_id,
    };
    let (cancel_tx, cancel_rx) = oneshot::channel();
    if !reg.claim(repo_id, job_id, cancel_tx) {
        emitter.failed(GenFailKind::AlreadyRunning, String::new());
        return job_id;
    }
    let spawned = spawn_cli(env, &cli);
    let (child, out_file, cwd) = match spawned {
        Ok(spawned) => spawned,
        Err(err) => {
            reg.release(repo_id, job_id);
            // Only a missing program is `NotFound`; the CLI exists but cannot
            // run (permissions, bad binary, ...): `Exit`, with the reason.
            let kind = if err.kind() == io::ErrorKind::NotFound {
                GenFailKind::NotFound
            } else {
                GenFailKind::Exit
            };
            emitter.failed(kind, err.to_string());
            return job_id;
        }
    };
    emitter.emit(GenPhase::Started);
    let task = tokio::spawn(supervise(Job {
        reg: reg.clone(),
        emitter,
        child,
        prompt,
        out_file,
        _cwd: cwd,
        cancel: cancel_rx,
        timeout,
        grace,
    }));
    reg.track(task);
    job_id
}

/// Spawns the CLI as the leader of a new session (its own process group),
/// working in a fresh empty temp dir (returned, deleted when dropped).
/// Codex also gets a temp file for `-o`, deleted when dropped.
fn spawn_cli(
    env: &ProcEnv,
    cli: &Cli,
) -> std::io::Result<(Child, Option<tempfile::NamedTempFile>, tempfile::TempDir)> {
    let cwd = tempfile::Builder::new()
        .prefix("ramuri-gen-cwd-")
        .tempdir()?;
    let out_file = match cli.kind {
        CommitGenerator::Codex => Some(
            tempfile::Builder::new()
                .prefix("ramuri-gen-")
                .suffix(".txt")
                .tempfile()?,
        ),
        _ => None,
    };
    let out_path = out_file.as_ref().map_or(Path::new(""), |f| f.path());
    let mut cmd = Command::new(&cli.path);
    cmd.args(cli_args(cli, out_path))
        .current_dir(cwd.path())
        .env("PATH", &env.path)
        // Inherited repo overrides would point the CLI's git reads elsewhere.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // As the runner's git: a new session, so cancel reaches the CLI's
    // children through `killpg` and nothing can open `/dev/tty`.
    // SAFETY: `setsid` is async-signal-safe and touches no parent state.
    unsafe {
        cmd.pre_exec(|| {
            nix::unistd::setsid().map_err(std::io::Error::from)?;
            Ok(())
        });
    }
    Ok((cmd.spawn()?, out_file, cwd))
}

struct Job {
    reg: Arc<GenRegistry>,
    emitter: Emitter,
    child: Child,
    prompt: String,
    out_file: Option<tempfile::NamedTempFile>,
    /// The CLI's working dir; kept until the job ends.
    _cwd: tempfile::TempDir,
    cancel: oneshot::Receiver<()>,
    timeout: Duration,
    grace: Duration,
}

enum End {
    Exited,
    Cancelled,
    TimedOut,
}

/// Feeds stdin, drains stdout / stderr, waits for the CLI (or kills it on
/// cancel / timeout) and emits the outcome.
async fn supervise(mut job: Job) {
    let pgid = job.child.id();
    if let Some(mut stdin) = job.child.stdin.take() {
        no_sigpipe(&stdin);
        let prompt = std::mem::take(&mut job.prompt);
        tokio::spawn(async move {
            // EPIPE: the CLI exited or closed stdin early; its exit tells
            // the outcome. Dropping `stdin` closes it.
            let _ = stdin.write_all(prompt.as_bytes()).await;
        });
    }
    let stdout_buf = Arc::new(Mutex::new(Vec::new()));
    let stdout_over = Arc::new(AtomicBool::new(false));
    let stderr_buf = Arc::new(Mutex::new(Vec::new()));
    let readers: Vec<JoinHandle<()>> = [
        job.child.stdout.take().map(|p| {
            tokio::spawn(drain(
                p,
                stdout_buf.clone(),
                Keep::First(STDOUT_CAP, stdout_over.clone()),
            ))
        }),
        job.child
            .stderr
            .take()
            .map(|p| tokio::spawn(drain(p, stderr_buf.clone(), Keep::Last(STDERR_TAIL)))),
    ]
    .into_iter()
    .flatten()
    .collect();

    // A dropped sender (registry gone) also cancels.
    let (status, end) = tokio::select! {
        status = job.child.wait() => (status, End::Exited),
        _ = &mut job.cancel => {
            (kill_tree(&mut job.child, pgid, job.grace).await, End::Cancelled)
        }
        () = tokio::time::sleep(job.timeout) => {
            (kill_tree(&mut job.child, pgid, job.grace).await, End::TimedOut)
        }
    };
    // Only a stray child that left the group can keep a pipe open past the
    // CLI's exit, so the drain is bounded.
    for reader in readers {
        let abort = reader.abort_handle();
        if tokio::time::timeout(job.grace, reader).await.is_err() {
            abort.abort();
        }
    }
    let stdout = take(&stdout_buf);
    let stderr = take(&stderr_buf);
    let mut stderr = String::from_utf8_lossy(tail(&stderr, STDERR_TAIL)).into_owned();
    let over = stdout_over.load(Ordering::Relaxed);
    if over {
        stderr.push_str(&format!("\nstdout exceeded the {STDOUT_CAP} byte limit"));
    }

    let phase = match end {
        End::Cancelled => GenPhase::Failed {
            kind: GenFailKind::Cancelled,
            stderr,
        },
        End::TimedOut => GenPhase::Failed {
            kind: GenFailKind::Timeout,
            stderr,
        },
        End::Exited if over => GenPhase::Failed {
            kind: GenFailKind::Exit,
            stderr,
        },
        End::Exited if status.as_ref().is_ok_and(|s| s.success()) => {
            let from_file = job
                .out_file
                .as_ref()
                .and_then(|f| std::fs::read(f.path()).ok())
                .filter(|b| !b.iter().all(u8::is_ascii_whitespace));
            let raw = from_file.unwrap_or(stdout);
            let message = clean_output(&String::from_utf8_lossy(&raw));
            if message.is_empty() {
                GenPhase::Failed {
                    kind: GenFailKind::Empty,
                    stderr,
                }
            } else {
                GenPhase::Finished { message }
            }
        }
        End::Exited => GenPhase::Failed {
            kind: GenFailKind::Exit,
            stderr,
        },
    };
    // Deletes Codex's output file before the outcome goes out.
    drop(job.out_file.take());
    job.reg.release(job.emitter.repo_id, job.emitter.job_id);
    job.emitter.emit(phase);
}

/// After SIGKILL, how long the group may take to disappear.
const REAP_WAIT: Duration = Duration::from_millis(200);

/// The runner's kill path ([`kill_group`]), then the rest of the group: a
/// member still alive when `grace` (from the first SIGTERM) runs out gets
/// SIGKILL too, even when the CLI itself exited on SIGTERM.
async fn kill_tree(
    child: &mut Child,
    pgid: Option<u32>,
    grace: Duration,
) -> io::Result<ExitStatus> {
    let deadline = tokio::time::Instant::now() + grace;
    let status = kill_group(child, pgid, grace).await;
    if let Some(pgid) = pgid.and_then(|p| i32::try_from(p).ok()).map(Pid::from_raw) {
        if !group_gone(pgid, deadline).await {
            // The group may already be gone.
            let _ = killpg(pgid, Signal::SIGKILL);
            group_gone(pgid, tokio::time::Instant::now() + REAP_WAIT).await;
        }
    }
    status
}

/// Polls until no process is left in group `pgid`; false at `deadline`.
async fn group_gone(pgid: Pid, deadline: tokio::time::Instant) -> bool {
    loop {
        // ESRCH: no member left. EPERM means a member exists.
        if killpg(pgid, None) == Err(Errno::ESRCH) {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// What [`drain`] keeps of a pipe.
enum Keep {
    /// About the last `n` bytes.
    Last(usize),
    /// The first `n` bytes; the flag is set when more came.
    First(usize, Arc<AtomicBool>),
}

/// Reads `pipe` to the end into `buf`, keeping only what `keep` says (the
/// rest is read and dropped so the CLI never blocks on a full pipe).
async fn drain(mut pipe: impl AsyncRead + Unpin, buf: Arc<Mutex<Vec<u8>>>, keep: Keep) {
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let mut buf = lock(&buf);
                match &keep {
                    Keep::Last(keep) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.len() > 2 * keep {
                            let cut = buf.len() - keep;
                            buf.drain(..cut);
                        }
                    }
                    Keep::First(cap, over) => {
                        let room = cap.saturating_sub(buf.len());
                        buf.extend_from_slice(&chunk[..n.min(room)]);
                        if n > room {
                            over.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
}

/// The last `n` bytes, moved forward past a split UTF-8 char.
fn tail(bytes: &[u8], n: usize) -> &[u8] {
    let mut t = &bytes[bytes.len().saturating_sub(n)..];
    if t.len() < bytes.len() {
        while let [b, rest @ ..] = t {
            // 0b10xxxxxx: a continuation byte of a char cut off in front.
            if b & 0xC0 != 0x80 {
                break;
            }
            t = rest;
        }
    }
    t
}

fn take(buf: &Mutex<Vec<u8>>) -> Vec<u8> {
    std::mem::take(&mut *lock(buf))
}

fn lock_tasks(tasks: &Mutex<Vec<JoinHandle<()>>>) -> MutexGuard<'_, Vec<JoinHandle<()>>> {
    tasks.lock().unwrap_or_else(|p| p.into_inner())
}

fn lock(buf: &Mutex<Vec<u8>>) -> MutexGuard<'_, Vec<u8>> {
    buf.lock().unwrap_or_else(|p| p.into_inner())
}
