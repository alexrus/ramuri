//! The Core facade: owns the registry, settings, per-repo state and one actor
//! per repo (spec: Repo registry, Watching and scanning, Settings and per-repo
//! state). Plan 1c binds its methods 1:1 to Tauri commands.
//!
//! Calling convention: [`Core`] is `Send + Sync` and shared as `Arc<Core>`.
//! Its methods take `&self` and are synchronous: some run git (adding or
//! locating a repo) or wait for an actor to stop (removing a repo). Call them
//! from a blocking context (`spawn_blocking` or a thread outside the
//! runtime), never from inside an async task. Only [`Core::shutdown`] is
//! `async`.
//!
//! Wake detector (plan's call): a task ticks every [`Tuning::wake_tick`] and
//! compares the wall-clock time that passed with the monotonic time that
//! passed. The monotonic clock stops while the Mac sleeps, so a gap larger
//! than [`Tuning::wake_gap`] means the machine woke up: subscribers of
//! [`Core::subscribe_wake`] get `()` and every repo is reconciled. The same
//! tick reconciles repos whose root came back after `FolderMissing`, and
//! repos whose root vanished without the watcher reporting it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use tokio::runtime::Handle;
use tokio::sync::{broadcast, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

use crate::env::{resolve_login_env, EnvError};
use crate::ids::RepoId;
use crate::registry::{AddResult, Registry, RegistryError, RepoInfo};
use crate::repo_state::{load_repo_state, update_repo_state, RepoState};
use crate::runtime::actor::{lock, ActorCtx, RepoHandle, ScanFn, SharedRepoState};
use crate::runtime::events::{
    CoreEvent, ErrorKind, EventSink, JobId, RepoSnapshot, SnapshotStatus,
};
use crate::runtime::limiter::ScanLimiter;
use crate::runtime::runner::{RunError, WriteLocks};
use crate::runtime::tuning::Tuning;
use crate::settings::{load_settings, update_settings, Settings, SettingsError};
use crate::snapshot::scan_repo;

/// Capacity of the wake broadcast; a lagging subscriber only misses wakes.
const WAKE_CHANNEL_CAPACITY: usize = 16;

/// Wall clock used by the wake detector.
pub type WallClock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// Knobs for [`Core::start_with`]; `Default` is what [`Core::start`] uses.
#[derive(Clone)]
pub struct CoreOptions {
    pub tuning: Tuning,
    /// Defaults to [`scan_repo`].
    pub scan_fn: ScanFn,
    /// Defaults to [`SystemTime::now`]. Tests inject a clock jump.
    pub wall_clock: WallClock,
}

impl Default for CoreOptions {
    fn default() -> Self {
        CoreOptions {
            tuning: Tuning::default(),
            scan_fn: scan_repo,
            wall_clock: Arc::new(SystemTime::now),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("git was not found on PATH")]
    GitNotFound,
}

/// Errors from [`Core::update_repo_state`].
#[derive(Debug, thiserror::Error)]
pub enum RepoStateError {
    #[error("unknown repo id {0}")]
    UnknownId(RepoId),
    #[error(transparent)]
    Update(#[from] SettingsError),
}

/// One running repo.
#[derive(Clone)]
struct Entry {
    info: RepoInfo,
    handle: RepoHandle,
    state: SharedRepoState,
}

/// State shared by the facade and its wake task.
struct Inner {
    /// Captured at start; actors are spawned and awaited through it.
    rt: Handle,
    data_dir: PathBuf,
    ctx: ActorCtx,
    /// Lock order: `registry` before `repos`.
    registry: Mutex<Registry>,
    settings: Mutex<Settings>,
    /// Running actors, by id (= registry order: ids only grow).
    repos: Mutex<BTreeMap<RepoId, Entry>>,
    selected: watch::Sender<Option<RepoId>>,
    wake: broadcast::Sender<()>,
    /// Set by `shutdown`: no actor starts after it.
    closed: AtomicBool,
}

/// The core facade. See the module docs for the calling convention.
pub struct Core {
    inner: Arc<Inner>,
    wake_task: Mutex<Option<JoinHandle<()>>>,
}

impl Core {
    /// [`Core::start_with`] with default options.
    pub fn start(
        data_dir: PathBuf,
        sink: Arc<dyn EventSink>,
        selected: Option<RepoId>,
    ) -> Result<Core, StartError> {
        Core::start_with(data_dir, sink, selected, CoreOptions::default())
    }

    /// Resolves the login env (may take seconds), loads settings and the
    /// registry, then spawns every repo actor: each publishes `Cached` or
    /// `FirstLoad` at once, and the selected repo's scan starts first.
    ///
    /// Must be called within a multi-thread tokio runtime context (it
    /// captures [`Handle::current`]; panics otherwise) and, like every sync
    /// method, not from inside an async task: sync methods use
    /// `Handle::block_on` from blocking threads (`spawn_blocking` or a
    /// thread outside the runtime). Without git, emits `Fatal` and returns
    /// [`StartError::GitNotFound`].
    pub fn start_with(
        data_dir: PathBuf,
        sink: Arc<dyn EventSink>,
        selected: Option<RepoId>,
        options: CoreOptions,
    ) -> Result<Core, StartError> {
        let rt = Handle::current();
        let env = match resolve_login_env() {
            Ok(env) => env,
            Err(EnvError::GitNotFound) => {
                let err = StartError::GitNotFound;
                sink.emit(CoreEvent::Fatal {
                    message: err.to_string(),
                });
                return Err(err);
            }
        };
        let settings = load_settings(&data_dir);
        let registry = Registry::load(&data_dir, env.clone());
        let repos = registry.list_repos();

        let limiter = Arc::new(ScanLimiter::new(options.tuning.max_concurrent_scans));
        limiter.set_selected(selected);
        // Only a registered repo may hold the reservation: another id would
        // never ask for a slot and no scan would start.
        let selected_known = selected.filter(|sel| repos.iter().any(|r| r.id == *sel));
        if let Some(sel) = selected_known {
            limiter.reserve_first(sel);
        }
        let ctx = ActorCtx {
            env,
            data_dir: data_dir.clone(),
            limiter,
            sink,
            tuning: options.tuning,
            scan_fn: options.scan_fn,
            write_locks: Arc::new(WriteLocks::default()),
        };
        let inner = Arc::new(Inner {
            rt: rt.clone(),
            data_dir,
            ctx,
            registry: Mutex::new(registry),
            settings: Mutex::new(settings),
            repos: Mutex::new(BTreeMap::new()),
            selected: watch::channel(selected).0,
            wake: broadcast::channel(WAKE_CHANNEL_CAPACITY).0,
            closed: AtomicBool::new(false),
        });

        // The selected repo first, so its first snapshot also goes out first.
        let (first, rest): (Vec<_>, Vec<_>) = repos
            .into_iter()
            .partition(|r| Some(r.id) == selected_known);
        for info in first.into_iter().chain(rest) {
            let state = Arc::new(Mutex::new(load_repo_state(&inner.data_dir, info.id)));
            inner.spawn_actor(info, state, 0);
        }

        let wake_task = rt.spawn(wake_loop(inner.clone(), options.wall_clock));
        Ok(Core {
            inner,
            wake_task: Mutex::new(Some(wake_task)),
        })
    }

    /// Adds every path that resolves to a new work tree (runs git) and
    /// starts its actor. Emits `ReposAdded`, then `ReposChanged` when
    /// something was added.
    ///
    /// A new actor's first snapshot may be emitted before `ReposAdded` and
    /// `ReposChanged`: the UI should accept snapshots for ids it does not
    /// know yet, or call [`Self::get_snapshots`] on `ReposChanged`.
    pub fn add_repos(&self, paths: &[PathBuf]) -> AddResult {
        let mut registry = lock(&self.inner.registry);
        let result = registry.add_repos(paths);
        for info in &result.added {
            let state = Arc::new(Mutex::new(load_repo_state(&self.inner.data_dir, info.id)));
            self.inner.spawn_actor(info.clone(), state, 0);
        }
        let list = registry.list_repos();
        drop(registry);
        self.inner.emit(CoreEvent::ReposAdded(result.clone()));
        if !result.added.is_empty() {
            self.inner.emit(CoreEvent::ReposChanged(list));
        }
        result
    }

    /// Stops the repo's actor (flushing its activity), then drops it from the
    /// registry, which deletes `repos/<id>/`, then emits `ReposChanged`.
    pub fn remove_repo(&self, id: RepoId) -> Result<(), RegistryError> {
        let mut registry = lock(&self.inner.registry);
        if registry.get(id).is_none() {
            return Err(RegistryError::UnknownId(id));
        }
        let entry = self.stop_actor(id);
        if let Err(err) = registry.remove_repo(id) {
            // Still registered: bring its actor back.
            if let Some(e) = entry {
                let version = e.handle.current().version;
                self.inner.spawn_actor(e.info, e.state, version);
            }
            return Err(err);
        }
        let list = registry.list_repos();
        drop(registry);
        self.inner.emit(CoreEvent::ReposChanged(list));
        Ok(())
    }

    /// Re-points repo `id` at `path` (same repository; runs git) and
    /// restarts its actor on the new root. Snapshot versions keep growing.
    /// Emits `ReposChanged`.
    pub fn locate_repo(&self, id: RepoId, path: &Path) -> Result<RepoInfo, RegistryError> {
        let mut registry = lock(&self.inner.registry);
        let info = registry.locate_repo(id, path)?;
        let (state, version) = match self.stop_actor(id) {
            Some(e) => (e.state, e.handle.current().version),
            None => (
                Arc::new(Mutex::new(load_repo_state(&self.inner.data_dir, id))),
                0,
            ),
        };
        self.inner.spawn_actor(info.clone(), state, version);
        let list = registry.list_repos();
        drop(registry);
        self.inner.emit(CoreEvent::ReposChanged(list));
        Ok(info)
    }

    /// All registered repos, in insertion order.
    pub fn list_repos(&self) -> Vec<RepoInfo> {
        lock(&self.inner.registry).list_repos()
    }

    /// The newest snapshot of every repo, in registry order.
    pub fn get_snapshots(&self) -> Vec<RepoSnapshot> {
        lock(&self.inner.repos)
            .values()
            .map(|e| e.handle.current())
            .collect()
    }

    pub fn get_settings(&self) -> Settings {
        lock(&self.inner.settings).clone()
    }

    /// Applies an RFC 7386 merge patch, persists it and emits `SettingsChanged`.
    pub fn update_settings(&self, patch: serde_json::Value) -> Result<Settings, SettingsError> {
        let next = {
            let mut current = lock(&self.inner.settings);
            let next = update_settings(&self.inner.data_dir, &current, patch)?;
            *current = next.clone();
            next
        };
        self.inner.emit(CoreEvent::SettingsChanged(next.clone()));
        Ok(next)
    }

    /// The repo's persisted state; `None` for an unknown id.
    pub fn get_repo_state(&self, id: RepoId) -> Option<RepoState> {
        let state = lock(&self.inner.repos).get(&id)?.state.clone();
        let current = lock(&state).clone();
        Some(current)
    }

    /// Applies an RFC 7386 merge patch to the repo's state, persists it and
    /// emits `RepoStateChanged`. A changed base override rescans the repo
    /// (priority scan).
    pub fn update_repo_state(
        &self,
        id: RepoId,
        patch: serde_json::Value,
    ) -> Result<RepoState, RepoStateError> {
        let (handle, state) = {
            let repos = lock(&self.inner.repos);
            let e = repos.get(&id).ok_or(RepoStateError::UnknownId(id))?;
            (e.handle.clone(), e.state.clone())
        };
        let next = {
            let mut current = lock(&state);
            let next = update_repo_state(&self.inner.data_dir, id, &current, patch)?;
            *current = next.clone();
            next
        };
        handle.state_changed(next.clone());
        self.inner.emit(CoreEvent::RepoStateChanged {
            repo_id: id,
            state: next.clone(),
        });
        Ok(next)
    }

    /// Gives the repo's waiting scans priority and publishes the selection.
    pub fn set_selected_repo(&self, id: Option<RepoId>) {
        self.inner.ctx.limiter.set_selected(id);
        self.inner.selected.send_replace(id);
    }

    /// The selected repo, updated by [`Self::set_selected_repo`].
    pub fn subscribe_selected(&self) -> watch::Receiver<Option<RepoId>> {
        self.inner.selected.subscribe()
    }

    /// Cancels the repo's running job if it has this id (see
    /// [`RepoHandle::cancel`]). `RunError::RepoRemoved` for an unknown repo.
    pub fn cancel_git_job(&self, repo_id: RepoId, job_id: JobId) -> Result<(), RunError> {
        let handle = self.handle(repo_id).ok_or(RunError::RepoRemoved)?;
        handle.cancel(job_id);
        Ok(())
    }

    /// The repo's actor handle, for `run_git` and `query`.
    ///
    /// [`Self::locate_repo`] and [`Self::remove_repo`] stop the actor, which
    /// invalidates its handles (their calls fail with
    /// `RunError::RepoRemoved`). Look the handle up per command; do not
    /// cache it across commands.
    pub fn handle(&self, id: RepoId) -> Option<RepoHandle> {
        lock(&self.inner.repos).get(&id).map(|e| e.handle.clone())
    }

    /// Reconciles (priority full scan) every repo.
    pub fn reconcile_all(&self) {
        self.inner.reconcile_all();
    }

    /// Fires once per detected wake from sleep.
    pub fn subscribe_wake(&self) -> broadcast::Receiver<()> {
        self.inner.wake.subscribe()
    }

    /// Stops the wake task and every actor (each flushes its activity time).
    /// Idempotent. Other calls after it start no actor.
    pub async fn shutdown(&self) {
        self.inner.closed.store(true, Ordering::SeqCst);
        let task = lock(&self.wake_task).take();
        if let Some(task) = task {
            task.abort();
        }
        let entries = std::mem::take(&mut *lock(&self.inner.repos));
        let mut stopping = JoinSet::new();
        for (_, e) in entries {
            stopping.spawn(async move { e.handle.shutdown().await });
        }
        while stopping.join_next().await.is_some() {}
    }

    /// Takes the repo's actor out of the map and waits until it stopped.
    fn stop_actor(&self, id: RepoId) -> Option<Entry> {
        let entry = lock(&self.inner.repos).remove(&id);
        // It may not have asked for its first slot yet.
        self.inner.ctx.limiter.cancel_reservation(id);
        if let Some(e) = &entry {
            self.inner.rt.block_on(e.handle.shutdown());
        }
        entry
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        // Actors stop on their own once their handles (in `inner`) drop.
        if let Some(task) = lock(&self.wake_task).take() {
            task.abort();
        }
    }
}

impl Inner {
    fn emit(&self, e: CoreEvent) {
        self.ctx.sink.emit(e);
    }

    /// Spawns the repo's actor (first snapshot `prev_version + 1`) unless
    /// the core shut down. Callable from any thread.
    fn spawn_actor(&self, info: RepoInfo, state: SharedRepoState, prev_version: u64) {
        let mut repos = lock(&self.repos);
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let _context = self.rt.enter();
        let handle =
            RepoHandle::spawn_after(self.ctx.clone(), info.clone(), state.clone(), prev_version);
        repos.insert(
            info.id,
            Entry {
                info,
                handle,
                state,
            },
        );
    }

    fn reconcile_all(&self) {
        for e in lock(&self.repos).values() {
            e.handle.reconcile();
        }
    }

    /// Reconciles repos whose root existence disagrees with their snapshot:
    /// back after `FolderMissing`, or gone without the watcher reporting it.
    /// A root that cannot be stat'ed (EACCES/EPERM, e.g. denied by macOS
    /// privacy settings) is neither: it is left alone, or an inaccessible
    /// repo would be rescanned every tick. Stats every root: run it on the
    /// blocking pool.
    fn recheck_roots(&self) {
        let entries: Vec<Entry> = lock(&self.repos).values().cloned().collect();
        for e in entries {
            let missing = is_folder_missing(&e.handle.current());
            let disagrees = match e.info.root.try_exists() {
                Ok(exists) => missing == exists,
                Err(_) => false,
            };
            if disagrees {
                e.handle.reconcile();
            }
        }
    }
}

fn is_folder_missing(s: &RepoSnapshot) -> bool {
    matches!(
        s.status,
        SnapshotStatus::Error {
            kind: ErrorKind::FolderMissing,
            ..
        }
    )
}

/// True when more wall-clock time than monotonic time passed between two
/// ticks, by more than `gap`: the machine slept. `wall` is `None` when the
/// wall clock went backwards (not a wake).
fn is_wake(wall: Option<Duration>, mono: Duration, gap: Duration) -> bool {
    wall.is_some_and(|wall| wall.saturating_sub(mono) > gap)
}

async fn wake_loop(inner: Arc<Inner>, clock: WallClock) {
    let tuning = inner.ctx.tuning;
    let mut ticks = tokio::time::interval(tuning.wake_tick);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick completes at once.
    ticks.tick().await;
    let mut last_wall = clock();
    let mut last_mono = Instant::now();
    loop {
        ticks.tick().await;
        let wall = clock();
        let mono = Instant::now();
        let woke = is_wake(
            wall.duration_since(last_wall).ok(),
            mono - last_mono,
            tuning.wake_gap,
        );
        (last_wall, last_mono) = (wall, mono);
        if woke {
            // No subscriber is fine.
            let _ = inner.wake.send(());
            inner.reconcile_all();
        } else {
            let inner = inner.clone();
            // A failed check is retried next tick.
            let _ = tokio::task::spawn_blocking(move || inner.recheck_roots()).await;
        }
    }
}

// Plan 1c shares the core across Tauri command threads.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Core>();
};

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: Duration = Duration::from_secs(30);

    #[test]
    fn no_gap_is_not_a_wake() {
        let tick = Duration::from_secs(5);
        assert!(!is_wake(Some(tick), tick, GAP));
        // Scheduling jitter.
        assert!(!is_wake(Some(Duration::from_secs(7)), tick, GAP));
    }

    #[test]
    fn gap_over_threshold_is_a_wake() {
        let mono = Duration::from_secs(5);
        assert!(is_wake(Some(Duration::from_secs(36)), mono, GAP));
        assert!(!is_wake(Some(Duration::from_secs(35)), mono, GAP));
    }

    #[test]
    fn clock_going_back_is_not_a_wake() {
        assert!(!is_wake(None, Duration::from_secs(5), GAP));
        // Monotonic ahead of wall clock (clock slewed back): no underflow.
        assert!(!is_wake(
            Some(Duration::from_secs(1)),
            Duration::from_secs(5),
            GAP
        ));
    }
}
