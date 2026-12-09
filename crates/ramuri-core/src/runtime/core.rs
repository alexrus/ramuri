//! The Core facade: owns the registry, settings, per-repo state and one actor
//! per repo (spec: Repo registry, Watching and scanning, Settings and per-repo
//! state). Plan 1c binds its methods 1:1 to Tauri commands.
//!
//! Calling convention: [`Core`] is `Send + Sync` and shared as `Arc<Core>`.
//! Its methods take `&self` and are synchronous: some run git (adding or
//! locating a repo) or wait for an actor to stop (removing a repo). Call them
//! from a blocking context (`spawn_blocking` or a thread outside the
//! runtime), never from inside an async task. Only [`Core::shutdown`] and
//! the Docker methods that run `docker` ([`Core::container_action`],
//! [`Core::group_action`], [`Core::container_details`],
//! [`Core::container_stats`]) are `async`.
//!
//! Wake detector (plan's call): a task ticks every [`Tuning::wake_tick`] and
//! compares the wall-clock time that passed with the monotonic time that
//! passed. The monotonic clock stops while the Mac sleeps, so a gap larger
//! than [`Tuning::wake_gap`] means the machine woke up: subscribers of
//! [`Core::subscribe_wake`] get `()` and every repo is reconciled. The same
//! tick reconciles repos whose root came back after `FolderMissing`, and
//! repos whose root vanished without the watcher reporting it.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, SystemTime};

use tokio::runtime::Handle;
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::activity::RepoActivity;
use crate::agents::focus::{focus_action, run_focus};
use crate::agents::locate::{locate, MacProcTable};
use crate::agents::{
    claude_md,
    codex_install::{self, codex_events_dir},
    effective_claude_dirs, install as agent_install, resume_command_for, AgentDetail, AgentList,
    AgentState, AgentTool, Agents, AgentsConfig, HooksDirStatus, HooksPreview, HooksStatus,
};
use crate::branch_ops::{self, SwitchError, SwitchMode};
use crate::branch_view::groups::FileGroupMatcher;
use crate::details::DetailsCache;
use crate::docker::{
    counts_as_running, ContainerAction, ContainerDetails, ContainerKey, ContainerList,
    ContainerStats, Containers, DockerConfig, DockerError, GroupAction, LogRange, LogStreamId,
    LogTarget,
};
use crate::editor::{
    default_app_dirs, detect_with, editor_argv, resolve_known, spawn_detached, EditorError,
    KnownEditor,
};
use crate::env::{resolve_login_env, EnvError, ProcEnv};
use crate::generator::detect::{detect, GeneratorAvailability};
use crate::generator::run::GenRegistry;
use crate::github::host::{CoreGitHubHost, GitHubTee};
use crate::github::service::{GitHubConfig, GitHubHandle, GitHubService, PollTarget};
use crate::ids::{RepoId, TerminalId};
use crate::providers::{
    AgentProvider, ContainerProvider, NoAgents, NoContainers, NoTerminals, TerminalList,
    TerminalProvider,
};
use crate::queries::{check_name, worktree_files, NameCheck, WorktreeFiles};
use crate::registry::{AddResult, Registry, RegistryError, RepoInfo};
use crate::remote::autofetch::{self, AutoFetch, AutoFetchHandle, AutoFetchInput, CoreHost};
use crate::remote::{self, OpError};
use crate::repo_state::{load_repo_state, update_repo_state, FetchFailure, LastFetch, RepoState};
use crate::runtime::activity::{ActivityHandle, ActivityService, RepoActivityEntry};
use crate::runtime::actor::{lock, ActorCtx, ComposeHook, RepoHandle, ScanFn, SharedRepoState};
use crate::runtime::clock::{Clock, SystemClock};
use crate::runtime::events::{
    CoreEvent, ErrorKind, EventSink, JobId, JobKind, RepoSnapshot, SnapshotStatus,
};
use crate::runtime::limiter::ScanLimiter;
use crate::runtime::query::Versioned;
use crate::runtime::runner::{RunError, RunOpts, WriteLocks};
use crate::runtime::tuning::Tuning;
use crate::runtime::watch::ComposeFs;
use crate::runtime::worktrees::{plan_reconcile, LinkedList, WorktreeTee};
use crate::settings::{load_settings, update_settings, ExternalEditor, Settings, SettingsError};
use crate::snapshot::{scan_repo, LinkedWorktree};
use crate::terminals::{
    OutputSink, RunningProcess, TerminalBuffer, TerminalCommand, TerminalError, Terminals,
    TerminalsConfig,
};
use crate::worktree_add::{add_args, ensure_excluded, worktree_folder, NewWorktree};

/// Capacity of the wake broadcast; a lagging subscriber only misses wakes.
const WAKE_CHANNEL_CAPACITY: usize = 16;

/// Shutdown waits for generator kills this much past the cancel grace.
const GENERATOR_SHUTDOWN_MARGIN: Duration = Duration::from_millis(500);

/// Wall clock used by the wake detector.
pub type WallClock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// Moves a file to the Trash (branch-view discard). Tests inject a recording one.
pub type TrashFn = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// Knobs for [`Core::start_with`]; `Default` is what [`Core::start`] uses.
#[derive(Clone)]
pub struct CoreOptions {
    pub tuning: Tuning,
    /// Defaults to [`scan_repo`].
    pub scan_fn: ScanFn,
    /// Defaults to [`SystemTime::now`]. Tests inject a clock jump.
    pub wall_clock: WallClock,
    /// Drives activity (timer, manual activate / deactivate times).
    /// Defaults to [`SystemClock`].
    pub clock: Arc<dyn Clock>,
    /// Terminal provider used when `terminals_config` is `None`. Defaults
    /// to [`NoTerminals`]: no terminals unless `terminals_config` is set
    /// (tests inject fakes here).
    pub terminals: Arc<dyn TerminalProvider>,
    /// Builds the [`Terminals`] service (and uses it as the provider).
    /// `None` (the default): no service, the terminal methods return
    /// [`TerminalError::Unavailable`]. [`Core::start`] passes
    /// `Some(TerminalsConfig::default())`.
    pub terminals_config: Option<TerminalsConfig>,
    /// Agent provider used when `agents_config` is `None`. Defaults to
    /// [`NoAgents`] (tests inject fakes here).
    pub agents: Arc<dyn AgentProvider>,
    /// Builds the [`Agents`] service (and uses it as the provider).
    /// `None` (the default): no service, the agent methods behave as empty.
    /// [`Core::start`] passes `Some(AgentsConfig::from_env(..))`.
    pub agents_config: Option<AgentsConfig>,
    /// The GitHub service (spec 5). `None` (the default): no service, no
    /// `gh`, and the GitHub methods return the signed-out shape.
    /// [`Core::start`] passes `Some(GitHubConfig::default())`.
    pub github: Option<GitHubConfig>,
    /// Container provider used when `docker` is `None`. Defaults to
    /// [`NoContainers`] (tests inject fakes here).
    pub containers: Arc<dyn ContainerProvider>,
    /// Builds the [`Containers`] service (and uses it as the provider).
    /// `None` (the default): no service, the container methods return
    /// [`DockerError::NotAvailable`]. [`Core::start`] passes
    /// `Some(DockerConfig::default())`.
    pub docker: Option<DockerConfig>,
    /// Defaults to the macOS Trash ([`trash::delete`]).
    pub trash: TrashFn,
    /// Applications dirs searched for editor bundles. Defaults to
    /// `/Applications` and `~/Applications`.
    pub editor_app_dirs: Vec<PathBuf>,
    /// Test hook: use this process environment instead of resolving the
    /// login shell's. `None` resolves it.
    pub env: Option<ProcEnv>,
}

impl Default for CoreOptions {
    fn default() -> Self {
        CoreOptions {
            tuning: Tuning::default(),
            scan_fn: scan_repo,
            wall_clock: Arc::new(SystemTime::now),
            clock: Arc::new(SystemClock),
            terminals: Arc::new(NoTerminals),
            terminals_config: None,
            agents: Arc::new(NoAgents),
            agents_config: None,
            github: None,
            containers: Arc::new(NoContainers),
            docker: None,
            trash: Arc::new(|path: &Path| trash::delete(path).map_err(io::Error::other)),
            editor_app_dirs: default_app_dirs(),
            env: None,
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

/// Errors from [`Core::remove_worktree`] and [`Core::add_worktree`].
#[derive(Debug, thiserror::Error)]
pub enum WorktreeError {
    #[error("unknown repo id")]
    UnknownId,
    #[error("this entry is not a linked worktree")]
    NotAWorktree,
    #[error("worktrees can only be created from a main checkout")]
    NotMainCheckout,
    #[error("the worktree has uncommitted changes")]
    HasChanges,
    #[error("a terminal of the worktree is running a process")]
    TerminalRunning,
    #[error("the worktree is locked; unlock it first")]
    Locked,
    #[error(transparent)]
    Git(#[from] RunError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// One running repo.
#[derive(Clone)]
struct Entry {
    info: RepoInfo,
    handle: RepoHandle,
    state: SharedRepoState,
}

/// State shared by the facade and its wake task.
pub(crate) struct Inner {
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
    activity: ActivityHandle,
    clock: Arc<dyn Clock>,
    terminals: Arc<dyn TerminalProvider>,
    /// The terminal service, when [`CoreOptions::terminals_config`] is set
    /// (then also `terminals`).
    terminal_service: Option<Arc<Terminals>>,
    containers: Arc<dyn ContainerProvider>,
    /// The Docker service, when [`CoreOptions::docker`] is set (then also
    /// `containers`).
    container_service: Option<Arc<Containers>>,
    agents: Arc<dyn AgentProvider>,
    /// The agents service, when [`CoreOptions::agents_config`] is set (then
    /// also `agents`).
    agent_service: Option<Arc<Agents>>,
    /// Serializes hook install and remove (they share a temp file name).
    agent_hooks_lock: Mutex<()>,
    /// Serializes `deactivate_repo` with `open_terminal_with`, for all repos:
    /// no terminal can open between the close and the state write.
    terminal_gate: Mutex<()>,
    /// Set right after spawn when [`CoreOptions::github`] is given.
    github: OnceLock<GitHubHandle>,
    trash: TrashFn,
    editor_app_dirs: Vec<PathBuf>,
    /// Running commit message generations, one per repo.
    generators: Arc<GenRegistry>,
    /// Generator CLIs found at start or by the last refresh.
    generators_found: Mutex<GeneratorAvailability>,
    /// Set by `shutdown`: no actor starts after it.
    closed: AtomicBool,
    /// Per-repo details caches (stats counts); dropped with the repo.
    details: Mutex<DetailsCache>,
}

/// The core facade. See the module docs for the calling convention.
pub struct Core {
    inner: Arc<Inner>,
    wake_task: Mutex<Option<JoinHandle<()>>>,
    /// Reconciles child entries from the parents' linked worktree lists.
    reconcile_task: Mutex<Option<JoinHandle<()>>>,
    autofetch: AutoFetchHandle,
}

impl Core {
    /// [`Core::start_with`] with default options plus the GitHub service.
    pub fn start(
        data_dir: PathBuf,
        sink: Arc<dyn EventSink>,
        selected: Option<RepoId>,
    ) -> Result<Core, StartError> {
        let options = CoreOptions {
            agents_config: Some(AgentsConfig::from_process(&data_dir)),
            github: Some(GitHubConfig::default()),
            terminals_config: Some(TerminalsConfig::default()),
            docker: Some(DockerConfig::default()),
            ..CoreOptions::default()
        };
        Core::start_with(data_dir, sink, selected, options)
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
        let resolved = match options.env.clone() {
            Some(env) => Ok(env),
            None => resolve_login_env(),
        };
        let env = match resolved {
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
        let generators_found = detect(&env);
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
        // States are loaded before the activity service starts, so it knows
        // every repo's manual times from the first moment.
        let states: Vec<(RepoInfo, SharedRepoState)> = repos
            .into_iter()
            .map(|info| {
                let state = load_repo_state(&data_dir, info.id);
                (info, Arc::new(Mutex::new(state)))
            })
            .collect();
        let wake = broadcast::channel(WAKE_CHANNEL_CAPACITY).0;
        // Terminal events go straight to the app sink: nothing tees them.
        let terminal_service = options
            .terminals_config
            .clone()
            .map(|cfg| Terminals::new(cfg, env.clone(), &data_dir, sink.clone()));
        let terminals: Arc<dyn TerminalProvider> = match &terminal_service {
            Some(t) => t.clone(),
            None => options.terminals.clone(),
        };
        // Container events also go straight to the app sink.
        let container_service = options.docker.clone().map(|cfg| {
            let _context = rt.enter();
            let service = Containers::new(cfg, env.clone(), sink.clone());
            service.set_discovery(settings.docker_show_compose_files);
            service
        });
        // Weak: actors must not keep the service alive.
        let compose_hook: Option<ComposeHook> = container_service.as_ref().map(|service| {
            let weak = Arc::downgrade(service);
            Arc::new(move |repo: RepoId, change: ComposeFs| {
                if let Some(service) = weak.upgrade() {
                    match change {
                        ComposeFs::Changed => service.rediscover(repo),
                        ComposeFs::Gone => service.prune_discovered(repo),
                    }
                }
            }) as ComposeHook
        });
        let containers: Arc<dyn ContainerProvider> = match &container_service {
            Some(c) => c.clone(),
            None => options.containers.clone(),
        };
        // Agent events also go straight to the app sink.
        let agent_service = options.agents_config.clone().map(|mut cfg| {
            cfg.notify_cache_expiring = settings.agents_notify_cache_expiring;
            cfg.notify_waiting = settings.agents_notify_waiting;
            let _context = rt.enter();
            let service = Agents::new(cfg, options.clock.clone(), sink.clone());
            service.set_claude_dirs(effective_agent_dirs(&service, &settings.agents_claude_dirs));
            service.set_codex_dirs(effective_codex_dirs(&service, &settings.agents_codex_dirs));
            sync_hooks_status(&service);
            service
        });
        let agents: Arc<dyn AgentProvider> = match &agent_service {
            Some(a) => a.clone(),
            None => options.agents.clone(),
        };
        let (activity, tee) = ActivityService::spawn(
            options.clock.clone(),
            sink,
            terminals.clone(),
            containers.clone(),
            agents.clone(),
            states
                .iter()
                .map(|(info, state)| (info.id, info.parent, lock(state).clone(), None))
                .collect(),
            settings.activity_window_days,
            wake.subscribe(),
        );
        // Runner events go GitHubTee -> ActivityTee -> app sink; the
        // service sees only finished git jobs.
        let tee: Arc<dyn EventSink> = Arc::new(tee);
        let (actor_sink, github_jobs) = match options.github {
            Some(_) => {
                let (tx, rx) = mpsc::unbounded_channel();
                let gh_tee: Arc<dyn EventSink> = Arc::new(GitHubTee {
                    inner: tee.clone(),
                    tx,
                });
                (gh_tee, Some(rx))
            }
            None => (tee.clone(), None),
        };
        // Snapshots then go WorktreeTee -> (GitHubTee ->) ActivityTee: the
        // reconcile task sees every parent's fresh linked worktree list.
        let (linked_tx, linked_rx) = mpsc::unbounded_channel();
        let actor_sink: Arc<dyn EventSink> = Arc::new(WorktreeTee {
            inner: actor_sink,
            tx: linked_tx,
        });
        let registered: Vec<RepoInfo> = states.iter().map(|(info, _)| info.clone()).collect();
        let ctx = ActorCtx {
            env,
            data_dir: data_dir.clone(),
            limiter,
            sink: actor_sink,
            tuning: options.tuning,
            scan_fn: options.scan_fn,
            write_locks: Arc::new(WriteLocks::default()),
            compose_hook,
        };
        let inner = Arc::new(Inner {
            rt: rt.clone(),
            data_dir,
            ctx,
            registry: Mutex::new(registry),
            settings: Mutex::new(settings),
            repos: Mutex::new(BTreeMap::new()),
            selected: watch::channel(selected).0,
            wake,
            activity,
            clock: options.clock,
            terminals,
            terminal_service,
            containers,
            container_service,
            agents,
            agent_service,
            agent_hooks_lock: Mutex::new(()),
            terminal_gate: Mutex::new(()),
            github: OnceLock::new(),
            trash: options.trash,
            editor_app_dirs: options.editor_app_dirs,
            generators: Arc::new(GenRegistry::default()),
            generators_found: Mutex::new(generators_found),
            closed: AtomicBool::new(false),
            details: Mutex::new(DetailsCache::default()),
        });

        // The selected repo first, so its first snapshot also goes out first.
        let (first, rest): (Vec<_>, Vec<_>) = states
            .into_iter()
            .partition(|(r, _)| Some(r.id) == selected_known);
        for (info, state) in first.into_iter().chain(rest) {
            inner.spawn_actor(info, state, 0);
        }
        inner.set_service_repos(&registered);

        let wake_task = rt.spawn(wake_loop(inner.clone(), options.wall_clock));
        let reconcile_task = rt.spawn(reconcile_loop(Arc::downgrade(&inner), linked_rx));
        let autofetch = {
            let _context = rt.enter();
            AutoFetch::spawn(
                inner.clock.clone(),
                Arc::new(CoreHost(Arc::downgrade(&inner))),
                inner.activity.subscribe(),
                inner.wake.subscribe(),
            )
        };
        if let (Some(cfg), Some(jobs)) = (options.github, github_jobs) {
            let _context = rt.enter();
            let handle = GitHubService::spawn(
                cfg,
                Arc::new(CoreGitHubHost(Arc::downgrade(&inner))),
                inner.clock.clone(),
                tee,
                inner.wake.subscribe(),
                inner.selected.subscribe(),
                inner.activity.subscribe(),
                jobs,
            );
            // Fresh `OnceLock`: always empty here.
            let _ = inner.github.set(handle);
        }
        let core = Core {
            inner,
            wake_task: Mutex::new(Some(wake_task)),
            reconcile_task: Mutex::new(Some(reconcile_task)),
            autofetch,
        };
        core.fill_unset_editor();
        Ok(core)
    }

    /// Never-set editor: take the first detected known editor, else store
    /// an explicit `None` so detection runs only once.
    fn fill_unset_editor(&self) {
        if self.get_settings().external_editor.is_some() {
            return;
        }
        let first = self.detect_editors().into_iter().find(|e| e.found);
        let editor = first.map_or(ExternalEditor::None, |e| ExternalEditor::Known { id: e.id });
        // A failed write leaves it unset; the next start retries.
        let value = serde_json::json!(editor);
        if let Err(e) = self.update_settings(serde_json::json!({ "externalEditor": value })) {
            eprintln!("could not store the detected external editor: {e}");
        }
    }

    /// The known editors and whether each is installed (stats only).
    pub fn detect_editors(&self) -> Vec<KnownEditor> {
        let inner = &self.inner;
        detect_with(&inner.ctx.env, &inner.editor_app_dirs)
            .into_iter()
            .map(|(e, _)| e)
            .collect()
    }

    /// Opens `path` (relative to the repo root) in the configured editor,
    /// detached. `Spawn` for an unknown repo.
    pub fn open_in_editor(&self, id: RepoId, path: &Path) -> Result<(), EditorError> {
        if !path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(EditorError::Spawn("Path outside repository".into()));
        }
        let root = lock(&self.inner.repos)
            .get(&id)
            .map(|e| e.info.root.clone())
            .ok_or_else(|| EditorError::Spawn("Repository not found".into()))?;
        if !crate::repo_path::resolves_inside(&root, path) {
            return Err(EditorError::Spawn("Path outside repository".into()));
        }
        let editor = self
            .get_settings()
            .external_editor
            .unwrap_or(ExternalEditor::None);
        let env = &self.inner.ctx.env;
        let resolved = match &editor {
            ExternalEditor::Known { id } => resolve_known(env, &self.inner.editor_app_dirs, id),
            _ => None,
        };
        let argv = editor_argv(&editor, resolved.as_deref(), &root.join(path))?;
        spawn_detached(env, &root, &argv)
    }

    /// Adds every path that resolves to a new work tree (runs git) and
    /// starts its actor. Each added repo is manually activated
    /// (`manualActivatedAt = now`, emitted as `RepoStateChanged` before its
    /// actor starts). Emits `ReposAdded`, then `ReposChanged` when
    /// something was added.
    ///
    /// A new actor's first snapshot may be emitted before `ReposAdded` and
    /// `ReposChanged`: the UI should accept snapshots for ids it does not
    /// know yet, or call [`Self::get_snapshots`] on `ReposChanged`.
    pub fn add_repos(&self, paths: &[PathBuf]) -> AddResult {
        let mut registry = lock(&self.inner.registry);
        let result = registry.add_repos(paths);
        let now = self.inner.clock.now();
        for info in &result.added {
            let loaded = load_repo_state(&self.inner.data_dir, info.id);
            let patch = serde_json::json!({ "manualActivatedAt": rfc3339(now) });
            let state = update_repo_state(&self.inner.data_dir, info.id, &loaded, patch)
                .unwrap_or_else(|err| {
                    // Not persisted: still active for this run.
                    eprintln!("Ramuri: failed to persist repo {} state: {err}", info.id);
                    RepoState {
                        manual_activated_at: Some(now),
                        ..loaded
                    }
                });
            self.inner.emit(CoreEvent::RepoStateChanged {
                repo_id: info.id,
                state: state.clone(),
            });
            self.inner
                .spawn_actor(info.clone(), Arc::new(Mutex::new(state)), 0);
        }
        let list = registry.list_repos();
        drop(registry);
        self.inner.set_service_repos(&list);
        self.inner.emit(CoreEvent::ReposAdded(result.clone()));
        if !result.added.is_empty() {
            self.inner.emit(CoreEvent::ReposChanged(list));
        }
        result
    }

    /// Removes every child entry of the repo first, then the repo itself:
    /// each one's terminals are closed, its actor stopped (flushing its
    /// activity), then it is dropped from the registry, which deletes
    /// `repos/<id>/`. Emits `ReposChanged`. A child that fails to go stops
    /// the removal with its error; children already removed stay removed
    /// (they come back with the parent's next scan).
    pub fn remove_repo(&self, id: RepoId) -> Result<(), RegistryError> {
        let mut registry = lock(&self.inner.registry);
        if registry.get(id).is_none() {
            return Err(RegistryError::UnknownId(id));
        }
        let children = registry.children_of(id);
        let result = children
            .iter()
            .map(|c| c.id)
            .chain([id])
            .try_for_each(|r| self.inner.remove_entry(&mut registry, r));
        let list = registry.list_repos();
        drop(registry);
        self.inner.set_service_repos(&list);
        self.inner.emit(CoreEvent::ReposChanged(list));
        result
    }

    /// Re-points repo `id` at `path` (same repository; runs git) and
    /// restarts its actor on the new root. Snapshot versions keep growing.
    /// Emits `ReposChanged`.
    pub fn locate_repo(&self, id: RepoId, path: &Path) -> Result<RepoInfo, RegistryError> {
        let mut registry = lock(&self.inner.registry);
        let info = registry.locate_repo(id, path)?;
        self.details_cache().forget(id);
        let (state, version) = match self.inner.stop_actor(id) {
            Some(e) => (e.state, e.handle.current().version),
            None => (
                Arc::new(Mutex::new(load_repo_state(&self.inner.data_dir, id))),
                0,
            ),
        };
        self.inner.spawn_actor(info.clone(), state, version);
        let list = registry.list_repos();
        drop(registry);
        self.inner.set_service_repos(&list);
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
            let discovery_changed =
                next.docker_show_compose_files != current.docker_show_compose_files;
            let claude_dirs_changed = next.agents_claude_dirs != current.agents_claude_dirs;
            let codex_dirs_changed = next.agents_codex_dirs != current.agents_codex_dirs;
            let notify_changed =
                next.agents_notify_cache_expiring != current.agents_notify_cache_expiring;
            let waiting_changed = next.agents_notify_waiting != current.agents_notify_waiting;
            *current = next.clone();
            // Under the settings lock, so concurrent toggles reach the
            // service in the order they were stored (it never takes this lock).
            if discovery_changed {
                if let Some(service) = &self.inner.container_service {
                    service.set_discovery(next.docker_show_compose_files);
                }
            }
            if notify_changed {
                if let Some(service) = &self.inner.agent_service {
                    service.set_notify_cache_expiring(next.agents_notify_cache_expiring);
                }
            }
            if waiting_changed {
                if let Some(service) = &self.inner.agent_service {
                    service.set_notify_waiting(next.agents_notify_waiting);
                }
            }
            if claude_dirs_changed {
                if let Some(service) = &self.inner.agent_service {
                    // Lock order: settings, then hooks (install and remove
                    // take only the hooks lock).
                    let _hooks = lock(&self.inner.agent_hooks_lock);
                    service
                        .set_claude_dirs(effective_agent_dirs(service, &next.agents_claude_dirs));
                    sync_hooks_status(service);
                }
            }
            if codex_dirs_changed {
                if let Some(service) = &self.inner.agent_service {
                    let _hooks = lock(&self.inner.agent_hooks_lock);
                    service.set_codex_dirs(effective_codex_dirs(service, &next.agents_codex_dirs));
                    sync_hooks_status(service);
                }
            }
            next
        };
        self.inner.emit(CoreEvent::SettingsChanged(next.clone()));
        self.autofetch.poke();
        if let Some(gh) = self.github() {
            gh.poke();
        }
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
        let next = self.inner.update_repo_state(id, patch)?;
        self.autofetch.poke();
        Ok(next)
    }

    /// Marks the repo active for the activity window; clears a manual
    /// deactivation.
    pub fn activate_repo(&self, id: RepoId) -> Result<RepoState, RepoStateError> {
        let now = rfc3339(self.inner.clock.now());
        self.update_repo_state(
            id,
            serde_json::json!({ "manualActivatedAt": now, "manualDeactivatedAt": null }),
        )
    }

    /// Closes the repo's terminals and those of its child entries, stops
    /// its running containers (`docker compose -p <project> stop`, in the
    /// background), then marks it deactivated (clearing a manual
    /// activation). The caller confirms running processes and containers
    /// first.
    ///
    /// Holds `terminal_gate` from before the terminals close until the state
    /// is written, so an `open_terminal_with` cannot land in between (it
    /// would be refused or wait). `close_terminals` here is the provider's,
    /// which never calls back into `open_terminal_with`.
    pub fn deactivate_repo(&self, id: RepoId) -> Result<RepoState, RepoStateError> {
        let _gate = lock(&self.inner.terminal_gate);
        if !lock(&self.inner.repos).contains_key(&id) {
            return Err(RepoStateError::UnknownId(id));
        }
        let children = lock(&self.inner.registry).children_of(id);
        self.inner.terminals.close_terminals(id);
        for child in children {
            self.inner.terminals.close_terminals(child.id);
        }
        self.inner.containers.stop_running(id);
        let now = rfc3339(self.inner.clock.now());
        self.update_repo_state(
            id,
            serde_json::json!({ "manualDeactivatedAt": now, "manualActivatedAt": null }),
        )
    }

    /// Every repo's activity, by id (for a window that just opened).
    pub fn get_activity(&self) -> Vec<RepoActivityEntry> {
        self.inner.activity.get_all()
    }

    /// One repo's activity; `None` for an unknown id.
    pub fn activity(&self, id: RepoId) -> Option<RepoActivity> {
        self.inner.activity.get(id)
    }

    /// Every activity change (also emitted as `CoreEvent::RepoActivity`).
    pub fn subscribe_activity(&self) -> broadcast::Receiver<RepoActivityEntry> {
        self.inner.activity.subscribe()
    }

    /// Re-reads the repo from scratch (priority scan), e.g. after the user
    /// asked for a refresh. `RunError::RepoRemoved` for an unknown id.
    pub fn rescan_repo(&self, id: RepoId) -> Result<(), RunError> {
        self.handle(id).ok_or(RunError::RepoRemoved)?.reconcile();
        Ok(())
    }

    /// What auto-fetch reads (test hook).
    #[doc(hidden)]
    pub fn auto_fetch_inputs(&self) -> Vec<AutoFetchInput> {
        self.inner.auto_fetch_inputs()
    }

    /// What the GitHub service reads (test hook).
    #[doc(hidden)]
    pub fn github_targets(&self) -> Vec<PollTarget> {
        self.inner.github_targets()
    }

    /// The details caches, locked.
    pub(crate) fn details_cache(&self) -> MutexGuard<'_, DetailsCache> {
        lock(&self.inner.details)
    }

    pub(crate) fn inner(&self) -> &Arc<Inner> {
        &self.inner
    }

    /// The GitHub service; `None` without [`CoreOptions::github`].
    pub(crate) fn github(&self) -> Option<&GitHubHandle> {
        self.inner.github.get()
    }

    /// Runs a future to completion on the core's runtime (blocking threads only).
    pub(crate) fn block_on<F: std::future::Future>(&self, f: F) -> F::Output {
        self.inner.rt.block_on(f)
    }

    /// The login env used for every git child and generator CLI.
    pub(crate) fn env(&self) -> &crate::env::ProcEnv {
        &self.inner.ctx.env
    }

    /// Moves a file to the Trash (injected through [`CoreOptions::trash`]).
    pub(crate) fn trash(&self) -> TrashFn {
        self.inner.trash.clone()
    }

    /// The event sink (the activity tee), for events emitted outside actors.
    pub(crate) fn sink(&self) -> Arc<dyn EventSink> {
        self.inner.ctx.sink.clone()
    }

    pub(crate) fn tuning(&self) -> Tuning {
        self.inner.ctx.tuning
    }

    /// Enters the core's runtime, for spawning tasks from a blocking thread.
    pub(crate) fn enter_runtime(&self) -> tokio::runtime::EnterGuard<'_> {
        self.inner.rt.enter()
    }

    /// The running commit message generations.
    pub(crate) fn gen_registry(&self) -> Arc<GenRegistry> {
        self.inner.generators.clone()
    }

    pub(crate) fn generators_cached(&self) -> GeneratorAvailability {
        lock(&self.inner.generators_found).clone()
    }

    pub(crate) fn set_generators_cached(&self, found: GeneratorAvailability) {
        *lock(&self.inner.generators_found) = found;
    }

    /// A copy of the current settings.
    pub(crate) fn settings_now(&self) -> Settings {
        lock(&self.inner.settings).clone()
    }

    /// The work tree's changed files (query through the repo's actor).
    /// Git failures surface as `RunError::Spawn`.
    pub fn get_worktree_files(&self, id: RepoId) -> Result<Versioned<WorktreeFiles>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let matcher = FileGroupMatcher::new(&self.settings_now().file_groups);
        let got = self.block_on(h.query(move |ctx| worktree_files(ctx, &matcher)))?;
        let files = got.value.map_err(RunError::Spawn)?;
        Ok(Versioned {
            version: got.version,
            value: files,
        })
    }

    /// Validates a new branch name (query through the repo's actor).
    pub fn check_branch_name(&self, id: RepoId, name: &str) -> Result<NameCheck, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let name = name.to_owned();
        let got = self
            .inner
            .rt
            .block_on(h.query(move |ctx| check_name(ctx, &name)))?;
        got.value.map_err(RunError::Spawn)
    }

    /// Switches to branch `name`; see [`crate::branch_ops`].
    pub fn switch_branch(
        &self,
        id: RepoId,
        name: &str,
        mode: SwitchMode,
    ) -> Result<(), SwitchError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.inner
            .rt
            .block_on(branch_ops::switch_branch(&h, name, mode))
    }

    /// Checks out `<remote>/<name>` as local branch `local_name`, tracking
    /// it; see [`crate::branch_ops::checkout_remote`].
    pub fn checkout_remote_branch(
        &self,
        id: RepoId,
        remote: &str,
        name: &str,
        local_name: &str,
        mode: SwitchMode,
    ) -> Result<(), SwitchError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.inner.rt.block_on(branch_ops::checkout_remote(
            &h, remote, name, local_name, mode,
        ))
    }

    /// Creates branch `name` (from `from`, or the active branch) and
    /// switches to it; see [`crate::branch_ops`].
    pub fn create_branch(
        &self,
        id: RepoId,
        name: &str,
        from: Option<String>,
        mode: SwitchMode,
    ) -> Result<(), SwitchError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.inner
            .rt
            .block_on(branch_ops::create_branch(&h, name, from.as_deref(), mode))
    }

    /// What deleting `branch` would lose; see [`branch_ops::delete_impact`].
    pub fn get_delete_impact(
        &self,
        id: RepoId,
        branch: &str,
        also_remote: bool,
    ) -> Result<Versioned<branch_ops::DeleteImpact>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let data = h.current().data;
        let base = data
            .as_ref()
            .and_then(|d| d.base.as_ref().map(|b| b.name.clone()));
        let merged_into_base = data
            .as_ref()
            .and_then(|d| d.local_branches.iter().find(|b| b.name == branch))
            .is_some_and(|b| b.merged_into_base);
        let b = branch.to_owned();
        let got = self.inner.rt.block_on(h.query(move |ctx| {
            let lost = branch_ops::delete_impact(ctx, &b, base.as_deref(), also_remote)?;
            let origin_exists = ctx
                .env
                .git_read(ctx.root)
                .args(["show-ref", "--verify", "-q"])
                .arg(format!("refs/remotes/origin/{b}"))
                .status()?
                .success();
            io::Result::Ok((lost, origin_exists))
        }))?;
        let (lost_commits, origin_exists) = got.value.map_err(RunError::Spawn)?;
        Ok(Versioned {
            version: got.version,
            value: branch_ops::DeleteImpact {
                lost_commits,
                merged_into_base,
                origin_exists,
            },
        })
    }

    /// Deletes `branch`, and `origin`'s copy when `also_remote`; see
    /// [`branch_ops::delete_branch`].
    pub fn delete_branch(
        &self,
        id: RepoId,
        branch: &str,
        also_remote: bool,
    ) -> Result<branch_ops::DeleteResult, crate::remote::OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.inner
            .rt
            .block_on(branch_ops::delete_branch(&h, branch, also_remote))
    }

    /// Renames the local `branch` to `new_name`; nothing on the remote. A
    /// base override naming `branch` follows it, so the base stays put.
    pub fn rename_branch(
        &self,
        id: RepoId,
        branch: &str,
        new_name: &str,
    ) -> Result<(), crate::remote::OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.inner
            .rt
            .block_on(branch_ops::rename_branch(&h, branch, new_name))?;
        let overridden = self
            .get_repo_state(id)
            .is_some_and(|s| s.base_override.as_deref() == Some(branch));
        if overridden {
            // The rename itself succeeded; a failed state write only leaves
            // the old override behind, as before this feature.
            let _ = self.update_repo_state(id, serde_json::json!({ "baseOverride": new_name }));
        }
        Ok(())
    }

    /// Removes linked worktree `child`: its folder goes to the Trash
    /// ([`CoreOptions::trash`]), then `git worktree prune` drops its record,
    /// both in one job on the parent's write runner. Refused while a terminal
    /// of the child runs a process, while it has staged, unstaged, untracked
    /// or conflicted files (ignored files do not count and go to the Trash
    /// with the folder), or while it is locked. Idle terminals are closed
    /// after the folder is gone. The child entry goes when the parent rescans.
    pub fn remove_worktree(&self, child: RepoId) -> Result<(), WorktreeError> {
        let info = lock(&self.inner.registry)
            .get(child)
            .cloned()
            .ok_or(WorktreeError::UnknownId)?;
        let parent = info.parent.ok_or(WorktreeError::NotAWorktree)?;
        let parent_handle = self
            .handle(parent)
            .ok_or(WorktreeError::Git(RunError::RepoRemoved))?;
        if self.inner.terminals.running(child) {
            return Err(WorktreeError::TerminalRunning);
        }
        // Without a snapshot yet the folder still goes to the Trash, so
        // nothing is lost.
        let counts = self
            .handle(child)
            .and_then(|h| h.current().data)
            .map(|d| d.worktree);
        if counts.is_some_and(|c| c.staged + c.unstaged + c.untracked + c.conflicted > 0) {
            return Err(WorktreeError::HasChanges);
        }
        // `git worktree prune` skips a locked worktree's record, so a locked
        // one is refused here, as `git worktree remove` would.
        let repo = gix::open(&info.root).map_err(std::io::Error::other)?;
        if repo.git_dir() == repo.common_dir() {
            return Err(WorktreeError::NotAWorktree);
        }
        if repo.git_dir().join("locked").exists() {
            return Err(WorktreeError::Locked);
        }
        let root = info.root.clone();
        let trash = self.trash();
        let job = parent_handle.run_local_git(move |g| {
            trash(&root)?;
            g.git(vec!["worktree".into(), "prune".into()], &RunOpts::default())
        });
        let out = self.inner.rt.block_on(job)?;
        // Only after the folder is gone: a refused remove keeps the terminals.
        self.inner.terminals.close_idle_terminals(child);
        // A failed prune leaves only a stale record, which Prune clears later.
        if out.exit_code != Some(0) {
            let text = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(WorktreeError::Git(RunError::Refused(if text.is_empty() {
                format!("git exited with {:?}", out.exit_code)
            } else {
                text
            })));
        }
        Ok(())
    }

    /// Creates a linked worktree of main checkout `id` in
    /// `<root>/.worktrees/<folder>` with `git worktree add` on its write
    /// runner, after adding `/.worktrees/` to `.git/info/exclude`. Returns the
    /// folder; the child entry appears when the parent rescans.
    pub fn add_worktree(&self, id: RepoId, spec: NewWorktree) -> Result<PathBuf, WorktreeError> {
        let info = lock(&self.inner.registry)
            .get(id)
            .cloned()
            .ok_or(WorktreeError::UnknownId)?;
        if info.parent.is_some() {
            return Err(WorktreeError::NotMainCheckout);
        }
        let handle = self
            .handle(id)
            .ok_or(WorktreeError::Git(RunError::RepoRemoved))?;
        // A linked worktree whose main checkout is not registered is a top-level entry
        // (`parent: None`) too: git tells them apart (its git dir is not the common dir).
        let repo = gix::open(&info.root).map_err(std::io::Error::other)?;
        if repo.git_dir() != repo.common_dir() {
            return Err(WorktreeError::NotMainCheckout);
        }
        ensure_excluded(repo.common_dir())?;
        // Built from the canonical root, so it equals the child's future root.
        let path = worktree_folder(&info.root, spec.branch());
        self.run_parent_write(&handle, add_args(&spec, &path))?;
        Ok(path)
    }

    /// Runs `git worktree prune` on `parent`: drops the records of worktrees
    /// whose folder is gone.
    pub fn prune_worktrees(&self, parent: RepoId) -> Result<(), RunError> {
        let h = self.handle(parent).ok_or(RunError::RepoRemoved)?;
        self.run_parent_write(&h, vec!["worktree".into(), "prune".into()])
    }

    /// One git write on `h`; a failing exit becomes `RunError::Refused`
    /// with git's message.
    fn run_parent_write(
        &self,
        h: &RepoHandle,
        args: Vec<std::ffi::OsString>,
    ) -> Result<(), RunError> {
        let (_id, done) = h.run_git(
            args,
            RunOpts {
                kind: JobKind::Other,
                ..RunOpts::default()
            },
        );
        let out = self.inner.rt.block_on(done)?;
        if out.exit_code == Some(0) && !out.cancelled && !out.timed_out {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(RunError::Refused(if text.is_empty() {
            format!("git exited with {:?}", out.exit_code)
        } else {
            text
        }))
    }

    pub fn list_terminals(&self) -> TerminalList {
        self.inner.terminals.list()
    }

    /// Closes every terminal of the repo without asking (callers confirm).
    pub fn close_terminals(&self, id: RepoId) {
        self.inner.terminals.close_terminals(id);
    }

    fn terminal_service(&self) -> Result<&Arc<Terminals>, TerminalError> {
        self.inner
            .terminal_service
            .as_ref()
            .ok_or(TerminalError::Unavailable)
    }

    /// Starts a shell in the repo's root.
    ///
    /// The registry lock is not held while the shell spawns. A concurrent
    /// [`Self::remove_repo`] holds it from its `close_terminals` until the
    /// repo left the registry, so the re-check below either sees the repo
    /// gone (and closes the new terminal) or runs before the removal (whose
    /// `close_terminals` then closes it).
    pub fn open_terminal(&self, repo_id: RepoId) -> Result<TerminalId, TerminalError> {
        self.open_terminal_with(repo_id, None, None)
    }

    /// [`Self::open_terminal`], optionally running `cmd` instead of an
    /// interactive shell.
    ///
    /// Holds `terminal_gate` (shared with `deactivate_repo`) around the
    /// deactivation check, the spawn and the registry re-check. A repo that is
    /// deactivated at that point is refused with `TerminalError::RepoDeactivated`
    /// and nothing spawns, so no terminal survives a deactivation.
    fn open_terminal_with(
        &self,
        repo_id: RepoId,
        cmd: Option<TerminalCommand>,
        cwd: Option<PathBuf>,
    ) -> Result<TerminalId, TerminalError> {
        let service = self.terminal_service()?;
        let _gate = lock(&self.inner.terminal_gate);
        if self.inner.is_deactivated(repo_id) {
            return Err(TerminalError::RepoDeactivated);
        }
        let root = lock(&self.inner.registry)
            .get(repo_id)
            .map(|info| info.root.clone())
            .ok_or(TerminalError::UnknownRepo(repo_id))?;
        // A missing folder falls back to the entry's root.
        let root = cwd.filter(|c| c.is_dir()).unwrap_or(root);
        let id = service.open_with(repo_id, &root, cmd)?;
        if lock(&self.inner.registry).get(repo_id).is_none() {
            let _ = service.close(id);
            return Err(TerminalError::UnknownRepo(repo_id));
        }
        Ok(id)
    }

    pub fn write_terminal(&self, id: TerminalId, bytes: &[u8]) -> Result<(), TerminalError> {
        self.terminal_service()?.write(id, bytes)
    }

    pub fn resize_terminal(
        &self,
        id: TerminalId,
        cols: u16,
        rows: u16,
    ) -> Result<(), TerminalError> {
        self.terminal_service()?.resize(id, cols, rows)
    }

    /// Sends Ctrl-C.
    pub fn interrupt_terminal(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.terminal_service()?.interrupt(id)
    }

    pub fn clear_terminal(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.terminal_service()?.clear(id)
    }

    /// Removes the terminal at once; its session ends in the background.
    pub fn close_terminal(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.terminal_service()?.close(id)
    }

    pub fn get_terminal_buffer(&self, id: TerminalId) -> Result<TerminalBuffer, TerminalError> {
        self.terminal_service()?.buffer(id)
    }

    pub fn mark_terminal_seen(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.terminal_service()?.mark_seen(id)
    }

    /// The terminal the user sees now (selected, window visible, app
    /// frontmost), or `None`.
    pub fn set_shown_terminal(&self, id: Option<TerminalId>) -> Result<(), TerminalError> {
        self.terminal_service()?.set_shown(id);
        Ok(())
    }

    /// Makes `sink` the receiver of the terminal's output; frames start at
    /// the returned offset.
    pub fn attach_terminal_output(
        &self,
        id: TerminalId,
        sink: Arc<dyn OutputSink>,
    ) -> Result<u64, TerminalError> {
        self.terminal_service()?.attach(id, sink)
    }

    pub fn ack_terminal_output(&self, id: TerminalId, offset: u64) -> Result<(), TerminalError> {
        self.terminal_service()?.ack(id, offset)
    }

    /// Terminals with a running foreground process, grouped by repo.
    pub fn running_processes(&self) -> Vec<RunningProcess> {
        self.inner
            .terminal_service
            .as_ref()
            .map(|t| t.running_processes())
            .unwrap_or_default()
    }

    fn container_service(&self) -> Result<&Arc<Containers>, DockerError> {
        self.inner
            .container_service
            .as_ref()
            .ok_or(DockerError::NotAvailable)
    }

    /// The compose groups of every repo (empty without Docker).
    pub fn list_containers(&self) -> ContainerList {
        self.inner.containers.list()
    }

    /// Running containers of the repo as "<display> (<project>)", for the
    /// Deactivate confirm.
    pub fn running_containers(&self, repo: RepoId) -> Vec<String> {
        self.inner.containers.running_labels(repo)
    }

    /// Runs a container action; `sink` receives the command output.
    pub async fn container_action(
        &self,
        repo: RepoId,
        key: &ContainerKey,
        action: ContainerAction,
        sink: Option<Arc<dyn OutputSink>>,
    ) -> Result<(), DockerError> {
        self.container_service()?
            .container_action(repo, key, action, sink)
            .await
    }

    /// Runs a compose group action; `sink` receives the command output.
    pub async fn group_action(
        &self,
        repo: RepoId,
        project: &str,
        action: GroupAction,
        sink: Option<Arc<dyn OutputSink>>,
    ) -> Result<(), DockerError> {
        self.container_service()?
            .group_action(repo, project, action, sink)
            .await
    }

    /// Starts a log stream into `sink`.
    pub fn attach_container_logs(
        &self,
        target: LogTarget,
        range: LogRange,
        timestamps: bool,
        sink: Arc<dyn OutputSink>,
    ) -> Result<LogStreamId, DockerError> {
        self.container_service()?
            .attach_logs(target, range, timestamps, sink)
    }

    /// Stops a log stream; unknown ids are ignored.
    pub fn detach_container_logs(&self, id: LogStreamId) -> Result<(), DockerError> {
        self.container_service()?.detach_logs(id);
        Ok(())
    }

    /// Fresh `docker inspect` of a container.
    pub async fn container_details(
        &self,
        repo: RepoId,
        key: &ContainerKey,
    ) -> Result<ContainerDetails, DockerError> {
        self.container_service()?.details(repo, key).await
    }

    /// One-shot `docker stats` of a container.
    pub async fn container_stats(
        &self,
        repo: RepoId,
        key: &ContainerKey,
    ) -> Result<ContainerStats, DockerError> {
        self.container_service()?.stats(repo, key).await
    }

    /// Opens a terminal of the repo running a shell inside the container
    /// (`docker exec`), labelled `<service> shell`. Refused when the
    /// container does not count as running.
    pub fn open_container_shell(
        &self,
        repo: RepoId,
        key: &ContainerKey,
    ) -> Result<TerminalId, String> {
        let service = self.container_service().map_err(|e| e.to_string())?;
        let c = service
            .find(repo, key)
            .ok_or_else(|| DockerError::UnknownContainer.to_string())?;
        if !counts_as_running(c.state) {
            return Err("Container is not running".to_owned());
        }
        let cmd = TerminalCommand {
            label: format!("{} shell", key.service),
            command: crate::docker::container_shell_command(&c.name),
        };
        self.open_terminal_with(repo, Some(cmd), None)
            .map_err(|e| e.to_string())
    }

    fn agent_service(&self) -> Result<&Arc<Agents>, String> {
        self.inner
            .agent_service
            .as_ref()
            .ok_or_else(|| "Agents are not available".to_owned())
    }

    /// Every agent; empty without the service.
    pub fn list_agents(&self) -> AgentList {
        self.inner.agents.list()
    }

    /// One agent's detail; `None` for an unknown session.
    pub fn agent_detail(&self, session_id: &str) -> Option<AgentDetail> {
        self.inner.agent_service.as_ref()?.detail(session_id)
    }

    /// Hides a finished agent until it works again.
    pub fn hide_agent(&self, session_id: &str) {
        if let Some(a) = &self.inner.agent_service {
            a.hide(session_id);
        }
    }

    /// Brings the app hosting the live session to the front (Claude desktop,
    /// Terminal.app tab, VS Code). Nothing is spawned unless the session is
    /// found running and its host is known.
    pub fn focus_agent(&self, session_id: &str) -> Result<(), String> {
        let agent = self
            .inner
            .agents
            .list()
            .agents
            .into_iter()
            .find(|a| a.session_id == session_id)
            .ok_or_else(|| "Unknown agent".to_owned())?;
        let host = match agent.tool {
            AgentTool::Claude => locate(&agent.home_dir, session_id, &MacProcTable),
            AgentTool::Codex => self
                .agent_service()?
                .codex_host_in(&agent.home_dir, session_id),
        }
        .ok_or_else(|| "Session is no longer running".to_owned())?;
        let root = lock(&self.inner.registry)
            .get(agent.repo_id)
            .map(|r| r.root.clone())
            .ok_or_else(|| "Unknown agent".to_owned())?;
        let action = focus_action(&host.place, &root)
            .ok_or_else(|| "Can't bring this session to the front".to_owned())?;
        run_focus(&action)
    }

    /// Opens a terminal in the agent's registry entry (in its cwd) running
    /// `claude --resume <id>` (label "claude"), with `CLAUDE_CONFIG_DIR` set
    /// when the session is not of the default Claude dir (see
    /// [`resume_command`]). Only for a `Done` agent. The same id in two dirs
    /// resumes the first in dir order.
    pub fn resume_agent(&self, session_id: &str) -> Result<TerminalId, String> {
        let service = self.agent_service()?;
        let agent = self
            .inner
            .agents
            .list()
            .agents
            .into_iter()
            .find(|a| a.session_id == session_id)
            .ok_or_else(|| "Unknown agent".to_owned())?;
        if agent.state != AgentState::Done {
            return Err("Agent is still running".to_owned());
        }
        let (label, default_dir) = match agent.tool {
            AgentTool::Claude => ("claude", service.config().default_claude_dir()),
            AgentTool::Codex => ("codex", service.config().default_codex_dir()),
        };
        let cmd = TerminalCommand {
            label: label.to_owned(),
            command: resume_command_for(agent.tool, session_id, &agent.home_dir, default_dir),
        };
        self.open_terminal_with(agent.repo_id, Some(cmd), Some(agent.cwd))
            .map_err(|e| e.to_string())
    }

    /// A watched Claude dir or Codex home, given as [`HooksDirStatus::dir`],
    /// with its tool.
    fn agent_dir(&self, dir: &str) -> Result<(&Arc<Agents>, PathBuf, AgentTool), String> {
        let service = self.agent_service()?;
        let find = |dirs: Vec<PathBuf>| dirs.into_iter().find(|d| d.as_path() == Path::new(dir));
        if let Some(d) = find(service.claude_dirs()) {
            return Ok((service, d, AgentTool::Claude));
        }
        if let Some(d) = find(service.codex_dirs()) {
            return Ok((service, d, AgentTool::Codex));
        }
        Err(format!(
            "{dir} is not a watched Claude Code or Codex folder"
        ))
    }

    /// The hooks status of every watched Claude dir, then every watched Codex
    /// home, the default one of each first;
    /// resyncs the service with it, so edits made outside Ramuri count.
    /// Empty without the service.
    pub fn agent_hooks_status(&self) -> Vec<HooksDirStatus> {
        match &self.inner.agent_service {
            Some(service) => sync_hooks_status(service),
            None => Vec::new(),
        }
    }

    /// What the install into `dir` would add: hook entries and the
    /// instructions section.
    pub fn agent_hooks_preview(&self, dir: &str) -> Result<HooksPreview, String> {
        let (service, dir, tool) = self.agent_dir(dir)?;
        let events = &service.config().events_dir;
        Ok(match tool {
            AgentTool::Claude => HooksPreview {
                config: agent_install::preview(events),
                instructions: claude_md::BLOCK.to_string(),
            },
            AgentTool::Codex => HooksPreview {
                config: codex_install::preview(&codex_events_dir(events, &dir)),
                instructions: claude_md::CODEX_BLOCK.to_string(),
            },
        })
    }

    /// Adds the hooks to the dir's `settings.json` / `config.toml` and the
    /// section to its `CLAUDE.md` / `AGENTS.md`; `dir` must be watched.
    pub fn install_agent_hooks(&self, dir: &str) -> Result<(), String> {
        let _guard = lock(&self.inner.agent_hooks_lock);
        // Checked under the lock: a settings change swaps the dir list
        // under it too, so a dir being removed is never written.
        let (service, dir, tool) = self.agent_dir(dir)?;
        let events = &service.config().events_dir;
        let result = match tool {
            AgentTool::Claude => agent_install::install(&dir.join("settings.json"), events)
                .and_then(|()| claude_md::install(&dir.join("CLAUDE.md"))),
            AgentTool::Codex => {
                codex_install::install(&dir.join("config.toml"), &codex_events_dir(events, &dir))
                    .and_then(|()| {
                        claude_md::install_block(&dir.join("AGENTS.md"), claude_md::CODEX_BLOCK)
                    })
            }
        };
        sync_hooks_status(service);
        result.map_err(|e| e.to_string())
    }

    /// Removes the hooks and the section added by Install; `dir` must be
    /// watched.
    pub fn remove_agent_hooks(&self, dir: &str) -> Result<(), String> {
        let _guard = lock(&self.inner.agent_hooks_lock);
        // Checked under the lock: a settings change swaps the dir list
        // under it too, so a dir being removed is never written.
        let (service, dir, tool) = self.agent_dir(dir)?;
        // Both run: the instructions are cleaned even when the config fails.
        let (hooks, section) = match tool {
            AgentTool::Claude => (
                agent_install::remove(&dir.join("settings.json")),
                claude_md::remove(&dir.join("CLAUDE.md")),
            ),
            AgentTool::Codex => (
                codex_install::remove(&dir.join("config.toml")),
                claude_md::remove(&dir.join("AGENTS.md")),
            ),
        };
        let result = hooks.and(section);
        sync_hooks_status(service);
        result.map_err(|e| e.to_string())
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

    /// Closes every terminal (waiting for their sessions to end), stops the
    /// Docker service (its loop and log streams; containers keep running),
    /// the wake task, auto-fetch (dropping its running fetches), the
    /// GitHub service (dropping its requests) and every actor (each flushes
    /// its activity time). Idempotent. Other calls after it start no actor.
    pub async fn shutdown(&self) {
        self.inner.closed.store(true, Ordering::SeqCst);
        // Terminals first: their close sequence blocks up to the grace.
        if let Some(t) = self.inner.terminal_service.clone() {
            let _ = tokio::task::spawn_blocking(move || t.shutdown()).await;
        }
        // Never stops containers: they outlive the app.
        if let Some(c) = &self.inner.container_service {
            c.shutdown();
        }
        if let Some(a) = &self.inner.agent_service {
            a.shutdown();
        }
        let task = lock(&self.wake_task).take();
        if let Some(task) = task {
            task.abort();
        }
        let task = lock(&self.reconcile_task).take();
        if let Some(task) = task {
            task.abort();
        }
        self.autofetch.stop();
        if let Some(gh) = self.github() {
            gh.stop();
        }
        self.inner.activity.stop();
        // Generator CLIs are killed through their cancel path; wait for
        // the kills (SIGKILL comes after the grace period), or a CLI would
        // outlive the app.
        let grace = self.inner.ctx.tuning.cancel_grace;
        self.inner
            .generators
            .shutdown(grace + GENERATOR_SHUTDOWN_MARGIN)
            .await;
        let entries = std::mem::take(&mut *lock(&self.inner.repos));
        let mut stopping = JoinSet::new();
        for (_, e) in entries {
            stopping.spawn(async move { e.handle.shutdown().await });
        }
        while stopping.join_next().await.is_some() {}
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        // Actors stop on their own once their handles (in `inner`) drop.
        if let Some(task) = lock(&self.wake_task).take() {
            task.abort();
        }
        if let Some(task) = lock(&self.reconcile_task).take() {
            task.abort();
        }
        // Its loop task holds the service: stop it (containers keep running).
        if let Some(c) = &self.inner.container_service {
            c.shutdown();
        }
        if let Some(a) = &self.inner.agent_service {
            a.shutdown();
        }
        self.autofetch.stop();
        if let Some(gh) = self.github() {
            gh.stop();
        }
        self.inner.activity.stop();
    }
}

/// The service's configured Claude dirs (the default first), then the
/// settings' extra ones.
fn effective_agent_dirs(service: &Agents, extras: &[String]) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    effective_claude_dirs(&service.config().claude_dirs, extras, home.as_deref())
}

/// The service's configured Codex homes (the default first), then the
/// settings' extra ones.
fn effective_codex_dirs(service: &Agents, extras: &[String]) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    effective_claude_dirs(&service.config().codex_dirs, extras, home.as_deref())
}

/// Reads the hooks status of every watched Claude dir, then Codex home, and
/// tells the service which ones have them installed.
fn sync_hooks_status(service: &Agents) -> Vec<HooksDirStatus> {
    let mut installed = HashSet::new();
    let mut rows = Vec::new();
    let homes = service
        .claude_dirs()
        .into_iter()
        .map(|d| (AgentTool::Claude, d))
        .chain(
            service
                .codex_dirs()
                .into_iter()
                .map(|d| (AgentTool::Codex, d)),
        );
    for (tool, dir) in homes {
        let (path, md_path, sessions, hooks, has_section) = match tool {
            AgentTool::Claude => {
                let md = dir.join("CLAUDE.md");
                let path = dir.join("settings.json");
                let hooks = agent_install::status(&path);
                let section = claude_md::has_current(&md);
                (path, md, dir.join("projects"), hooks, section)
            }
            AgentTool::Codex => {
                let md = dir.join("AGENTS.md");
                let path = dir.join("config.toml");
                let hooks = codex_install::status(&path);
                let section = claude_md::has_current_block(&md, claude_md::CODEX_BLOCK);
                (path, md, dir.join("sessions"), hooks, section)
            }
        };
        // The hooks work without the section, so they count as active;
        // the row asks for Install until the section is there too. Either
        // tool's current section counts (one file may serve both tools);
        // a leftover section is only this tool's own.
        let any_section = has_section || claude_md::has_either_current(&md_path);
        let status = match hooks {
            HooksStatus::Installed if !any_section => HooksStatus::Outdated,
            // A leftover section: Install, then Remove, takes it out.
            HooksStatus::NotInstalled if has_section => HooksStatus::Outdated,
            other => other,
        };
        rows.push(HooksDirStatus {
            tool,
            dir: dir.to_string_lossy().into_owned(),
            config_path: path.to_string_lossy().into_owned(),
            instructions_path: md_path.to_string_lossy().into_owned(),
            status,
            has_sessions: sessions.is_dir(),
        });
        if hooks == HooksStatus::Installed {
            installed.insert(dir);
        }
    }
    service.set_hooks_installed_dirs(installed);
    rows
}

/// RFC 3339 text of `t`, as stored in `RepoState`.
fn rfc3339(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).expect("year within RFC 3339 range")
}

impl Inner {
    /// True while a manual deactivation holds for the repo, or for its
    /// parent when the repo is a linked worktree entry (`deactivate_repo`
    /// writes the state to the parent only). Holds means the state carries
    /// `manualDeactivatedAt` (`activate_repo` clears it) and the activity
    /// rule has not lifted it by later activity. The state is read directly
    /// (written before `deactivate_repo` returns); only the lifting inputs
    /// come from the activity service.
    fn is_deactivated(&self, id: RepoId) -> bool {
        let top = lock(&self.registry)
            .get(id)
            .and_then(|info| info.parent)
            .unwrap_or(id);
        let Some(state) = lock(&self.repos).get(&top).map(|e| e.state.clone()) else {
            return false;
        };
        let deactivated_at = lock(&state).manual_deactivated_at;
        deactivated_at.is_some_and(|d| self.activity.deactivation_holds(top, d))
    }

    fn emit(&self, e: CoreEvent) {
        self.ctx.sink.emit(e);
    }

    /// Hands the registry to the services. The Docker service gets the main
    /// repos only: child entries get no containers, so a container in a
    /// nested linked worktree maps to its parent. The agents service gets
    /// every entry (parents and linked-worktree children) with canonical
    /// roots. Call it with no core lock held: it may emit and fire the
    /// activity callbacks.
    fn set_service_repos(&self, repos: &[RepoInfo]) {
        if let Some(c) = &self.container_service {
            c.set_repos(
                repos
                    .iter()
                    .filter(|r| r.parent.is_none())
                    .map(|r| (r.id, r.root.clone()))
                    .collect(),
            );
        }
        if let Some(a) = &self.agent_service {
            a.set_repos(
                repos
                    .iter()
                    .map(|r| {
                        (
                            r.id,
                            r.root.canonicalize().unwrap_or_else(|_| r.root.clone()),
                        )
                    })
                    .collect(),
            );
        }
    }

    /// Takes the repo's actor out of the map and waits until it stopped.
    fn stop_actor(&self, id: RepoId) -> Option<Entry> {
        let entry = lock(&self.repos).remove(&id);
        // It may not have asked for its first slot yet.
        self.ctx.limiter.cancel_reservation(id);
        if let Some(e) = &entry {
            self.rt.block_on(e.handle.shutdown());
        }
        entry
    }

    /// Closes the entry's terminals, stops its actor, then drops it from
    /// `registry` (deleting `repos/<id>/`). On a registry failure the actor
    /// is brought back. The caller holds the registry lock; actors never
    /// take it, so waiting on one under it cannot deadlock.
    fn remove_entry(&self, registry: &mut Registry, id: RepoId) -> Result<(), RegistryError> {
        // Non-blocking: the sessions end in the background.
        self.terminals.close_terminals(id);
        let entry = self.stop_actor(id);
        lock(&self.details).forget(id);
        if let Err(err) = registry.remove_repo(id) {
            // Still registered: bring its actor back.
            if let Some(e) = entry {
                let version = e.handle.current().version;
                self.spawn_actor(e.info, e.state, version);
            }
            return Err(err);
        }
        Ok(())
    }

    /// Makes the registry's children of `parent` match `listed` (its last
    /// fresh scan): new linked worktrees become child entries (an entry
    /// already registered at that root is adopted, keeping its id), entries
    /// of worktrees gone are removed. Emits `ReposChanged` when anything
    /// changed. Ignored for an unknown or child `parent`.
    ///
    /// Blocks (stops actors): run it on the blocking pool. It never waits on
    /// the parent's actor, only on the actors of removed children.
    pub(crate) fn reconcile_children(&self, parent: RepoId, listed: &[LinkedWorktree]) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let mut registry = lock(&self.registry);
        let parent_root = match registry.get(parent) {
            Some(p) if p.parent.is_none() => p.root.clone(),
            _ => return,
        };
        let plan = plan_reconcile(listed, &registry.children_of(parent));
        let mut changed = false;
        for id in plan.remove {
            match self.remove_entry(&mut registry, id) {
                Ok(()) => changed = true,
                Err(e) => eprintln!("Ramuri: could not remove worktree entry {id}: {e}"),
            }
        }
        // `add_child` does not guard against the parent's own root.
        for root in plan.add.iter().filter(|r| **r != parent_root) {
            match registry.add_child(root, parent) {
                Ok(info) => {
                    changed = true;
                    self.start_child(info);
                }
                // E.g. the folder went away meanwhile: the next scan retries.
                Err(e) => eprintln!("Ramuri: could not add worktree {}: {e}", root.display()),
            }
        }
        if !changed {
            return;
        }
        let list = registry.list_repos();
        drop(registry);
        self.set_service_repos(&list);
        self.emit(CoreEvent::ReposChanged(list));
    }

    /// Starts the actor of a new child entry, its state loaded as is (no
    /// manual activation). An adopted entry that already runs only gets its
    /// new `parent`.
    fn start_child(&self, info: RepoInfo) {
        {
            let mut repos = lock(&self.repos);
            if let Some(e) = repos.get_mut(&info.id) {
                e.info.parent = info.parent;
                return;
            }
        }
        let state = load_repo_state(&self.data_dir, info.id);
        self.spawn_actor(info, Arc::new(Mutex::new(state)), 0);
    }

    /// Body of [`Core::update_repo_state`].
    pub(crate) fn update_repo_state(
        &self,
        id: RepoId,
        patch: serde_json::Value,
    ) -> Result<RepoState, RepoStateError> {
        let (handle, state) = {
            let repos = lock(&self.repos);
            let e = repos.get(&id).ok_or(RepoStateError::UnknownId(id))?;
            (e.handle.clone(), e.state.clone())
        };
        let next = {
            let mut current = lock(&state);
            let next = update_repo_state(&self.data_dir, id, &current, patch)?;
            *current = next.clone();
            next
        };
        handle.state_changed(next.clone());
        self.emit(CoreEvent::RepoStateChanged {
            repo_id: id,
            state: next.clone(),
        });
        Ok(next)
    }

    /// Fetches the repo, then records `lastFetch` whatever the result, except
    /// for a cancelled fetch (the auto-fetch timer reuses this). The patch
    /// carries the whole object, `error: null` included: a merge patch would
    /// otherwise keep a stale error.
    pub(crate) async fn fetch(self: &Arc<Self>, id: RepoId, auto: bool) -> Result<(), OpError> {
        let handle = lock(&self.repos).get(&id).map(|e| e.handle.clone());
        let Some(handle) = handle else {
            return Err(RunError::RepoRemoved.into());
        };
        let result = remote::fetch::fetch(&handle, auto).await;
        if result.as_ref().is_err_and(|e| e.cancelled) {
            return result;
        }
        let last = LastFetch {
            at: self.clock.now(),
            ok: result.is_ok(),
            auto,
            error: result.as_ref().err().map(|e| FetchFailure {
                kind: e.kind,
                message: e.message.clone(),
                stderr: e.stderr.clone(),
                remote: e.remote.clone(),
            }),
        };
        let patch = serde_json::json!({ "lastFetch": last });
        match self.update_repo_state(id, patch) {
            // The repo was removed meanwhile; nothing to record then.
            Ok(_) | Err(RepoStateError::UnknownId(_)) => {}
            Err(e) => eprintln!("could not record lastFetch for repo {id}: {e}"),
        }
        result
    }

    /// What auto-fetch needs about every running repo.
    pub(crate) fn auto_fetch_inputs(&self) -> Vec<AutoFetchInput> {
        // Child entries share the parent's refs: only the parent fetches.
        let entries: Vec<Entry> = lock(&self.repos)
            .values()
            .filter(|e| e.info.parent.is_none())
            .cloned()
            .collect();
        entries
            .into_iter()
            .map(|e| {
                let state = lock(&e.state);
                AutoFetchInput {
                    id: e.info.id,
                    active: autofetch::is_active(self.activity.get(e.info.id).as_ref()),
                    enabled: state.auto_fetch_enabled,
                    last_at: state.last_fetch.as_ref().map(|lf| lf.at),
                    busy: e.handle.write_busy(),
                }
            })
            .collect()
    }

    pub(crate) fn auto_fetch_interval(&self) -> u32 {
        lock(&self.settings).auto_fetch_interval_min
    }

    /// What the GitHub service needs about every running main repo. Child
    /// entries do not poll (the UI reads their branches from the parent's
    /// data); a selected child selects its parent.
    pub(crate) fn github_targets(&self) -> Vec<PollTarget> {
        let selected = *self.selected.borrow();
        let entries: Vec<Entry> = lock(&self.repos).values().cloned().collect();
        let selected_parent = entries
            .iter()
            .find(|e| Some(e.info.id) == selected)
            .and_then(|e| e.info.parent);
        entries
            .into_iter()
            .filter(|e| e.info.parent.is_none())
            .map(|e| PollTarget {
                id: e.info.id,
                data: e.handle.current().data,
                active: autofetch::is_active(self.activity.get(e.info.id).as_ref()),
                selected: selected == Some(e.info.id) || selected_parent == Some(e.info.id),
            })
            .collect()
    }

    /// The parent of a child entry, else `id` (see [`Self::github_targets`]).
    pub(crate) fn poll_owner(&self, id: RepoId) -> RepoId {
        lock(&self.repos)
            .get(&id)
            .and_then(|e| e.info.parent)
            .unwrap_or(id)
    }

    pub(crate) fn env(&self) -> &ProcEnv {
        &self.ctx.env
    }

    pub(crate) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The repo's actor handle; `None` for an unknown id.
    pub(crate) fn repo_handle(&self, id: RepoId) -> Option<RepoHandle> {
        lock(&self.repos).get(&id).map(|e| e.handle.clone())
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

/// Feeds the parents' linked worktree lists to
/// [`Inner::reconcile_children`] on the blocking pool, one batch at a time
/// (only the newest list per parent of a batch counts). Weak: the task never
/// keeps the core alive.
async fn reconcile_loop(inner: Weak<Inner>, mut rx: mpsc::UnboundedReceiver<LinkedList>) {
    while let Some((id, list)) = rx.recv().await {
        let mut latest = BTreeMap::from([(id, list)]);
        while let Ok((id, list)) = rx.try_recv() {
            latest.insert(id, list);
        }
        let Some(inner) = inner.upgrade() else {
            return;
        };
        // A panic is logged by the runtime; the next list retries.
        let _ = tokio::task::spawn_blocking(move || {
            for (parent, listed) in latest {
                inner.reconcile_children(parent, &listed);
            }
        })
        .await;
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
