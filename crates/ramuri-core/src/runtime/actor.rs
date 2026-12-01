//! Per-repo actor: owns the repo's snapshot and its scan lifecycle
//! (spec: Snapshot, Watching and scanning).
//!
//! One tokio task per repo. Its loop `select!`s over handle messages, the
//! current scan phase (waiting for a limiter slot, then a blocking scan) and
//! the debounce deadline. Loop state is explicit in [`Actor`]: the scan phase,
//! at most one pending scan, the debouncer and the transient-failure count.
//!
//! The actor also owns the repo's file watcher ([`crate::runtime::watch`]):
//! every scan rebuilds the gitignore matcher and, when no watcher is live,
//! starts one before reading the repo. Watcher batches arrive on their own
//! bounded channel. Activity (a non-ignored work-tree change) sets the
//! in-memory watcher time, persisted at most once per
//! [`Tuning::activity_flush_interval`] and on shutdown.
//!
//! Writes (`run_git`) go through a FIFO [`WriteQueue`] (spec: Write runner).
//! No scan starts while a write holds its lock or runs; events then fold
//! into one post-write scan that runs before the next write.
//!
//! Queries ([`RepoHandle::query`]) run on the blocking pool against the
//! version current when the actor releases them. They wait only while a
//! write's git child runs (parked here, released when the write ends).

use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use notify::RecommendedWatcher;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::Instant;

use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::registry::RepoInfo;
use crate::repo_state::{update_repo_state, RepoState};
use crate::runtime::cache;
use crate::runtime::debounce::Debouncer;
use crate::runtime::events::{
    CoreEvent, ErrorKind, EventSink, JobId, RepoSnapshot, SnapshotStatus,
};
use crate::runtime::limiter::{ScanLimiter, ScanPermit};
use crate::runtime::query::{QueryCtx, QueryInputs, QueryJob, Versioned};
use crate::runtime::runner::{
    next_job_id, BusyGuard, GitOutput, JobCtx, LocalGit, RunError, RunOpts, WriteEvent, WriteLocks,
    WriteQueue, WriteRequest, WriteWork,
};
use crate::runtime::tuning::Tuning;
use crate::runtime::watch::{
    self as fs_watch, ComposeFs, FsBatch, Prepared, RepoDirs, WatchShared, FS_CHANNEL_CAPACITY,
};
use crate::snapshot::{scan_repo, RepoData, ScanError};

/// Signature of the repo scan. Tests swap it to control timing and failures.
pub type ScanFn = fn(&ProcEnv, &Path, Option<&str>) -> Result<RepoData, ScanError>;

/// A repo's persisted state, shared by its actor (activity flushes) and the
/// Core facade (user patches). Both read-modify-write it under the lock and
/// write the file inside it, so neither overwrites the other's field with a
/// stale copy. Never held across an `.await`.
pub type SharedRepoState = Arc<Mutex<RepoState>>;

/// See [`ActorCtx::compose_hook`].
pub type ComposeHook = Arc<dyn Fn(RepoId, ComposeFs) + Send + Sync>;

/// Shared context handed to every repo actor.
#[derive(Clone)]
pub struct ActorCtx {
    pub env: ProcEnv,
    pub data_dir: PathBuf,
    pub limiter: Arc<ScanLimiter>,
    pub sink: Arc<dyn EventSink>,
    pub tuning: Tuning,
    /// Defaults to [`scan_repo`].
    pub scan_fn: ScanFn,
    /// Write locks shared by every actor (keyed by canonical common dir).
    pub write_locks: Arc<WriteLocks>,
    /// Called with the actor's repo id when a compose-related path changed
    /// or a folder may be gone. Must be cheap and non-blocking.
    pub compose_hook: Option<ComposeHook>,
}

impl ActorCtx {
    /// Context with the default [`Tuning`] and [`scan_repo`].
    pub fn new(
        env: ProcEnv,
        data_dir: PathBuf,
        limiter: Arc<ScanLimiter>,
        sink: Arc<dyn EventSink>,
    ) -> Self {
        ActorCtx {
            env,
            data_dir,
            limiter,
            sink,
            tuning: Tuning::default(),
            scan_fn: scan_repo,
            write_locks: Arc::new(WriteLocks::default()),
            compose_hook: None,
        }
    }
}

/// Messages to the actor.
#[derive(Debug)]
pub(crate) enum ActorMsg {
    /// Scan the repo. `priority` bypasses the debounce.
    RequestScan { priority: bool },
    /// The repo's persisted state changed (e.g. the base override).
    StateChanged(RepoState),
    /// Queue a git write.
    RunGit(WriteRequest),
    /// Cancel the running job if it has this id.
    Cancel(JobId),
    /// Run a query (parked while a write's git child runs).
    Query(QueryJob),
    /// Stop the actor; the sender fires once it published its last event.
    Shutdown(oneshot::Sender<()>),
}

/// Cloneable handle to one repo actor.
#[derive(Clone, Debug)]
pub struct RepoHandle {
    id: RepoId,
    tx: mpsc::UnboundedSender<ActorMsg>,
    snapshot: watch::Receiver<RepoSnapshot>,
    /// Queued plus running writes (`run_git` / `run_local`).
    busy: Arc<AtomicUsize>,
}

impl RepoHandle {
    /// Publishes the cached snapshot (`Cached`, version 1) or `FirstLoad`
    /// (version 1, no data), then starts the actor, which scans right away.
    ///
    /// Must be called inside a tokio runtime. Reads the cache synchronously
    /// (one small file).
    pub fn spawn(ctx: ActorCtx, info: RepoInfo, state: SharedRepoState) -> RepoHandle {
        Self::spawn_after(ctx, info, state, 0)
    }

    /// Like [`Self::spawn`], but the first snapshot is `prev_version + 1`:
    /// a restarted actor (e.g. after `locate_repo`) keeps the repo's
    /// versions strictly increasing within the run.
    pub(crate) fn spawn_after(
        ctx: ActorCtx,
        info: RepoInfo,
        state: SharedRepoState,
        prev_version: u64,
    ) -> RepoHandle {
        let id = info.id;
        let (base_override, watcher_activity) = {
            let current = lock(&state);
            (current.base_override.clone(), current.watcher_activity_at)
        };
        let version = prev_version + 1;
        let first = match cache::load(&ctx.data_dir, id) {
            Some((data, scanned_at)) => RepoSnapshot {
                repo_id: id,
                version,
                status: SnapshotStatus::Cached,
                scanning: false,
                data: Some(with_activity(data, watcher_activity)),
                scanned_at: Some(scanned_at),
            },
            None => RepoSnapshot {
                repo_id: id,
                version,
                status: SnapshotStatus::FirstLoad,
                scanning: false,
                data: None,
                scanned_at: None,
            },
        };
        ctx.sink.emit(CoreEvent::RepoSnapshot(first.clone()));
        let (snap_tx, snap_rx) = watch::channel(first);
        let (tx, rx) = mpsc::unbounded_channel();
        let (fs_tx, fs_rx) = mpsc::channel(FS_CHANNEL_CAPACITY);

        let actor = Actor {
            debouncer: Debouncer::new(ctx.tuning.debounce_quiet, ctx.tuning.debounce_max),
            ctx,
            info,
            state,
            base_override,
            watcher_activity,
            rx,
            snapshot: snap_tx,
            phase: ScanPhase::Idle,
            pending: false,
            failures: 0,
            cache_gate: Arc::new(Mutex::new(true)),
            watcher: None,
            watch_gen: 0,
            watch_shared: Arc::new(WatchShared::new()),
            fs_tx,
            fs_rx,
            activity_dirty: false,
            last_flush: Instant::now(),
            flush_at: None,
            writes: WriteQueue::new(),
            dirs: None,
            parked: Vec::new(),
        };
        tokio::spawn(actor.run());

        RepoHandle {
            id,
            tx,
            snapshot: snap_rx,
            busy: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn id(&self) -> RepoId {
        self.id
    }

    /// The newest published snapshot, read without a message round trip.
    pub fn current(&self) -> RepoSnapshot {
        self.snapshot.borrow().clone()
    }

    /// Asks for a full scan. `priority` skips the debounce. Requests made
    /// while a scan runs collapse into one more scan.
    pub fn request_scan(&self, priority: bool) {
        self.send(ActorMsg::RequestScan { priority });
    }

    /// Re-reads the repo from scratch (a priority full scan).
    pub fn reconcile(&self) {
        self.request_scan(true);
    }

    /// Tells the actor its persisted state changed.
    pub fn state_changed(&self, state: RepoState) {
        self.send(ActorMsg::StateChanged(state));
    }

    /// Queues a git write in this repo's FIFO. The id is returned at once (for
    /// [`Self::cancel`]); the future resolves when the job ends.
    /// `RunError::RepoRemoved` when the actor stopped first.
    pub fn run_git(
        &self,
        args: Vec<OsString>,
        opts: RunOpts,
    ) -> (
        JobId,
        impl Future<Output = Result<GitOutput, RunError>> + Send + 'static,
    ) {
        let id = next_job_id();
        let (reply, rx) = oneshot::channel();
        self.send(ActorMsg::RunGit(WriteRequest {
            id,
            work: WriteWork::Git(args),
            opts,
            reply,
            busy: BusyGuard::new(&self.busy),
        }));
        (
            id,
            async move { rx.await.unwrap_or(Err(RunError::RepoRemoved)) },
        )
    }

    /// Queues a local (non-git) write in this repo's FIFO: `f` gets the
    /// work-tree root and runs on the blocking pool where git would run. It
    /// emits no `GitJob` events and cannot be cancelled; like a git write it
    /// is followed by the settle window and one post-write scan.
    /// `RunError::Local` when `f` fails, `RunError::RepoRemoved` when the
    /// actor stopped first.
    pub fn run_local(
        &self,
        f: impl FnOnce(&Path) -> io::Result<()> + Send + 'static,
    ) -> impl Future<Output = Result<(), RunError>> + Send + 'static {
        let (reply, rx) = oneshot::channel();
        self.send(ActorMsg::RunGit(WriteRequest {
            id: next_job_id(),
            work: WriteWork::Local(Box::new(f)),
            opts: RunOpts::default(),
            reply,
            busy: BusyGuard::new(&self.busy),
        }));
        async move { rx.await.unwrap_or(Err(RunError::RepoRemoved)).map(|_| ()) }
    }

    /// Like [`run_local`](Self::run_local), but `f` gets a [`LocalGit`] to run
    /// git in the repo root with the runner's environment, and returns the
    /// output of its last step. No `GitJob` events, cannot be cancelled.
    /// `RunError::Local` when `f` fails.
    pub fn run_local_git(
        &self,
        f: impl FnOnce(&LocalGit) -> io::Result<GitOutput> + Send + 'static,
    ) -> impl Future<Output = Result<GitOutput, RunError>> + Send + 'static {
        let (reply, rx) = oneshot::channel();
        self.send(ActorMsg::RunGit(WriteRequest {
            id: next_job_id(),
            work: WriteWork::LocalGit(Box::new(f)),
            opts: RunOpts::default(),
            reply,
            busy: BusyGuard::new(&self.busy),
        }));
        async move { rx.await.unwrap_or(Err(RunError::RepoRemoved)) }
    }

    /// True while a write is queued or running: it was submitted and its
    /// reply was not sent yet (finished, failed, cancelled or dropped at
    /// shutdown). Auto-fetch skips a repo that is busy.
    pub fn write_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst) > 0
    }

    /// Cancels `job` if it is this repo's running job. Queued and unknown
    /// ids are a no-op.
    pub fn cancel(&self, job: JobId) {
        self.send(ActorMsg::Cancel(job));
    }

    /// Runs `f` on the blocking pool against this repo and returns its
    /// result with the snapshot version current when the actor released
    /// it. Waits
    /// while a write's git child runs; never waits for a scan and runs in
    /// parallel with other queries. `RunError::RepoRemoved` when the actor
    /// stopped first, `RunError::QueryPanicked` when `f` panics.
    ///
    /// The returned version is a lower bound: see [`super::Versioned`].
    pub async fn query<T: Send + 'static>(
        &self,
        f: impl FnOnce(&QueryCtx) -> T + Send + 'static,
    ) -> Result<Versioned<T>, RunError> {
        let (job, rx) = QueryJob::new(f);
        self.send(ActorMsg::Query(job));
        rx.await.unwrap_or(Err(RunError::RepoRemoved))
    }

    /// Stops the actor. Once this returns, the actor publishes nothing more
    /// and writes no cache; a scan still running is discarded.
    pub async fn shutdown(&self) {
        let (tx, rx) = oneshot::channel();
        self.send(ActorMsg::Shutdown(tx));
        // An error means the actor is already gone.
        let _ = rx.await;
    }

    fn send(&self, msg: ActorMsg) {
        // A send error means the actor stopped: nothing left to do.
        let _ = self.tx.send(msg);
    }
}

/// What a finished blocking scan hands back to the loop.
struct ScanOutcome {
    result: Result<RepoData, ScanError>,
    /// When the scan started.
    scanned_at: OffsetDateTime,
    /// A watcher started for this scan (only when none was live). Boxed:
    /// the watcher is large and this travels inside the phase enum.
    watcher: Option<Box<RecommendedWatcher>>,
    /// The repo's directories, resolved when the scan opened it. Boxed
    /// like the watcher.
    dirs: Option<Box<RepoDirs>>,
    /// [`Actor::watch_gen`] when the scan started.
    watch_gen: u64,
}

type AcquireFuture = Pin<Box<dyn Future<Output = ScanPermit> + Send>>;

/// Where the repo's single scan slot is.
enum ScanPhase {
    Idle,
    /// Waiting for a limiter slot. Requests arriving now collapse into this scan.
    Acquiring(AcquireFuture),
    /// The blocking scan runs; it holds the limiter permit.
    Running(JoinHandle<ScanOutcome>),
}

/// Short-lived, moved once; boxing the scan result would only add an allocation.
#[allow(clippy::large_enum_variant)]
enum PhaseEvent {
    Acquired(ScanPermit),
    Finished(Result<ScanOutcome, JoinError>),
}

impl ScanPhase {
    fn is_idle(&self) -> bool {
        matches!(self, ScanPhase::Idle)
    }

    /// Resolves when the current phase advances. Never resolves when idle.
    async fn advance(&mut self) -> PhaseEvent {
        match self {
            ScanPhase::Idle => std::future::pending().await,
            ScanPhase::Acquiring(fut) => PhaseEvent::Acquired(fut.await),
            ScanPhase::Running(handle) => PhaseEvent::Finished(handle.await),
        }
    }
}

struct Actor {
    ctx: ActorCtx,
    info: RepoInfo,
    /// Persisted state, shared with the Core facade.
    state: SharedRepoState,
    /// Base override of the last `StateChanged` (or the spawn-time state);
    /// only used to detect a change. Scans read the shared `state`.
    base_override: Option<String>,
    /// In-memory watcher activity time (initialized from the persisted state).
    watcher_activity: Option<OffsetDateTime>,
    rx: mpsc::UnboundedReceiver<ActorMsg>,
    snapshot: watch::Sender<RepoSnapshot>,
    phase: ScanPhase,
    /// One more scan is due after the running one.
    pending: bool,
    /// Debounced requests and transient-failure retries.
    debouncer: Debouncer,
    /// Consecutive failed scans; reset by any successful scan.
    failures: u32,
    /// `true` while the actor may write the cache. A blocking scan checks it
    /// under the lock, so no cache write happens after shutdown clears it.
    cache_gate: Arc<Mutex<bool>>,
    /// The live watcher. `None` before the first scan and after the root
    /// folder went missing; the next successful open starts a new one.
    watcher: Option<RecommendedWatcher>,
    /// Bumped whenever the watcher is dropped. A scan's new watcher is
    /// installed only if no drop happened while it ran.
    watch_gen: u64,
    /// Ignore matcher and overflow flags, shared with the watcher callback.
    /// Replaced (with the channel) when the watcher is dropped.
    watch_shared: Arc<WatchShared>,
    /// Kept to start new watchers; also keeps `fs_rx` open. Every batch on
    /// `fs_rx` comes from the current watcher generation, including a
    /// watcher started by a scan that is still running.
    fs_tx: mpsc::Sender<FsBatch>,
    fs_rx: mpsc::Receiver<FsBatch>,
    /// The watcher time changed since the last flush to disk.
    activity_dirty: bool,
    /// Last flush of the watcher time (or the actor's start).
    last_flush: Instant,
    /// When a deferred flush is due.
    flush_at: Option<Instant>,
    /// Queued git writes and the head write's stage.
    writes: WriteQueue,
    /// Directories from the last scan that opened the repo; `None` before
    /// it and after the root went missing.
    dirs: Option<RepoDirs>,
    /// Queries waiting for the running write's git child to end.
    parked: Vec<QueryJob>,
}

impl Actor {
    async fn run(mut self) {
        // The spawn-time scan goes straight to the limiter.
        self.want_scan();
        let reply = loop {
            let deadline = self.debouncer.deadline();
            let flush_at = self.flush_at;
            tokio::select! {
                // Messages first: requests that arrived before a scan ended
                // fold into its single pending follow-up.
                biased;
                msg = self.rx.recv() => match msg {
                    Some(ActorMsg::RequestScan { priority }) => self.on_request(priority),
                    Some(ActorMsg::StateChanged(state)) => self.on_state_changed(state),
                    Some(ActorMsg::RunGit(req)) => {
                        self.writes.push(req);
                        self.pump_writes();
                    }
                    Some(ActorMsg::Cancel(job)) => self.writes.cancel(job),
                    Some(ActorMsg::Query(job)) => self.on_query(job),
                    Some(ActorMsg::Shutdown(reply)) => break Some(reply),
                    // Every handle is gone.
                    None => break None,
                },
                // Never `None`: the actor holds a sender.
                Some(batch) = self.fs_rx.recv() => self.on_fs(batch),
                event = self.phase.advance(), if !self.phase.is_idle() => match event {
                    PhaseEvent::Acquired(permit) => self.start_scan(permit),
                    PhaseEvent::Finished(outcome) => self.on_scan_finished(outcome),
                },
                event = self.writes.advance(), if self.writes.is_waiting() => match event {
                    WriteEvent::Locked(guard) => self.on_write_locked(guard),
                    WriteEvent::Done => self.on_write_done(),
                },
                () = sleep_until_opt(deadline), if deadline.is_some() => {
                    self.debouncer.reset();
                    if self.writes.is_settling() {
                        // Post-write scan: priority, through the limiter.
                        self.writes.post_scan_started();
                        self.acquire_scan();
                    } else {
                        self.want_scan();
                    }
                }
                () = sleep_until_opt(flush_at), if flush_at.is_some() => {
                    self.flush_at = None;
                    self.flush_activity();
                }
            }
        };
        // Parked queries resolve with `RepoRemoved`; released ones finish.
        self.parked.clear();
        // Kill the running write (kill path) and drop the queued ones.
        self.writes.shutdown().await;
        // No more events; persist the activity seen so far.
        self.watcher = None;
        self.flush_activity();
        // Close the cache gate before replying: a running scan's result is
        // discarded and its cache write skipped.
        *lock(&self.cache_gate) = false;
        // Dropping the phase cancels a limiter wait; a blocking scan finishes
        // on its own and its permit is released then.
        self.phase = ScanPhase::Idle;
        if let Some(reply) = reply {
            let _ = reply.send(());
        }
    }

    fn on_request(&mut self, priority: bool) {
        // An explicit request after `Unreadable` gets the full set of tries.
        if matches!(
            self.snapshot.borrow().status,
            SnapshotStatus::Error {
                kind: ErrorKind::Unreadable,
                ..
            }
        ) {
            self.failures = 0;
        }
        if priority {
            self.want_scan();
        } else {
            self.schedule_scan();
        }
    }

    fn on_query(&mut self, job: QueryJob) {
        if self.writes.is_running() {
            self.parked.push(job);
        } else {
            self.release_query(job);
        }
    }

    /// Hands `job` to the blocking pool with the current version.
    fn release_query(&self, job: QueryJob) {
        job.release(QueryInputs {
            env: self.ctx.env.clone(),
            root: self.info.root.clone(),
            // Not resolved yet (or the repo is gone): the query resolves them.
            dirs: self.dirs.clone(),
            version: self.snapshot.borrow().version,
        });
    }

    fn on_state_changed(&mut self, state: RepoState) {
        let rescan = self.base_override != state.base_override;
        self.watcher_activity = self.watcher_activity.max(state.watcher_activity_at);
        self.base_override = state.base_override;
        if rescan {
            self.want_scan();
        }
    }

    fn on_fs(&mut self, batch: FsBatch) {
        let batch = FsBatch::from_bits(batch.bits() | self.watch_shared.take_overflow().bits());
        if batch.root_removed() {
            self.on_root_removed();
            return;
        }
        if batch.activity() {
            self.note_activity();
        }
        if let Some(hook) = &self.ctx.compose_hook {
            if batch.compose_gone() {
                hook(self.info.id, ComposeFs::Gone);
            }
            if batch.compose() {
                hook(self.info.id, ComposeFs::Changed);
            }
        }
        if batch.rescan() {
            // Events may have been lost: reconcile now.
            self.want_scan();
        } else if batch.relevant() {
            self.schedule_scan();
        }
    }

    /// The root folder is gone: drop the watcher and show `FolderMissing`
    /// right away, keeping the data. A reconcile brings the repo back.
    fn on_root_removed(&mut self) {
        self.dirs = None;
        self.drop_watcher();
        self.debouncer.reset();
        if self.writes.is_settling() {
            // The debouncer also times the post-write settle window: keep it armed.
            self.debouncer.event(Instant::now());
        }
        // A running scan may have read the repo before it vanished: confirm
        // with one more scan instead of publishing its result as current.
        if matches!(self.phase, ScanPhase::Running(_)) {
            self.pending = true;
        }
        self.publish_error(ErrorKind::FolderMissing, ScanError::Missing.to_string());
    }

    /// Drops the watcher and starts a new generation: a fresh channel and
    /// shared state, so batches queued by the old watcher are discarded
    /// with the old receiver.
    fn drop_watcher(&mut self) {
        self.watcher = None;
        self.watch_gen += 1;
        self.watch_shared = Arc::new(WatchShared::new());
        let (fs_tx, fs_rx) = mpsc::channel(FS_CHANNEL_CAPACITY);
        self.fs_tx = fs_tx;
        self.fs_rx = fs_rx;
    }

    fn note_activity(&mut self) {
        self.watcher_activity = Some(OffsetDateTime::now_utc());
        self.activity_dirty = true;
        let due = self.last_flush + self.ctx.tuning.activity_flush_interval;
        if Instant::now() >= due {
            self.flush_activity();
        } else if self.flush_at.is_none() {
            self.flush_at = Some(due);
        }
    }

    /// Writes the watcher time to the repo state if it changed. Small
    /// synchronous write. On failure the next flush retries.
    fn flush_activity(&mut self) {
        if !self.activity_dirty {
            return;
        }
        let Some(at) = self.watcher_activity else {
            return;
        };
        self.last_flush = Instant::now();
        let Ok(stamp) = at.format(&Rfc3339) else {
            return;
        };
        let patch = serde_json::json!({ "watcherActivityAt": stamp });
        // Merged onto the shared value under its lock: a Core patch written
        // meanwhile is kept.
        let mut current = lock(&self.state);
        match update_repo_state(&self.ctx.data_dir, self.info.id, &current, patch) {
            Ok(next) => {
                *current = next;
                self.activity_dirty = false;
                self.flush_at = None;
            }
            Err(_) => {
                self.flush_at = Some(self.last_flush + self.ctx.tuning.activity_flush_interval);
            }
        }
    }

    /// Debounces a scan. While a write holds its lock or runs, the
    /// post-write scan covers the event; while it settles, the event extends
    /// the settle window.
    fn schedule_scan(&mut self) {
        if !self.writes.absorbs_events() {
            self.debouncer.event(Instant::now());
        }
    }

    /// Starts a scan, or marks one pending if a scan already runs. A scan
    /// still waiting for its slot covers the request. While a write blocks
    /// scans, the post-write scan covers it.
    fn want_scan(&mut self) {
        if self.writes.blocks_scans() {
            return;
        }
        match self.phase {
            ScanPhase::Idle => self.acquire_scan(),
            ScanPhase::Acquiring(_) => {}
            ScanPhase::Running(_) => self.pending = true,
        }
    }

    fn acquire_scan(&mut self) {
        let limiter = self.ctx.limiter.clone();
        let id = self.info.id;
        self.phase = ScanPhase::Acquiring(Box::pin(async move { limiter.acquire(id).await }));
    }

    /// Dequeues the next write if the head slot is free.
    fn pump_writes(&mut self) {
        self.writes.pump(&self.ctx.write_locks, &self.info.root);
    }

    /// The head write holds its lock. It waits for a running scan; a scan
    /// still waiting for its slot is dropped (the post-write scan covers it).
    fn on_write_locked(&mut self, guard: tokio::sync::OwnedMutexGuard<()>) {
        if matches!(self.phase, ScanPhase::Running(_)) {
            self.writes.hold(guard);
            return;
        }
        self.phase = ScanPhase::Idle;
        self.start_write(Some(guard));
    }

    fn start_write(&mut self, guard: Option<tokio::sync::OwnedMutexGuard<()>>) {
        // Everything pending now is read by the post-write scan.
        self.pending = false;
        self.debouncer.reset();
        let job = JobCtx {
            env: self.ctx.env.clone(),
            sink: self.ctx.sink.clone(),
            repo_id: self.info.id,
            root: self.info.root.clone(),
            grace: self.ctx.tuning.cancel_grace,
        };
        self.writes.start(job, guard);
    }

    /// The write ended: events that git caused may still be in flight
    /// (FSEvents latency), so the post-write scan waits for one debounce
    /// window, extended by events arriving in it.
    fn on_write_done(&mut self) {
        self.writes.write_done();
        for job in std::mem::take(&mut self.parked) {
            self.release_query(job);
        }
        self.debouncer.reset();
        self.debouncer.event(Instant::now());
    }

    fn start_scan(&mut self, permit: ScanPermit) {
        // The scan reads everything that happened up to now.
        self.debouncer.reset();
        self.publish(|s| s.scanning = true);

        let env = self.ctx.env.clone();
        let root = self.info.root.clone();
        // From the shared state, not `self.base_override`: a `StateChanged`
        // sent to an actor that `locate_repo` replaced is lost, but the
        // shared state already holds the new value.
        let base_override = lock(&self.state).base_override.clone();
        let scan_fn = self.ctx.scan_fn;
        let data_dir = self.ctx.data_dir.clone();
        let id = self.info.id;
        let watcher_activity = self.watcher_activity;
        let gate = self.cache_gate.clone();
        let shared = self.watch_shared.clone();
        let fs_tx = self.fs_tx.clone();
        let start_watcher = self.watcher.is_none();
        let watch_gen = self.watch_gen;
        self.phase = ScanPhase::Running(tokio::task::spawn_blocking(move || {
            let _permit = permit;
            // Before reading the repo, so no change after the scan's start
            // goes unseen.
            let Prepared { dirs, watcher } =
                fs_watch::prepare(&root, &shared, &fs_tx, start_watcher);
            let scanned_at = OffsetDateTime::now_utc();
            let result = scan_fn(&env, &root, base_override.as_deref());
            if let Ok(data) = &result {
                let open = lock(&gate);
                if *open {
                    let data = with_activity(data.clone(), watcher_activity);
                    // Best effort: a failed cache write only costs a FirstLoad
                    // at the next start.
                    let _ = cache::save(&data_dir, id, &data, scanned_at);
                }
            }
            ScanOutcome {
                result,
                scanned_at,
                watcher: watcher.map(Box::new),
                dirs: dirs.map(Box::new),
                watch_gen,
            }
        }));
    }

    fn on_scan_finished(&mut self, outcome: Result<ScanOutcome, JoinError>) {
        self.phase = ScanPhase::Idle;
        let outcome = outcome.unwrap_or_else(|e| ScanOutcome {
            result: Err(ScanError::Transient(format!("scan task failed: {e}"))),
            scanned_at: OffsetDateTime::now_utc(),
            watcher: None,
            dirs: None,
            watch_gen: self.watch_gen,
        });
        if matches!(outcome.result, Err(ScanError::Missing)) {
            self.dirs = None;
            self.drop_watcher();
        } else if self.watcher.is_none() && outcome.watch_gen == self.watch_gen {
            // A watcher from an older generation feeds a dropped channel:
            // it is dropped here and the next scan starts a new one.
            self.watcher = outcome.watcher.map(|w| *w);
        }
        // Dirs read before the root went missing are not current.
        if let Some(dirs) = outcome.dirs.filter(|_| outcome.watch_gen == self.watch_gen) {
            self.dirs = Some(*dirs);
        }
        match outcome.result {
            Ok(data) => {
                self.failures = 0;
                let data = with_activity(data, self.watcher_activity);
                self.watch_shared.set_excluded(nested_linked_roots(
                    &self.info.root,
                    self.dirs.as_ref().map(|d| d.root.as_path()),
                    &data,
                ));
                self.publish(|s| {
                    s.status = SnapshotStatus::Fresh;
                    s.scanning = false;
                    s.data = Some(data);
                    s.scanned_at = Some(outcome.scanned_at);
                });
            }
            Err(ScanError::Missing) => {
                self.publish_error(ErrorKind::FolderMissing, ScanError::Missing.to_string());
            }
            Err(e @ ScanError::Unreadable(_)) => {
                self.publish_error(ErrorKind::Unreadable, e.to_string());
            }
            Err(e @ ScanError::Transient(_)) => {
                self.failures += 1;
                if self.failures >= self.ctx.tuning.max_transient_failures {
                    // No auto-retry from here until the next request.
                    self.publish_error(ErrorKind::Unreadable, e.to_string());
                } else {
                    self.publish(|s| s.scanning = false);
                    if !self.pending {
                        self.schedule_scan();
                    }
                }
            }
        }
        if std::mem::take(&mut self.pending) {
            self.want_scan();
        }
        self.writes.scan_finished();
        if self.writes.is_ready() {
            self.start_write(None);
        } else {
            self.pump_writes();
        }
    }

    fn publish_error(&mut self, kind: ErrorKind, message: String) {
        self.publish(|s| {
            s.status = SnapshotStatus::Error { kind, message };
            s.scanning = false;
        });
    }

    /// Applies `change` to the current snapshot, bumps the version and
    /// publishes the result.
    fn publish(&mut self, change: impl FnOnce(&mut RepoSnapshot)) {
        let mut next = self.snapshot.borrow().clone();
        change(&mut next);
        next.version += 1;
        self.snapshot.send_replace(next.clone());
        self.ctx.sink.emit(CoreEvent::RepoSnapshot(next));
    }
}

/// `last_activity` = the newer of the scan's reflog time and the watcher time.
fn with_activity(mut data: RepoData, watcher: Option<OffsetDateTime>) -> RepoData {
    data.last_activity = data.last_activity.max(watcher);
    data
}

async fn sleep_until_opt(deadline: Option<Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every value locked here is replaced whole (a flag, a state copy), so a
    // panic cannot leave it half-updated.
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Roots of linked worktrees nested under the repo root, relative to it.
/// Tries the canonical root too: linked roots are canonical when they exist.
fn nested_linked_roots(
    root: &std::path::Path,
    canonical: Option<&std::path::Path>,
    data: &RepoData,
) -> Vec<std::path::PathBuf> {
    data.linked_worktrees
        .iter()
        .filter_map(|w| {
            [Some(root), canonical]
                .into_iter()
                .flatten()
                .find_map(|r| w.root.strip_prefix(r).ok())
                .filter(|rel| !rel.as_os_str().is_empty())
                .map(|rel| rel.to_path_buf())
        })
        .collect()
}
