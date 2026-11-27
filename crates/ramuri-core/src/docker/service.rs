//! The Docker service (spec "Getting the data"): one task that keeps the
//! compose groups of every repo up to date.
//!
//! A session replays `docker events --since 24h` into the stop memory,
//! starts the live `docker events` process, lists every compose container
//! and emits. The live process is started before the list, so no event
//! between the two is lost. Each relevant event updates the stop memory and
//! (re)arms the re-list debounce. When the events process exits or a list
//! fails, the groups are cleared and the session starts over after
//! `retry`. A change of `currentContext` in the Docker config file kills
//! the events process and starts a new session at once.
//!
//! Every change goes through [`Containers::update`]: it re-maps the last
//! listed containers to the repos, emits `CoreEvent::ContainersChanged`
//! when the list changed (`emit_lock` keeps emissions in `rev` order), then
//! fires the `on_changed` callbacks outside every lock.
//!
//! Discovery (spec "Finding compose projects"), off until `set_discovery`:
//! one task per repo walks the work tree on `spawn_blocking`, runs
//! `compose config` for each project folder whose files changed since the
//! cached run (at most `DOCKER_DISCOVER_CONCURRENCY` at once, across repos)
//! and stores the result. A newer task for the same repo aborts the older
//! one; a result is applied only while its task is still the repo's latest
//! and its discovery generation is current, so a late result after
//! `set_discovery(false)` or a repo removal is dropped. Not-created groups
//! are merged into the emitted list only once the session has listed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use tokio::process::Child;
use tokio::runtime::Handle;
use tokio::sync::{watch, Semaphore};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::Instant;

use super::cli::{ComposeConfig, ContainerStats, DockerCli};
use super::discover::{find_project_dirs, fingerprint, Discovered, Fingerprint};
use super::events::{is_relevant, parse_event, StopMemory};
use super::inspect::{container_details, ContainerDetails, RawContainer};
use super::logs::LogStreams;
use super::mapping::{assign_groups, merge_discovered};
use super::model::{counts_as_running, ComposeGroup, ContainerInfo, ContainerKey, ContainerList};
use super::DockerError;
use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::providers::{ContainerChange, ContainerProvider};
use crate::runtime::events::{CoreEvent, EventSink};
use crate::runtime::tuning::{
    DOCKER_CONTEXT_POLL, DOCKER_DISCOVER_CONCURRENCY, DOCKER_RELIST_DEBOUNCE, DOCKER_REPLAY_SINCE,
    DOCKER_RETRY,
};

/// Timings and files of the service; `Default` uses the tuning constants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockerConfig {
    /// Quiet time after the last event before a re-list.
    pub relist_debounce: Duration,
    /// Wait before a new session while the daemon is unreachable.
    pub retry: Duration,
    /// Period of the `currentContext` check.
    pub context_poll: Duration,
    /// Docker CLI config with `currentContext`; default `~/.docker/config.json`.
    pub context_file: Option<PathBuf>,
}

impl Default for DockerConfig {
    fn default() -> Self {
        DockerConfig {
            relist_debounce: DOCKER_RELIST_DEBOUNCE,
            retry: DOCKER_RETRY,
            context_poll: DOCKER_CONTEXT_POLL,
            context_file: std::env::var_os("HOME")
                .filter(|h| !h.is_empty())
                .map(|h| PathBuf::from(h).join(".docker").join("config.json")),
        }
    }
}

type Callback = Box<dyn Fn(RepoId, ContainerChange) + Send + Sync>;

/// See the module docs.
pub struct Containers {
    /// Weak self, for tasks that must not keep the service alive.
    me: Weak<Containers>,
    /// `None` when `docker` is not on `PATH`: the service stays empty.
    cli: Option<DockerCli>,
    /// Runtime of the loop; runs `stop_running`'s commands.
    rt: Option<Handle>,
    config: DockerConfig,
    pub(super) sink: Arc<dyn EventSink>,
    state: Mutex<State>,
    emit_lock: Mutex<()>,
    callbacks: Mutex<Vec<Callback>>,
    events: Mutex<EventsSlot>,
    task: Mutex<Option<AbortHandle>>,
    lists: watch::Sender<ContainerList>,
    logs: Mutex<LogStreams>,
    /// Shared by every `compose config` run of discovery.
    config_permits: Arc<Semaphore>,
}

#[derive(Default)]
struct State {
    repos: Vec<(RepoId, PathBuf)>,
    /// Containers of the last successful list; empty while the daemon is down.
    raw: Vec<RawContainer>,
    stops: StopMemory,
    /// Ids with a `start` event since the last list.
    started: Vec<String>,
    /// The last emitted list.
    list: ContainerList,
    /// Set by a successful list, cleared when the daemon is lost.
    listed: bool,
    discover_enabled: bool,
    /// Bumped by every change of `discover_enabled`.
    discover_gen: u64,
    /// Last issued discovery task number.
    discover_seq: u64,
    /// The latest discovery task of each repo (number, handle).
    discover_tasks: HashMap<RepoId, (u64, AbortHandle)>,
    discovered: BTreeMap<RepoId, Vec<Discovered>>,
    /// `compose config` result per project folder, with the fingerprint it was run at.
    config_cache: HashMap<PathBuf, (Fingerprint, Result<ComposeConfig, String>)>,
}

/// One discovery run of a repo.
struct DiscoverJob {
    repo: RepoId,
    root: PathBuf,
    gen: u64,
    seq: u64,
}

/// The live `docker events` process, killed by `shutdown`.
#[derive(Default)]
struct EventsSlot {
    shut: bool,
    child: Option<Child>,
}

/// Why a session ended.
enum End {
    /// The events process exited or a docker command failed.
    Down,
    ContextChanged,
}

impl Containers {
    /// Starts the loop on the current tokio runtime (needed only when
    /// `docker` is found). Without `docker` the service is inert.
    pub fn new(config: DockerConfig, env: ProcEnv, sink: Arc<dyn EventSink>) -> Arc<Containers> {
        let cli = DockerCli::find(&env);
        let rt = cli.as_ref().map(|_| Handle::current());
        let svc = Arc::new_cyclic(|me| Containers {
            me: me.clone(),
            cli,
            rt,
            config,
            sink,
            state: Mutex::new(State::default()),
            emit_lock: Mutex::new(()),
            callbacks: Mutex::new(Vec::new()),
            events: Mutex::new(EventsSlot::default()),
            task: Mutex::new(None),
            lists: watch::Sender::new(ContainerList::default()),
            logs: Mutex::new(LogStreams::default()),
            config_permits: Arc::new(Semaphore::new(DOCKER_DISCOVER_CONCURRENCY)),
        });
        if let (Some(cli), Some(rt)) = (svc.cli.clone(), svc.rt.as_ref()) {
            let task = rt.spawn(svc.clone().run(cli)).abort_handle();
            *svc.task.lock().unwrap() = Some(task);
        }
        svc
    }

    /// Sets the registered repos (canonical roots); emits when the list
    /// changed. While discovery is on, new repos are discovered and removed
    /// ones lose their discovered projects.
    pub fn set_repos(&self, repos: Vec<(RepoId, PathBuf)>) {
        let mut added = Vec::new();
        self.update(false, |st| {
            added = repos
                .iter()
                .filter(|r| !st.repos.contains(r))
                .map(|(id, _)| *id)
                .collect();
            let kept = |id: &RepoId| repos.iter().any(|(r, _)| r == id);
            st.discovered.retain(|id, _| kept(id));
            st.discover_tasks.retain(|id, (_, task)| {
                if !kept(id) {
                    task.abort();
                }
                kept(id)
            });
            st.repos = repos;
        });
        for repo in added {
            self.start_discover(repo, Duration::ZERO);
        }
    }

    /// Turns project discovery on (discovers every repo) or off (drops
    /// everything discovered and re-emits). No-op without `docker` or when
    /// unchanged.
    pub fn set_discovery(&self, enabled: bool) {
        if self.cli.is_none() {
            return;
        }
        let mut repos = Vec::new();
        self.update(false, |st| {
            if st.discover_enabled == enabled {
                return;
            }
            st.discover_enabled = enabled;
            st.discover_gen += 1;
            for (_, (_, task)) in st.discover_tasks.drain() {
                task.abort();
            }
            st.discovered.clear();
            st.config_cache.clear();
            if enabled {
                repos = st.repos.iter().map(|(id, _)| *id).collect();
            }
        });
        for repo in repos {
            self.start_discover(repo, Duration::ZERO);
        }
    }

    /// Discovers `repo` again after `relist_debounce` of quiet (a newer call
    /// restarts the wait). No-op without `docker` or while discovery is off.
    pub fn rediscover(&self, repo: RepoId) {
        self.start_discover(repo, self.config.relist_debounce);
    }

    pub fn find(&self, repo: RepoId, key: &ContainerKey) -> Option<ContainerInfo> {
        self.group(repo, &key.project)?
            .containers
            .into_iter()
            .find(|c| &c.key == key)
    }

    pub fn group(&self, repo: RepoId, project: &str) -> Option<ComposeGroup> {
        self.lock_state()
            .list
            .groups
            .iter()
            .find(|g| g.repo_id == repo && g.project == project)
            .cloned()
    }

    pub fn cli(&self) -> Option<&DockerCli> {
        self.cli.as_ref()
    }

    /// Every emitted list, latest first (for watchers of re-lists).
    pub fn subscribe(&self) -> watch::Receiver<ContainerList> {
        self.lists.subscribe()
    }

    /// Fresh `docker inspect` of a container, for the Inspect tab.
    pub async fn details(
        &self,
        repo: RepoId,
        key: &ContainerKey,
    ) -> Result<ContainerDetails, DockerError> {
        let cli = self.cli().ok_or(DockerError::NotAvailable)?;
        let c = self.find(repo, key).ok_or(DockerError::UnknownContainer)?;
        let raw = cli
            .inspect(&c.id)
            .await?
            .ok_or(DockerError::UnknownContainer)?;
        Ok(container_details(&raw))
    }

    /// One-shot `docker stats` of a container.
    pub async fn stats(
        &self,
        repo: RepoId,
        key: &ContainerKey,
    ) -> Result<ContainerStats, DockerError> {
        let cli = self.cli().ok_or(DockerError::NotAvailable)?;
        let c = self.find(repo, key).ok_or(DockerError::UnknownContainer)?;
        cli.stats(&c.id).await
    }

    /// Stops the loop and every log stream, and kills their processes.
    pub fn shutdown(&self) {
        self.log_streams().shutdown();
        if let Some(task) = self.task.lock().unwrap().take() {
            task.abort();
        }
        for (_, (_, task)) in self.lock_state().discover_tasks.drain() {
            task.abort();
        }
        let mut slot = self.events.lock().unwrap();
        slot.shut = true;
        if let Some(mut child) = slot.child.take() {
            let _ = child.start_kill();
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub(super) fn runtime(&self) -> Option<&Handle> {
        self.rt.as_ref()
    }

    pub(super) fn weak(&self) -> Weak<Containers> {
        self.me.clone()
    }

    pub(super) fn log_streams(&self) -> MutexGuard<'_, LogStreams> {
        self.logs.lock().unwrap()
    }

    /// The app saw a `stop` or `kill` for `id` before its `die`.
    pub(super) fn saw_stop(&self, id: &str) -> bool {
        self.lock_state().stops.saw_stop(id)
    }

    async fn run(self: Arc<Self>, cli: DockerCli) {
        loop {
            let end = self.session(&cli).await;
            self.kill_events();
            if let End::Down = end {
                self.update(false, |st| {
                    st.raw.clear();
                    st.started.clear();
                    st.listed = false;
                });
                tokio::time::sleep(self.config.retry).await;
            }
        }
    }

    async fn session(&self, cli: &DockerCli) -> End {
        let file = self.config.context_file.as_deref();
        let context = read_context(file);
        // One instant ends the replay and starts the live stream, so a stop
        // or kill in between is not lost (an event in that second may come
        // twice, which the stop memory absorbs).
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let Ok(replayed) = cli.replay_events(DOCKER_REPLAY_SINCE, now).await else {
            return End::Down;
        };
        let mut stops = StopMemory::default();
        for e in &replayed {
            stops.observe(e);
        }
        self.lock_state().stops = stops;
        let Ok((child, mut lines)) = cli.follow_events(now) else {
            return End::Down;
        };
        if !self.keep_events(child) {
            // Shut down: the task is being aborted.
            return std::future::pending().await;
        }
        if !self.relist(cli).await {
            return End::Down;
        }
        let mut relist_at: Option<Instant> = None;
        let mut poll_at = Instant::now() + self.config.context_poll;
        loop {
            tokio::select! {
                line = lines.next_line() => {
                    let Ok(Some(line)) = line else {
                        return End::Down;
                    };
                    let Some(e) = parse_event(&line).filter(|e| is_relevant(&e.action)) else {
                        continue;
                    };
                    {
                        let mut st = self.lock_state();
                        st.stops.observe(&e);
                        if e.action == "start" {
                            st.started.push(e.id);
                        }
                    }
                    relist_at = Some(Instant::now() + self.config.relist_debounce);
                }
                _ = tokio::time::sleep_until(relist_at.unwrap_or(poll_at)), if relist_at.is_some() => {
                    relist_at = None;
                    if !self.relist(cli).await {
                        return End::Down;
                    }
                }
                _ = tokio::time::sleep_until(poll_at) => {
                    poll_at = Instant::now() + self.config.context_poll;
                    if read_context(file) != context {
                        return End::ContextChanged;
                    }
                }
            }
        }
    }

    /// Lists and publishes; `false` when the list failed.
    async fn relist(&self, cli: &DockerCli) -> bool {
        match cli.list().await {
            Ok(raw) => {
                self.update(true, |st| {
                    st.raw = raw;
                    st.listed = true;
                });
                true
            }
            Err(_) => false,
        }
    }

    /// Starts a discovery task for `repo` after `delay`, replacing (aborting)
    /// the repo's previous one. No-op without `docker`, while discovery is
    /// off, or for an unknown repo.
    fn start_discover(&self, repo: RepoId, delay: Duration) {
        let (Some(cli), Some(rt)) = (&self.cli, &self.rt) else {
            return;
        };
        let mut st = self.lock_state();
        if !st.discover_enabled {
            return;
        }
        let Some(root) = st
            .repos
            .iter()
            .find(|(id, _)| *id == repo)
            .map(|(_, root)| root.clone())
        else {
            return;
        };
        st.discover_seq += 1;
        let job = DiscoverJob {
            repo,
            root,
            gen: st.discover_gen,
            seq: st.discover_seq,
        };
        let seq = job.seq;
        // Spawned under the state lock so the task cannot apply before its
        // number is recorded.
        let fut = discover(
            self.me.clone(),
            cli.clone(),
            self.config_permits.clone(),
            job,
            delay,
        );
        let task = rt.spawn(fut).abort_handle();
        if let Some((_, old)) = st.discover_tasks.insert(repo, (seq, task)) {
            old.abort();
        }
    }

    /// Stores a discovery result when its task is still current; see the module docs.
    fn apply_discovered(
        &self,
        job: &DiscoverJob,
        found: Vec<Discovered>,
        ran: Vec<(PathBuf, Fingerprint)>,
    ) {
        self.update(false, |st| {
            let current = st.discover_enabled
                && st.discover_gen == job.gen
                && st.discover_tasks.get(&job.repo).map(|(s, _)| *s) == Some(job.seq);
            if !current {
                return;
            }
            st.discover_tasks.remove(&job.repo);
            for (dir, fp) in ran {
                if let Some(d) = found.iter().find(|d| d.dir == dir) {
                    st.config_cache.insert(dir, (fp, d.result.clone()));
                }
            }
            if let Some(old) = st.discovered.get(&job.repo) {
                for gone in old.iter().filter(|o| !found.iter().any(|d| d.dir == o.dir)) {
                    st.config_cache.remove(&gone.dir);
                }
            }
            st.discovered.insert(job.repo, found);
        });
    }

    /// Keeps `child` for `shutdown`; kills it and returns `false` after shutdown.
    fn keep_events(&self, mut child: Child) -> bool {
        let mut slot = self.events.lock().unwrap();
        if slot.shut {
            let _ = child.start_kill();
            return false;
        }
        slot.child = Some(child);
        true
    }

    fn kill_events(&self) {
        if let Some(mut child) = self.events.lock().unwrap().child.take() {
            let _ = child.start_kill();
        }
    }

    /// Applies `f`, re-maps, emits when the list changed, then fires
    /// `Running` for repos whose flag flipped and, when `relisted`,
    /// `Started` for repos of containers with a `start` event.
    fn update(&self, relisted: bool, f: impl FnOnce(&mut State)) {
        let (flipped, started) = {
            let _emit = self.emit_lock.lock().unwrap();
            let (emit, flipped, started) = {
                let mut st = self.lock_state();
                let before = running_repos(&st.list.groups);
                f(&mut st);
                let st = &mut *st;
                let stops = &st.stops;
                let mut groups: Vec<ComposeGroup> =
                    assign_groups(&st.raw, &st.repos, &|id| stops.saw_stop(id))
                        .into_values()
                        .flatten()
                        .collect();
                if st.discover_enabled && st.listed {
                    let found: Vec<Discovered> =
                        st.discovered.values().flatten().cloned().collect();
                    groups = merge_discovered(groups, &found);
                }
                let after = running_repos(&groups);
                let mut started = BTreeSet::new();
                if relisted {
                    for id in std::mem::take(&mut st.started) {
                        if let Some(g) = groups
                            .iter()
                            .find(|g| g.containers.iter().any(|c| c.id == id))
                        {
                            started.insert(g.repo_id);
                        }
                    }
                }
                let emit = (groups != st.list.groups).then(|| {
                    st.list = ContainerList {
                        rev: st.list.rev + 1,
                        groups,
                    };
                    st.list.clone()
                });
                let flipped: Vec<RepoId> = before.symmetric_difference(&after).copied().collect();
                (emit, flipped, started)
            };
            if let Some(list) = emit {
                self.sink.emit(CoreEvent::ContainersChanged(list.clone()));
                self.lists.send_replace(list);
            }
            (flipped, started)
        };
        if flipped.is_empty() && started.is_empty() {
            return;
        }
        let callbacks = self.callbacks.lock().unwrap();
        for repo in flipped {
            for f in callbacks.iter() {
                f(repo, ContainerChange::Running);
            }
        }
        for repo in started {
            for f in callbacks.iter() {
                f(repo, ContainerChange::Started);
            }
        }
    }

    fn groups_of(&self, repo: RepoId) -> Vec<ComposeGroup> {
        self.lock_state()
            .list
            .groups
            .iter()
            .filter(|g| g.repo_id == repo)
            .cloned()
            .collect()
    }
}

impl ContainerProvider for Containers {
    fn list(&self) -> ContainerList {
        self.lock_state().list.clone()
    }

    fn running(&self, repo: RepoId) -> bool {
        self.lock_state()
            .list
            .groups
            .iter()
            .any(|g| g.repo_id == repo && g.running > 0)
    }

    fn running_labels(&self, repo: RepoId) -> Vec<String> {
        self.groups_of(repo)
            .iter()
            .flat_map(|g| {
                g.containers
                    .iter()
                    .filter(|c| counts_as_running(c.state))
                    .map(move |c| format!("{} ({})", c.display, g.project))
            })
            .collect()
    }

    fn stop_running(&self, repo: RepoId) {
        let (Some(cli), Some(rt)) = (&self.cli, &self.rt) else {
            return;
        };
        for g in self.groups_of(repo).into_iter().filter(|g| g.running > 0) {
            let cli = cli.clone();
            let events = self.sink.clone();
            let args: Vec<OsString> = ["compose", "-p", &g.project, "stop"]
                .map(OsString::from)
                .into();
            // The result shows up through the events; a failure leaves the
            // containers running, which the UI shows. The user confirmed this
            // stop, so it is reported on the status bar.
            rt.spawn(async move {
                let _ =
                    super::actions::run_reported(events.as_ref(), &cli, repo, &args, None).await;
            });
        }
    }

    fn on_changed(&self, f: Box<dyn Fn(RepoId, ContainerChange) + Send + Sync>) {
        self.callbacks.lock().unwrap().push(f);
    }
}

/// One discovery run (see the module docs): waits `delay`, walks the repo,
/// runs `compose config` where the cache is stale, then applies.
async fn discover(
    me: Weak<Containers>,
    cli: DockerCli,
    permits: Arc<Semaphore>,
    job: DiscoverJob,
    delay: Duration,
) {
    tokio::time::sleep(delay).await;
    let root = job.root.clone();
    let Ok(dirs) = tokio::task::spawn_blocking(move || {
        find_project_dirs(&root)
            .into_iter()
            .map(|p| {
                let fp = fingerprint(&p);
                (p, fp)
            })
            .collect::<Vec<_>>()
    })
    .await
    else {
        return;
    };
    let Some(svc) = me.upgrade() else {
        return;
    };
    let cached: Vec<Option<Result<ComposeConfig, String>>> = {
        let st = svc.lock_state();
        dirs.iter()
            .map(|(p, fp)| {
                st.config_cache
                    .get(&p.dir)
                    .filter(|(cached_fp, _)| cached_fp == fp)
                    .map(|(_, r)| r.clone())
            })
            .collect()
    };
    drop(svc);
    let mut results = cached;
    let mut runs = JoinSet::new();
    for (i, (p, _)) in dirs.iter().enumerate() {
        if results[i].is_some() {
            continue;
        }
        let (cli, permits, dir) = (cli.clone(), permits.clone(), p.dir.clone());
        runs.spawn(async move {
            let _permit = permits.acquire_owned().await;
            (i, cli.compose_config(&dir).await.map_err(config_error))
        });
    }
    let mut ran = Vec::new();
    while let Some(done) = runs.join_next().await {
        if let Ok((i, r)) = done {
            ran.push((dirs[i].0.dir.clone(), dirs[i].1.clone()));
            results[i] = Some(r);
        }
    }
    let found: Vec<Discovered> = dirs
        .into_iter()
        .zip(results)
        .filter_map(|((p, _), r)| {
            Some(Discovered {
                repo_id: job.repo,
                dir: p.dir,
                files: p.files,
                result: r?,
            })
        })
        .collect();
    if let Some(svc) = me.upgrade() {
        svc.apply_discovered(&job, found, ran);
    }
}

/// The text kept for a failed `compose config`: its stderr (first line shown).
fn config_error(e: DockerError) -> String {
    match e {
        DockerError::Command { stderr, .. } if !stderr.is_empty() => stderr,
        e => e.to_string(),
    }
}

/// Repos with at least one running container.
fn running_repos(groups: &[ComposeGroup]) -> BTreeSet<RepoId> {
    groups
        .iter()
        .filter(|g| g.running > 0)
        .map(|g| g.repo_id)
        .collect()
}

/// `currentContext` of the Docker config file; `None` when absent or unreadable.
fn read_context(file: Option<&Path>) -> Option<String> {
    let bytes = std::fs::read(file?).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    v.get("currentContext")?.as_str().map(str::to_owned)
}
