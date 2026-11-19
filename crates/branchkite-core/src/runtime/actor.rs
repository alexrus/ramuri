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

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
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
use crate::repo_state::{base_override_changed, update_repo_state, RepoState};
use crate::runtime::cache;
use crate::runtime::debounce::Debouncer;
use crate::runtime::events::{CoreEvent, ErrorKind, EventSink, RepoSnapshot, SnapshotStatus};
use crate::runtime::limiter::{ScanLimiter, ScanPermit};
use crate::runtime::tuning::Tuning;
use crate::runtime::watch::{self as fs_watch, FsBatch, WatchShared, FS_CHANNEL_CAPACITY};
use crate::snapshot::{scan_repo, RepoData, ScanError};

/// Signature of the repo scan. Tests swap it to control timing and failures.
pub type ScanFn = fn(&ProcEnv, &Path, Option<&str>) -> Result<RepoData, ScanError>;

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
    /// Stop the actor; the sender fires once it published its last event.
    Shutdown(oneshot::Sender<()>),
}

/// Cloneable handle to one repo actor.
#[derive(Clone, Debug)]
pub struct RepoHandle {
    id: RepoId,
    tx: mpsc::UnboundedSender<ActorMsg>,
    snapshot: watch::Receiver<RepoSnapshot>,
}

impl RepoHandle {
    /// Publishes the cached snapshot (`Cached`, version 1) or `FirstLoad`
    /// (version 1, no data), then starts the actor, which scans right away.
    ///
    /// Must be called inside a tokio runtime. Reads the cache synchronously
    /// (one small file).
    pub fn spawn(ctx: ActorCtx, info: RepoInfo, state: RepoState) -> RepoHandle {
        let id = info.id;
        let watcher_activity = state.watcher_activity_at;
        let first = match cache::load(&ctx.data_dir, id) {
            Some((data, scanned_at)) => RepoSnapshot {
                repo_id: id,
                version: 1,
                status: SnapshotStatus::Cached,
                scanning: false,
                data: Some(with_activity(data, watcher_activity)),
                scanned_at: Some(scanned_at),
            },
            None => RepoSnapshot {
                repo_id: id,
                version: 1,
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
        };
        tokio::spawn(actor.run());

        RepoHandle {
            id,
            tx,
            snapshot: snap_rx,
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
    state: RepoState,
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
                () = sleep_until_opt(deadline), if deadline.is_some() => {
                    self.debouncer.reset();
                    self.want_scan();
                }
                () = sleep_until_opt(flush_at), if flush_at.is_some() => {
                    self.flush_at = None;
                    self.flush_activity();
                }
            }
        };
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
            self.debouncer.event(Instant::now());
        }
    }

    fn on_state_changed(&mut self, state: RepoState) {
        let rescan = base_override_changed(&self.state, &state);
        self.watcher_activity = self.watcher_activity.max(state.watcher_activity_at);
        self.state = state;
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
        if batch.rescan() {
            // Events may have been lost: reconcile now.
            self.want_scan();
        } else if batch.relevant() {
            self.debouncer.event(Instant::now());
        }
    }

    /// The root folder is gone: drop the watcher and show `FolderMissing`
    /// right away, keeping the data. A reconcile brings the repo back.
    fn on_root_removed(&mut self) {
        self.drop_watcher();
        self.debouncer.reset();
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
        match update_repo_state(&self.ctx.data_dir, self.info.id, &self.state, patch) {
            Ok(next) => {
                self.state = next;
                self.activity_dirty = false;
                self.flush_at = None;
            }
            Err(_) => {
                self.flush_at = Some(self.last_flush + self.ctx.tuning.activity_flush_interval);
            }
        }
    }

    /// Starts a scan, or marks one pending if a scan already runs. A scan
    /// still waiting for its slot covers the request.
    fn want_scan(&mut self) {
        match self.phase {
            ScanPhase::Idle => {
                let limiter = self.ctx.limiter.clone();
                let id = self.info.id;
                self.phase =
                    ScanPhase::Acquiring(Box::pin(async move { limiter.acquire(id).await }));
            }
            ScanPhase::Acquiring(_) => {}
            ScanPhase::Running(_) => self.pending = true,
        }
    }

    fn start_scan(&mut self, permit: ScanPermit) {
        // The scan reads everything that happened up to now.
        self.debouncer.reset();
        self.publish(|s| s.scanning = true);

        let env = self.ctx.env.clone();
        let root = self.info.root.clone();
        let base_override = self.state.base_override.clone();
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
            let watcher = fs_watch::prepare(&root, &shared, &fs_tx, start_watcher).map(Box::new);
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
                watcher,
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
            watch_gen: self.watch_gen,
        });
        if matches!(outcome.result, Err(ScanError::Missing)) {
            self.drop_watcher();
        } else if self.watcher.is_none() && outcome.watch_gen == self.watch_gen {
            // A watcher from an older generation feeds a dropped channel:
            // it is dropped here and the next scan starts a new one.
            self.watcher = outcome.watcher.map(|w| *w);
        }
        match outcome.result {
            Ok(data) => {
                self.failures = 0;
                let data = with_activity(data, self.watcher_activity);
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
                        self.debouncer.event(Instant::now());
                    }
                }
            }
        }
        if std::mem::take(&mut self.pending) {
            self.want_scan();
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

fn lock(gate: &Mutex<bool>) -> MutexGuard<'_, bool> {
    // A plain flag cannot be left inconsistent by a panic.
    gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
