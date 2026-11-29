//! The agents service (spec "Architecture"): one task that keeps the state
//! of every Claude Code session and maps it to the registry entries.
//!
//! Inputs:
//! - Transcripts `<claude dir>/projects/<dir>/<session id>.jsonl` (only one
//!   level deep; deeper files belong to subagents and are ignored). Startup
//!   (and every full rescan) opens the untracked ones modified within
//!   `startup_window`; a change to any transcript opens it (an old session
//!   that resumes) or reads what was appended. A truncated file starts over
//!   with a new tracker. The session id is the file stem.
//! - Hook drop files `<events dir>/*.json` (names starting with `.` are the
//!   hook's temp files). Event time is the file's mtime; files older than
//!   [`HOOK_FILE_MAX_AGE`] are deleted unread, the others are parsed and
//!   deleted. Per session the newest state-bearing hook event (never an
//!   `Other` one), the time of the newest hook of any kind, whether any hook
//!   was seen and the latest `SessionEnd` time are kept.
//!
//! Watching: one recursive `notify` watcher on `projects` and one on the
//! events dir. The callbacks send [`Msg`]s over a bounded channel; a full
//! channel sets `overflow`, which the task turns into a full rescan. When
//! `projects` does not exist yet, nothing is created in the Claude dir: the
//! Claude dir itself is watched (non-recursive, only when it exists) and
//! every tick retries, so `projects` is picked up once it appears.
//!
//! Output: every change arms a 150 ms debounce; the emit re-derives every
//! session with `clock.now()` and emits `CoreEvent::AgentsChanged` (agents
//! sorted by session id) only when the list changed, then fires
//! `on_active_changed` for each repo whose active flag flipped. The tick
//! (`config.tick`) re-derives the same way (may need you, stale). File I/O
//! runs on `spawn_blocking`; errors are logged and skipped.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use time::OffsetDateTime;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, Notify};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::state::{derive, parse_hook_file, HookEvent, HookKind};
use super::tail::{TailRead, TailReader};
use super::transcript::SessionTracker;
use super::{AgentDetail, AgentInfo, AgentList, AgentState, FULL_READ_LIMIT, TAIL_WINDOW};
use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::providers::AgentProvider;
use crate::runtime::clock::Clock;
use crate::runtime::events::{CoreEvent, EventSink};

/// Default re-evaluation period.
pub const AGENTS_TICK: Duration = Duration::from_secs(30);
/// Default age limit of transcripts read on startup.
pub const AGENTS_STARTUP_WINDOW: Duration = Duration::from_secs(24 * 3600);
/// Hook drop files older than this are deleted unread.
pub const HOOK_FILE_MAX_AGE: time::Duration = time::Duration::hours(1);
/// Quiet time between a change and its emit.
const EMIT_DEBOUNCE: Duration = Duration::from_millis(150);
/// Capacity of the watcher-to-task channel; overflow means a full rescan.
const CHANNEL_CAPACITY: usize = 256;

/// Folders and timings of the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentsConfig {
    /// Claude Code's config dir: transcripts in `projects`, `settings.json`.
    pub claude_dir: PathBuf,
    /// Hook drop folder, `<data dir>/agent-events`.
    pub events_dir: PathBuf,
    pub tick: Duration,
    pub startup_window: Duration,
}

impl AgentsConfig {
    /// claude_dir from `CLAUDE_CONFIG_DIR` (non-empty) else `$HOME/.claude`.
    ///
    /// `ProcEnv` only carries the login shell's `PATH` today, so both
    /// variables are read from the process environment.
    pub fn from_env(_env: &ProcEnv, data_dir: &Path) -> AgentsConfig {
        AgentsConfig::from_process(data_dir)
    }

    /// [`Self::from_env`] without a [`ProcEnv`] (it is not used).
    pub fn from_process(data_dir: &Path) -> AgentsConfig {
        AgentsConfig {
            claude_dir: claude_dir_from(
                std::env::var_os("CLAUDE_CONFIG_DIR"),
                std::env::var_os("HOME"),
            ),
            events_dir: data_dir.join("agent-events"),
            tick: AGENTS_TICK,
            startup_window: AGENTS_STARTUP_WINDOW,
        }
    }
}

fn claude_dir_from(config_dir: Option<OsString>, home: Option<OsString>) -> PathBuf {
    if let Some(dir) = config_dir.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    home.filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".claude")
}

type Callback = Box<dyn Fn(RepoId) + Send + Sync>;

/// What a watcher callback hands to the task.
#[derive(Debug)]
enum Msg {
    Transcript(PathBuf),
    Hooks,
    Rescan,
}

/// See the module docs.
pub struct Agents {
    config: AgentsConfig,
    clock: Arc<dyn Clock>,
    sink: Arc<dyn EventSink>,
    state: Mutex<State>,
    /// Open transcripts by session id. Used only by the task's I/O.
    readers: Mutex<HashMap<String, TailReader>>,
    callbacks: Mutex<Vec<Callback>>,
    /// `None` once shut down.
    watchers: Mutex<Option<Watchers>>,
    tx: mpsc::Sender<Msg>,
    /// Set when the channel was full: the task rescans everything.
    overflow: Arc<AtomicBool>,
    /// Wakes the task for a (debounced) emit or an overflow.
    wake: Arc<Notify>,
    task: Mutex<Option<AbortHandle>>,
}

#[derive(Default)]
struct Watchers {
    projects: Option<RecommendedWatcher>,
    /// On the Claude dir while `projects` is missing.
    claude_dir: Option<RecommendedWatcher>,
    events: Option<RecommendedWatcher>,
}

#[derive(Default)]
struct State {
    repos: Vec<(RepoId, PathBuf)>,
    sessions: HashMap<String, Session>,
    /// Canonical form of each cwd seen (the path itself when that fails).
    canon: HashMap<PathBuf, PathBuf>,
    hooks_installed: bool,
    /// The last emitted list.
    list: AgentList,
}

#[derive(Default)]
struct Session {
    tracker: SessionTracker,
    /// Newest hook event that bears state (never [`HookKind::Other`]).
    last_hook: Option<HookEvent>,
    /// Time of the newest hook event of any kind (stale check).
    last_hook_at: Option<OffsetDateTime>,
    /// A hook event of this session was read: its hooks are live.
    hooks_seen: bool,
    /// Time of the latest `SessionEnd` hook.
    closed_at: Option<OffsetDateTime>,
    hidden: bool,
    /// Last transcript entry when hidden: a newer one means it worked again
    /// (even when the whole turn was read at once, never showing working).
    hidden_entry: Option<OffsetDateTime>,
}

/// I/O the task runs on `spawn_blocking`.
#[derive(Default)]
struct Work {
    rescan: bool,
    hooks: bool,
    transcripts: BTreeSet<PathBuf>,
}

impl Work {
    fn add(&mut self, msg: Msg) {
        match msg {
            Msg::Transcript(p) => {
                self.transcripts.insert(p);
            }
            Msg::Hooks => self.hooks = true,
            Msg::Rescan => self.rescan = true,
        }
    }
}

impl Agents {
    /// Spawns the service task on the current tokio runtime.
    pub fn new(
        config: AgentsConfig,
        clock: Arc<dyn Clock>,
        sink: Arc<dyn EventSink>,
    ) -> Arc<Agents> {
        if let Err(e) = fs::create_dir_all(&config.events_dir) {
            eprintln!(
                "Ramuri: agents: could not create {}: {e}",
                config.events_dir.display()
            );
        }
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let svc = Arc::new(Agents {
            config,
            clock,
            sink,
            state: Mutex::new(State::default()),
            readers: Mutex::new(HashMap::new()),
            callbacks: Mutex::new(Vec::new()),
            watchers: Mutex::new(Some(Watchers::default())),
            tx,
            overflow: Arc::new(AtomicBool::new(false)),
            wake: Arc::new(Notify::new()),
            task: Mutex::new(None),
        });
        let events = svc.watch(&svc.config.events_dir, RecursiveMode::NonRecursive);
        if let Some(w) = svc.watchers.lock().unwrap().as_mut() {
            w.events = events;
        }
        svc.ensure_watchers();
        let task = tokio::spawn(svc.clone().run(rx)).abort_handle();
        *svc.task.lock().unwrap() = Some(task);
        svc
    }

    /// Every registry entry (main repos and linked worktrees), canonical roots.
    pub fn set_repos(&self, repos: Vec<(RepoId, PathBuf)>) {
        self.lock_state().repos = repos;
        self.wake.notify_one();
    }

    pub fn detail(&self, session_id: &str) -> Option<AgentDetail> {
        let st = self.lock_state();
        st.sessions
            .get(session_id)
            .map(|s| s.tracker.detail(session_id))
    }

    /// Hides a done agent until it works again; no-op otherwise.
    pub fn hide(&self, session_id: &str) {
        let mut st = self.lock_state();
        let done = st
            .list
            .agents
            .iter()
            .any(|a| a.session_id == session_id && a.state == AgentState::Done);
        let Some(s) = st.sessions.get_mut(session_id).filter(|_| done) else {
            return;
        };
        s.hidden = true;
        s.hidden_entry = s.tracker.view().last_entry_at;
        drop(st);
        self.wake.notify_one();
    }

    pub fn set_hooks_installed(&self, installed: bool) {
        let mut st = self.lock_state();
        if st.hooks_installed != installed {
            st.hooks_installed = installed;
            drop(st);
            self.wake.notify_one();
        }
    }

    pub fn config(&self) -> &AgentsConfig {
        &self.config
    }

    /// Stops the task and drops the watchers.
    pub fn shutdown(&self) {
        if let Some(task) = self.task.lock().unwrap().take() {
            task.abort();
        }
        self.watchers.lock().unwrap().take();
    }

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    async fn run(self: Arc<Self>, mut rx: mpsc::Receiver<Msg>) {
        self.clone()
            .process(Work {
                rescan: true,
                ..Work::default()
            })
            .await;
        self.emit(true);
        let mut debounce: Option<Instant> = None;
        let mut tick = self.clock.sleep_until(self.next_tick());
        loop {
            tokio::select! {
                Some(msg) = rx.recv() => {
                    let mut work = Work::default();
                    work.add(msg);
                    while let Ok(msg) = rx.try_recv() {
                        work.add(msg);
                    }
                    work.rescan |= self.overflow.swap(false, Ordering::AcqRel);
                    self.clone().process(work).await;
                    debounce.get_or_insert_with(|| Instant::now() + EMIT_DEBOUNCE);
                }
                _ = self.wake.notified() => {
                    if self.overflow.swap(false, Ordering::AcqRel) {
                        let work = Work { rescan: true, ..Work::default() };
                        self.clone().process(work).await;
                    }
                    debounce.get_or_insert_with(|| Instant::now() + EMIT_DEBOUNCE);
                }
                _ = sleep_opt(debounce), if debounce.is_some() => {
                    debounce = None;
                    self.emit(false);
                }
                _ = &mut tick => {
                    tick = self.clock.sleep_until(self.next_tick());
                    if !self.projects_watched() {
                        let work = Work { rescan: true, ..Work::default() };
                        self.clone().process(work).await;
                    }
                    self.emit(false);
                }
            }
        }
    }

    fn next_tick(&self) -> OffsetDateTime {
        self.clock.now() + self.config.tick
    }

    async fn process(self: Arc<Self>, work: Work) {
        let res = tokio::task::spawn_blocking(move || self.process_blocking(work)).await;
        if let Err(e) = res {
            eprintln!("Ramuri: agents: reading files failed: {e}");
        }
    }

    fn process_blocking(&self, work: Work) {
        if work.rescan {
            self.ensure_watchers();
            self.scan_projects();
        }
        for path in &work.transcripts {
            self.read_transcript(path);
        }
        if work.rescan || work.hooks {
            self.read_hooks();
        }
    }

    /// Reads every tracked transcript and opens the untracked recent ones.
    fn scan_projects(&self) {
        let Ok(dirs) = fs::read_dir(self.config.claude_dir.join("projects")) else {
            return;
        };
        let oldest = self.clock.now() - self.config.startup_window;
        for dir in dirs.flatten() {
            let Ok(files) = fs::read_dir(dir.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                let Some(key) = session_key(&path) else {
                    continue;
                };
                let tracked = self.readers.lock().unwrap().contains_key(&key);
                let recent = || {
                    file.metadata()
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| OffsetDateTime::from(t) >= oldest)
                };
                if tracked || recent() {
                    self.read_transcript(&path);
                }
            }
        }
    }

    /// Opens or tails one transcript and feeds its new lines to the session.
    fn read_transcript(&self, path: &Path) {
        let Some(key) = session_key(path) else {
            return;
        };
        let mut readers = self.readers.lock().unwrap();
        let read = readers.get_mut(&key).map(TailReader::read_new);
        let (fresh, lines) = match read {
            Some(Ok(TailRead::Lines(lines))) => (false, lines),
            Some(Err(e)) if e.kind() == io::ErrorKind::NotFound => {
                readers.remove(&key);
                drop(readers);
                self.lock_state().sessions.remove(&key);
                return;
            }
            Some(Err(e)) => return log_io("read", path, &e),
            Some(Ok(TailRead::Truncated)) | None => {
                match TailReader::open(path, FULL_READ_LIMIT, TAIL_WINDOW) {
                    Ok((reader, lines)) => {
                        readers.insert(key.clone(), reader);
                        (true, lines)
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return,
                    Err(e) => return log_io("open", path, &e),
                }
            }
        };
        drop(readers);
        let mut st = self.lock_state();
        let session = st.sessions.entry(key).or_default();
        if fresh {
            session.tracker = SessionTracker::new();
        }
        for line in &lines {
            session.tracker.apply_line(line);
        }
    }

    /// Replays the drop folder: stale files deleted unread, others parsed and deleted.
    fn read_hooks(&self) {
        let dir = &self.config.events_dir;
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => return log_io("list", dir, &e),
        };
        let now = self.clock.now();
        let mut events = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let at = meta.modified().map(OffsetDateTime::from).unwrap_or(now);
            if at + HOOK_FILE_MAX_AGE >= now {
                match fs::read(&path) {
                    Ok(bytes) => events.extend(parse_hook_file(&bytes, at)),
                    Err(e) => log_io("read", &path, &e),
                }
            }
            if let Err(e) = fs::remove_file(&path) {
                if e.kind() != io::ErrorKind::NotFound {
                    log_io("delete", &path, &e);
                }
            }
        }
        if events.is_empty() {
            return;
        }
        events.sort_by_key(|e| e.at);
        let mut st = self.lock_state();
        for ev in events {
            let s = st.sessions.entry(ev.session_id.clone()).or_default();
            if ev.kind == HookKind::SessionEnd {
                s.closed_at = s.closed_at.max(Some(ev.at));
            }
            s.hooks_seen = true;
            s.last_hook_at = s.last_hook_at.max(Some(ev.at));
            if ev.kind != HookKind::Other && s.last_hook.as_ref().is_none_or(|h| ev.at >= h.at) {
                s.last_hook = Some(ev);
            }
        }
    }

    /// Re-derives every session; emits when the list changed (or `force`),
    /// then fires the callbacks of the repos whose active flag flipped.
    fn emit(&self, force: bool) {
        let flipped: Vec<RepoId> = {
            let mut st = self.lock_state();
            let agents = derive_all(&mut st, self.clock.now());
            if !force && agents == st.list.agents {
                return;
            }
            let before = active_repos(&st.list.agents);
            st.list = AgentList {
                rev: st.list.rev + 1,
                agents,
            };
            let list = st.list.clone();
            drop(st);
            let after = active_repos(&list.agents);
            self.sink.emit(CoreEvent::AgentsChanged(list));
            before.symmetric_difference(&after).copied().collect()
        };
        if flipped.is_empty() {
            return;
        }
        let callbacks = self.callbacks.lock().unwrap();
        for repo in flipped {
            for f in callbacks.iter() {
                f(repo);
            }
        }
    }

    fn projects_watched(&self) -> bool {
        self.watchers
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|w| w.projects.is_some())
    }

    /// Watches `projects` once it exists, else the Claude dir (if it exists).
    fn ensure_watchers(&self) {
        let projects = self.config.claude_dir.join("projects");
        let mut slot = self.watchers.lock().unwrap();
        let Some(w) = slot.as_mut().filter(|w| w.projects.is_none()) else {
            return;
        };
        if projects.is_dir() {
            w.projects = self.watch(&projects, RecursiveMode::Recursive);
            if w.projects.is_some() {
                w.claude_dir = None;
            }
        } else if w.claude_dir.is_none() && self.config.claude_dir.is_dir() {
            w.claude_dir = self.watch(&self.config.claude_dir, RecursiveMode::NonRecursive);
        }
    }

    fn watch(&self, path: &Path, mode: RecursiveMode) -> Option<RecommendedWatcher> {
        let filter = PathFilter::new(&self.config);
        let tx = self.tx.clone();
        let overflow = self.overflow.clone();
        let wake = self.wake.clone();
        let watcher = notify::recommended_watcher(move |res| {
            for msg in filter.classify(res) {
                if let Err(TrySendError::Full(_)) = tx.try_send(msg) {
                    overflow.store(true, Ordering::Release);
                    wake.notify_one();
                }
            }
        });
        let mut watcher = match watcher {
            Ok(w) => w,
            Err(e) => {
                eprintln!("Ramuri: agents: could not start a watcher: {e}");
                return None;
            }
        };
        match watcher.watch(path, mode) {
            Ok(()) => Some(watcher),
            Err(e) => {
                eprintln!("Ramuri: agents: could not watch {}: {e}", path.display());
                None
            }
        }
    }
}

impl AgentProvider for Agents {
    fn list(&self) -> AgentList {
        self.lock_state().list.clone()
    }

    fn active(&self, repo: RepoId) -> bool {
        self.lock_state()
            .list
            .agents
            .iter()
            .any(|a| a.repo_id == repo && is_active(a.state))
    }

    fn on_active_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>) {
        self.callbacks.lock().unwrap().push(f);
    }
}

/// Every listed agent: derived, mapped to a repo, sorted by session id.
/// Clears `hidden` of sessions that worked since they were hidden.
fn derive_all(st: &mut State, now: OffsetDateTime) -> Vec<AgentInfo> {
    let State {
        repos,
        sessions,
        canon,
        hooks_installed,
        ..
    } = st;
    let mut agents = Vec::new();
    for (id, s) in sessions.iter_mut() {
        let view = s.tracker.view();
        let hooks_active = *hooks_installed && s.hooks_seen;
        let Some(d) = derive(
            &view,
            s.last_hook.as_ref(),
            s.last_hook_at,
            s.closed_at,
            hooks_active,
            now,
        ) else {
            continue;
        };
        if d.state != AgentState::Done || view.last_entry_at != s.hidden_entry {
            s.hidden = false;
        }
        let hook_cwd = || s.last_hook.as_ref().and_then(|h| h.cwd.clone());
        let Some(cwd) = view.cwd.clone().or_else(hook_cwd) else {
            continue;
        };
        let Some(repo_id) = map_cwd(repos, canon, &cwd) else {
            continue;
        };
        agents.push(AgentInfo {
            session_id: id.clone(),
            repo_id,
            cwd,
            title: view.title.unwrap_or_default(),
            state: d.state,
            wait: d.wait,
            may_need_you: d.may_need_you,
            hooks_active,
            closed: d.closed,
            stale: d.stale,
            entrypoint: view.entrypoint,
            git_branch: view.git_branch,
            state_since: d.state_since,
            cache_expires_at: view.cache_expires_at,
            cache_ttl_secs: view.cache_ttl_secs,
            last_entry_at: view.last_entry_at,
            hidden: s.hidden,
        });
    }
    agents.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    agents
}

/// Deepest registry root that is or contains the canonical `cwd`. A cwd
/// that does not exist (any more) maps to nothing: a removed worktree hides
/// its agents even when it was nested in its parent. Only successful
/// canonicalizations are cached; existence is checked on every call.
fn map_cwd(
    repos: &[(RepoId, PathBuf)],
    canon: &mut HashMap<PathBuf, PathBuf>,
    cwd: &Path,
) -> Option<RepoId> {
    let cwd = match canon.get(cwd) {
        Some(c) if c.exists() => c.clone(),
        Some(_) => return None,
        None => {
            let c = cwd.canonicalize().ok()?;
            canon.insert(cwd.to_path_buf(), c.clone());
            c
        }
    };
    repos
        .iter()
        .filter(|(_, root)| cwd.starts_with(root))
        .max_by_key(|(_, root)| root.components().count())
        .map(|(id, _)| *id)
}

fn is_active(state: AgentState) -> bool {
    state != AgentState::Done
}

fn active_repos(agents: &[AgentInfo]) -> BTreeSet<RepoId> {
    agents
        .iter()
        .filter(|a| is_active(a.state))
        .map(|a| a.repo_id)
        .collect()
}

/// Session id of a `.jsonl` transcript: its file stem.
fn session_key(path: &Path) -> Option<String> {
    if path.extension()? != "jsonl" {
        return None;
    }
    Some(path.file_stem()?.to_string_lossy().into_owned())
}

fn log_io(what: &str, path: &Path, e: &io::Error) {
    eprintln!("Ramuri: agents: could not {what} {}: {e}", path.display());
}

async fn sleep_opt(deadline: Option<Instant>) {
    match deadline {
        Some(d) => tokio::time::sleep_until(d).await,
        None => std::future::pending().await,
    }
}

/// Maps watcher paths to messages. Holds each folder as given and in its
/// canonical form (FSEvents reports canonical paths).
struct PathFilter {
    projects: Vec<PathBuf>,
    events: Vec<PathBuf>,
}

impl PathFilter {
    fn new(config: &AgentsConfig) -> PathFilter {
        let mut projects: Vec<PathBuf> = forms(&config.claude_dir)
            .into_iter()
            .map(|d| d.join("projects"))
            .collect();
        projects.extend(forms(&config.claude_dir.join("projects")));
        projects.dedup();
        PathFilter {
            projects,
            events: forms(&config.events_dir),
        }
    }

    fn classify(&self, res: notify::Result<Event>) -> Vec<Msg> {
        let event = match res {
            Ok(e) => e,
            Err(_) => return vec![Msg::Rescan],
        };
        if event.need_rescan() {
            return vec![Msg::Rescan];
        }
        if matches!(event.kind, EventKind::Access(_)) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for path in event.paths {
            let parent = path.parent();
            if parent.is_some_and(|d| self.events.iter().any(|e| e == d)) {
                out.push(Msg::Hooks);
            } else if path.extension().is_some_and(|e| e == "jsonl")
                && parent
                    .and_then(Path::parent)
                    .is_some_and(|d| self.projects.iter().any(|p| p == d))
            {
                out.push(Msg::Transcript(path));
            } else if self.projects.contains(&path) {
                out.push(Msg::Rescan);
            }
        }
        out
    }
}

/// `path` and, when it differs, its canonical form.
fn forms(path: &Path) -> Vec<PathBuf> {
    let mut out = vec![path.to_path_buf()];
    if let Ok(c) = path.canonicalize() {
        if c != path {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_dir_prefers_non_empty_config_dir() {
        assert_eq!(
            claude_dir_from(Some("/c".into()), Some("/h".into())),
            PathBuf::from("/c")
        );
        assert_eq!(
            claude_dir_from(Some("".into()), Some("/h".into())),
            PathBuf::from("/h/.claude")
        );
        assert_eq!(
            claude_dir_from(None, Some("/h".into())),
            PathBuf::from("/h/.claude")
        );
    }

    #[test]
    fn only_top_level_transcripts_count() {
        let config = AgentsConfig {
            claude_dir: "/nowhere/claude".into(),
            events_dir: "/nowhere/events".into(),
            tick: AGENTS_TICK,
            startup_window: AGENTS_STARTUP_WINDOW,
        };
        let filter = PathFilter::new(&config);
        let event = |p: &str| {
            Ok(
                Event::new(EventKind::Modify(notify::event::ModifyKind::Any))
                    .add_path(PathBuf::from(p)),
            )
        };
        let kinds = |p: &str| {
            filter
                .classify(event(p))
                .into_iter()
                .map(|m| format!("{m:?}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds("/nowhere/claude/projects/-r/s1.jsonl"),
            ["Transcript(\"/nowhere/claude/projects/-r/s1.jsonl\")"]
        );
        assert!(kinds("/nowhere/claude/projects/-r/s1/subagents/a.jsonl").is_empty());
        assert!(kinds("/nowhere/claude/projects/-r/notes.txt").is_empty());
        assert_eq!(kinds("/nowhere/events/1-2.json"), ["Hooks"]);
        assert_eq!(kinds("/nowhere/claude/projects"), ["Rescan"]);
    }
}
