//! The agents service (spec "Architecture"): one task that keeps the state
//! of every Claude Code session and maps it to the registry entries.
//!
//! Inputs:
//! - Transcripts `<claude dir>/projects/<dir>/<session id>.jsonl` of every
//!   watched Claude dir (the default one first, then the extra ones from the
//!   settings; [`Agents::set_claude_dirs`] changes the list at runtime).
//!   Only one level deep; deeper files belong to subagents and are never
//!   parsed as transcripts.
//! - Subagent files `<projects>/<dir>/<session id>/subagents/agent-<agent
//!   id>.jsonl` and `.meta.json`: per session, the newest mtime (activity
//!   for the stale rule, and [`AgentInfo::subagents_changed_at`]) and the
//!   agents whose `meta.json` says `finished` (no longer pending). Only
//!   stat'd, except `meta.json` (read, at most [`META_MAX_BYTES`]). Startup,
//!   every full rescan and every fresh open of a transcript stat the files of
//!   that session's pending background subagents; a watcher event updates
//!   the file it names (for a session already known), whichever subagent it
//!   belongs to. A subagent `.jsonl` is read only by [`Agents::detail`]: per
//!   session a cache (`SubagentCache`) lists the session's `subagents`
//!   folder, re-reads a `meta.json` whose mtime or size changed and reads the
//!   new lines of each transcript (`TailReader`, like the session's own);
//!   a finished subagent is read to its end once and its reader dropped. The
//!   state lock is not held during that I/O. The tick drops a cache not asked
//!   for in `SUBAGENT_CACHE_IDLE`.
//!   Startup (and every full rescan) opens the untracked ones modified
//!   within `startup_window`; a change to any transcript opens it (an old
//!   session that resumes) or reads what was appended. A truncated file
//!   starts over with a new tracker. A session is keyed by its Claude dir
//!   and the file stem (the session id), so the same id in two dirs stays
//!   two sessions; lookups by id alone ([`Agents::detail`],
//!   [`Agents::hide`]) take the first match in dir order.
//! - Hook drop files `<events dir>/*.json` (names starting with `.` are the
//!   hook's temp files), one folder shared by every Claude dir. Event time
//!   is the file's mtime; files older than [`HOOK_FILE_MAX_AGE`] are deleted
//!   unread, the others are parsed and deleted. An event belongs to the
//!   watched dir its `transcript_path` lies in (an event of an unwatched dir
//!   is dropped); without a path, to the first dir that has the session,
//!   else the default dir. Per session the newest state-bearing hook event
//!   (never an `Other` one), the time of the newest hook of any kind,
//!   whether any hook was seen and the latest `SessionEnd` time are kept.
//!   A session's hooks count only while its dir has them installed
//!   ([`Agents::set_hooks_installed_dirs`]).
//! - Codex hook drop files `<events dir>/codex/<hash of the home>/<pid>-<n>-
//!   <epoch>.json`: same age, temp-file and merge rules. The folder alone
//!   names the home ([`codex_events_dir`]); a folder of no watched home is
//!   left unread and cleaned once its files are stale, and no Claude
//!   fallback ever applies. The pid in the name (the `codex` process) is
//!   recorded per session until `SessionEnd`; while that process runs (and
//!   started no later than the hook, with slack) the session is
//!   [`AgentInfo::open`]. Codex `open` never comes from a lock probe.
//! - Session files `<claude dir>/sessions/<pid>.json`: on every rescan and
//!   tick, the sessions whose pid still runs as that session
//!   ([`live_session_ids`]) give [`AgentInfo::open`]; startup also opens a
//!   transcript older than `startup_window` when its session is live.
//! - Codex rollouts `<codex home>/sessions/<y>/<m>/<d>/rollout-<date>-<thread
//!   id>.jsonl` of every Codex home, keyed by the home and the thread id in
//!   the file name ([`codex_session_key`]); same startup window and tail
//!   rules as Claude transcripts. A thread Codex runs for itself or a
//!   subagent thread is tracked but never listed. Titles come from
//!   `<codex home>/session_index.jsonl` (last `thread_name` per id), read at
//!   every scan of the home and on every change of the file.
//!
//! Watching: per Claude dir one recursive `notify` watcher on `projects`
//! (per Codex home on `sessions`, plus the home itself, non-recursive, for
//! `session_index.jsonl`), and one recursive on the events dir. The callbacks send
//! [`Msg`]s over a bounded channel; a full channel sets `overflow`, which the task turns into a
//! full rescan. When `projects` does not exist yet, nothing is created in
//! the Claude dir: the Claude dir itself is watched (non-recursive, only
//! when it exists) and every tick retries, so `projects` is picked up once
//! it appears. The tick retries and scans only the dirs without a
//! `projects` watcher, never the watched ones.
//!
//! Output: every change arms a 150 ms debounce; the emit re-derives every
//! session with `clock.now()` and emits `CoreEvent::AgentsChanged` (agents
//! sorted by session id) only when the list changed, then fires
//! `on_active_changed` for each repo whose active flag flipped. The tick
//! (`config.tick`) re-reads the live sessions and re-derives the same way
//! (may need you, stale, open). File I/O
//! runs on `spawn_blocking`; errors are logged and skipped.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use time::OffsetDateTime;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, Notify};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::codex_install::codex_events_dir;
use super::compact::{self, CompactConfig};
use super::locate::{
    live_session_ids, locate, locate_codex, MacProcTable, ProcTable, START_SLACK_SECS,
};
use super::notify::{due_notices, new_waits, WaitKey};
use super::state::{
    derive, merge_hook, parse_codex_hook_file, parse_hook_file, pending_background,
    pending_commands, Background, HookEvent, HookKind,
};
use super::subagents::{merge_subagents, parse_meta, SubagentFiles, SubagentMeta, SubagentSummary};
use super::tail::{TailRead, TailReader};
use super::tracker::Tracker;
use super::transcript::{one_line, TranscriptState};
use super::{
    AgentDetail, AgentHost, AgentInfo, AgentList, AgentState, AgentTool, CacheNotice, SubagentInfo,
    SubagentState, WaitNotice, FULL_READ_LIMIT, STALE_AFTER, TAIL_WINDOW, TITLE_MAX_CHARS,
};
use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::providers::AgentProvider;
use crate::runtime::clock::Clock;
use crate::runtime::events::{CoreEvent, EventSink};
use crate::settings::expand_home;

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
/// A subagent `meta.json` larger than this is not read.
const META_MAX_BYTES: u64 = 64 * 1024;
/// A session's subagent cache not asked for in this long is dropped.
const SUBAGENT_CACHE_IDLE: time::Duration = time::Duration::minutes(10);

/// Folders and timings of the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentsConfig {
    /// Claude Code config dirs (transcripts in `projects`, `settings.json`),
    /// the default one first; see [`effective_claude_dirs`].
    pub claude_dirs: Vec<PathBuf>,
    /// Codex homes (`sessions`, `config.toml`), the default one first.
    pub codex_dirs: Vec<PathBuf>,
    /// Hook drop folder, `<data dir>/agent-events`.
    pub events_dir: PathBuf,
    pub tick: Duration,
    pub startup_window: Duration,
    /// Initial value of [`Agents::set_notify_cache_expiring`], applied
    /// before the first scan.
    pub notify_cache_expiring: bool,
    /// Initial value of [`Agents::set_notify_waiting`].
    pub notify_waiting: bool,
}

impl AgentsConfig {
    /// The default Claude dir (the first one); empty when there is none.
    pub fn default_claude_dir(&self) -> &Path {
        self.claude_dirs
            .first()
            .map_or(Path::new(""), PathBuf::as_path)
    }

    /// The default Codex home (the first one); empty when there is none.
    pub fn default_codex_dir(&self) -> &Path {
        self.codex_dirs
            .first()
            .map_or(Path::new(""), PathBuf::as_path)
    }

    /// The default Claude dir from `CLAUDE_CONFIG_DIR` (non-empty) else `$HOME/.claude`.
    ///
    /// `ProcEnv` only carries the login shell's `PATH` today, so both
    /// variables are read from the process environment.
    pub fn from_env(_env: &ProcEnv, data_dir: &Path) -> AgentsConfig {
        AgentsConfig::from_process(data_dir)
    }

    /// [`Self::from_env`] without a [`ProcEnv`] (it is not used).
    pub fn from_process(data_dir: &Path) -> AgentsConfig {
        AgentsConfig {
            claude_dirs: vec![claude_dir_from(
                std::env::var_os("CLAUDE_CONFIG_DIR"),
                std::env::var_os("HOME"),
            )],
            codex_dirs: vec![codex_home_from(
                std::env::var_os("CODEX_HOME"),
                std::env::var_os("HOME"),
            )],
            events_dir: data_dir.join("agent-events"),
            tick: AGENTS_TICK,
            startup_window: AGENTS_STARTUP_WINDOW,
            notify_cache_expiring: true,
            notify_waiting: false,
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

/// The default Codex home from `CODEX_HOME` (non-empty) else `$HOME/.codex`.
fn codex_home_from(codex_home: Option<OsString>, home: Option<OsString>) -> PathBuf {
    if let Some(dir) = codex_home.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    home.filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".codex")
}

/// `base` (kept as is, the default dir first) followed by the absolute
/// `extras` (after [`expand_home`]; relative ones are skipped), without
/// duplicates: two entries are the same dir when their canonical paths
/// match, or their paths when a dir does not exist.
pub fn effective_claude_dirs(
    base: &[PathBuf],
    extras: &[String],
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let extras = extras
        .iter()
        .map(|e| expand_home(e.trim(), home))
        .filter(|p| p.is_absolute())
        .map(|p| p.components().collect::<PathBuf>());
    let mut seen = HashSet::new();
    base.iter()
        .cloned()
        .chain(extras)
        .filter(|p| seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())))
        .collect()
}

/// Shell command resuming a session; a session of a non-default Claude dir
/// runs with `CLAUDE_CONFIG_DIR` set to that dir.
pub fn resume_command(session_id: &str, claude_dir: &Path, default_dir: &Path) -> String {
    let cmd = format!("claude --resume {}", shell_words::quote(session_id));
    if claude_dir == default_dir {
        return cmd;
    }
    let dir = claude_dir.to_string_lossy();
    format!("CLAUDE_CONFIG_DIR={} {cmd}", shell_words::quote(&dir))
}

/// Shell command resuming a session of `tool`; a session of a non-default
/// home runs with `CLAUDE_CONFIG_DIR` / `CODEX_HOME` set to it.
pub fn resume_command_for(
    tool: AgentTool,
    session_id: &str,
    dir: &Path,
    default_dir: &Path,
) -> String {
    match tool {
        AgentTool::Claude => resume_command(session_id, dir, default_dir),
        AgentTool::Codex => {
            let cmd = format!("codex resume {}", shell_words::quote(session_id));
            if dir == default_dir {
                return cmd;
            }
            let dir = dir.to_string_lossy();
            format!("CODEX_HOME={} {cmd}", shell_words::quote(&dir))
        }
    }
}

/// A session: its Claude dir and id (the transcript's file stem).
type Key = (PathBuf, String);

type Callback = Box<dyn Fn(RepoId) + Send + Sync>;

/// What a watcher callback hands to the task.
#[derive(Debug)]
enum Msg {
    /// A transcript of the given Claude dir.
    Transcript(PathBuf, PathBuf),
    /// A subagent file of the given Claude dir.
    Subagent(PathBuf, PathBuf),
    /// `session_index.jsonl` of the given Codex home.
    Index(PathBuf),
    Hooks,
    Rescan,
}

/// See the module docs.
pub struct Agents {
    config: AgentsConfig,
    clock: Arc<dyn Clock>,
    sink: Arc<dyn EventSink>,
    /// Process lookup for [`AgentInfo::open`]; faked in tests.
    procs: Arc<dyn ProcTable + Send + Sync>,
    state: Mutex<State>,
    /// Open transcripts by session. Used only by the task's I/O.
    readers: Mutex<HashMap<Key, TailReader>>,
    callbacks: Mutex<Vec<Callback>>,
    /// `None` once shut down.
    watchers: Mutex<Option<Watchers>>,
    tx: mpsc::Sender<Msg>,
    /// Set when the channel was full: the task rescans everything.
    overflow: Arc<AtomicBool>,
    /// Wakes the task for a (debounced) emit or an overflow.
    wake: Arc<Notify>,
    task: Mutex<Option<AbortHandle>>,
    /// Scans per Claude dir, see [`Agents::scan_count`].
    scans: Mutex<HashMap<PathBuf, u64>>,
    /// Emit [`CoreEvent::AgentCacheExpiring`] (setting
    /// `agents_notify_cache_expiring`).
    notify_cache: AtomicBool,
    /// Emit [`CoreEvent::AgentWaiting`] (setting `agents_notify_waiting`).
    notify_waiting: AtomicBool,
    /// When the service started; earlier waits are never noticed.
    started_at: OffsetDateTime,
}

#[derive(Default)]
struct Watchers {
    /// By Claude dir or Codex home.
    dirs: HashMap<PathBuf, DirWatchers>,
    events: Option<RecommendedWatcher>,
}

#[derive(Default)]
struct DirWatchers {
    /// On `projects` (Claude) or `sessions` (Codex), recursive.
    transcripts: Option<RecommendedWatcher>,
    /// On the home, non-recursive: while `transcripts` is missing, and
    /// always for a Codex home (its `session_index.jsonl`).
    home: Option<RecommendedWatcher>,
}

#[derive(Default)]
struct State {
    repos: Vec<(RepoId, PathBuf)>,
    /// Watched Claude dirs, the default one first.
    dirs: Vec<PathBuf>,
    /// Known Codex homes, the default one first.
    codex_dirs: Vec<PathBuf>,
    sessions: HashMap<Key, Session>,
    /// Canonical form of each cwd seen (the path itself when that fails).
    canon: HashMap<PathBuf, PathBuf>,
    /// Claude dirs and Codex homes that have the hooks installed.
    hooks_installed: HashSet<PathBuf>,
    /// Auto-compact settings per Claude dir, re-read when a file's stamp changes.
    compact: HashMap<PathBuf, (compact::Stamp, CompactConfig)>,
    /// The last emitted list.
    list: AgentList,
    /// Waits already given a cache-expiry notice.
    notified: HashSet<WaitKey>,
    /// Waits already seen by [`new_waits`].
    seen_waits: HashSet<WaitKey>,
    /// Sessions whose `claude` process runs (from each dir's `sessions`).
    live: HashSet<Key>,
    /// Codex sessions: the `codex` process named by their latest hook file
    /// and that hook's time.
    codex_pids: HashMap<Key, (u32, OffsetDateTime)>,
    /// Codex sessions whose recorded process still runs.
    codex_live: HashSet<Key>,
    /// Per Codex home, the latest `thread_name` of each thread id in its
    /// `session_index.jsonl`.
    codex_titles: HashMap<PathBuf, HashMap<String, String>>,
}

impl State {
    /// Claude dirs, then Codex homes.
    fn all_dirs(&self) -> Vec<PathBuf> {
        self.dirs.iter().chain(&self.codex_dirs).cloned().collect()
    }

    fn tool_of(&self, dir: &Path) -> Option<AgentTool> {
        if self.dirs.iter().any(|d| d == dir) {
            Some(AgentTool::Claude)
        } else if self.codex_dirs.iter().any(|d| d == dir) {
            Some(AgentTool::Codex)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Session {
    tracker: Tracker,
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
    /// Listed `state_since` when hidden: a new wait (a hook-only permission
    /// request, say) changes it without a new transcript entry.
    hidden_since: Option<OffsetDateTime>,
    /// Newest mtime of the session's subagent files.
    subagent_at: Option<OffsetDateTime>,
    /// Newest mtime of each subagent's files, by agent id.
    subagent_files: HashMap<String, OffsetDateTime>,
    /// Newest output file mtime of each pending background command, by task id.
    command_files: HashMap<String, OffsetDateTime>,
    /// Subagents whose `meta.json` says they finished.
    finished: HashSet<String>,
    /// The transcript last read for this session.
    transcript: Option<PathBuf>,
    /// Subagent files read for the detail; `None` until asked for (or evicted).
    subagent_cache: Option<SubagentCache>,
}

/// A session's subagent files as read by [`Agents::detail`].
struct SubagentCache {
    /// Time of the last `detail()` for the session.
    asked_at: OffsetDateTime,
    /// By agent id.
    agents: HashMap<String, CachedSubagent>,
}

#[derive(Default)]
struct CachedSubagent {
    meta: Option<SubagentMeta>,
    /// (mtime, size) of the `meta.json` last read.
    meta_stamp: Option<(SystemTime, u64)>,
    summary: SubagentSummary,
    /// Set while the subagent's transcript is followed; dropped once complete.
    reader: Option<TailReader>,
    /// Finished and its transcript read to the end: never read again.
    complete: bool,
    /// Newest mtime of its files.
    file_at: Option<OffsetDateTime>,
}

impl SubagentCache {
    fn new(asked_at: OffsetDateTime) -> SubagentCache {
        SubagentCache {
            asked_at,
            agents: HashMap::new(),
        }
    }

    /// Lists `folder` (`<session>/subagents`) and brings every subagent up to
    /// date. `ended`: the subagents the parent transcript says ended.
    fn refresh(&mut self, folder: &Path, ended: &HashSet<String>) {
        let entries = match fs::read_dir(folder) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.agents.clear();
                return;
            }
            Err(e) => return log_io("list", folder, &e),
        };
        // By agent id: (meta.json, transcript), each with its metadata.
        type Found = (
            Option<(PathBuf, fs::Metadata)>,
            Option<(PathBuf, fs::Metadata)>,
        );
        let mut found: HashMap<String, Found> = HashMap::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some((_, id, kind)) = subagent_file(&path) else {
                continue;
            };
            let Ok(m) = entry.metadata() else {
                continue;
            };
            let slot = found.entry(id).or_default();
            match kind {
                SubagentFile::Meta => slot.0 = Some((path, m)),
                SubagentFile::Transcript => slot.1 = Some((path, m)),
            }
        }
        self.agents.retain(|id, _| found.contains_key(id));
        for (id, (meta, transcript)) in found {
            let c = self.agents.entry(id.clone()).or_default();
            c.file_at = [&meta, &transcript]
                .into_iter()
                .flatten()
                .filter_map(|(_, m)| m.modified().ok())
                .map(OffsetDateTime::from)
                .max();
            c.refresh_meta(meta.as_ref());
            if let Some((path, _)) = &transcript {
                let finished = c.meta.as_ref().is_some_and(|m| m.finished) || ended.contains(&id);
                c.read_transcript(path, finished);
            }
        }
    }

    fn files(&self) -> HashMap<String, SubagentFiles> {
        self.agents
            .iter()
            .map(|(id, c)| {
                let files = SubagentFiles {
                    meta: c.meta.clone(),
                    summary: c.summary.clone(),
                    file_at: c.file_at,
                };
                (id.clone(), files)
            })
            .collect()
    }

    fn open_readers(&self) -> usize {
        self.agents.values().filter(|c| c.reader.is_some()).count()
    }
}

impl CachedSubagent {
    /// Re-reads the `meta.json` when its mtime or size changed. The stamp is
    /// kept only once the file was read, so a failed read is retried.
    fn refresh_meta(&mut self, file: Option<&(PathBuf, fs::Metadata)>) {
        let Some((path, m)) = file else {
            self.meta = None;
            self.meta_stamp = None;
            return;
        };
        let stamp = m.modified().ok().map(|t| (t, m.len()));
        if stamp.is_some() && stamp == self.meta_stamp {
            return;
        }
        if m.len() > META_MAX_BYTES {
            self.meta = None;
            self.meta_stamp = stamp;
            return;
        }
        match fs::read(path) {
            Ok(bytes) => {
                self.meta = parse_meta(&bytes);
                self.meta_stamp = stamp;
            }
            Err(e) => {
                if e.kind() == io::ErrorKind::NotFound {
                    self.meta = None;
                } else {
                    log_io("read", path, &e);
                }
                self.meta_stamp = None;
            }
        }
    }

    /// Reads what was appended to the transcript (all of it the first time or
    /// after a truncation); once `finished`, drops the reader for good.
    fn read_transcript(&mut self, path: &Path, finished: bool) {
        if self.complete {
            return;
        }
        let lines = match self.reader.as_mut().map(TailReader::read_new) {
            Some(Ok(TailRead::Lines(lines))) => lines,
            Some(Err(e)) => {
                if e.kind() == io::ErrorKind::NotFound {
                    self.reader = None;
                } else {
                    log_io("read", path, &e);
                }
                return;
            }
            Some(Ok(TailRead::Truncated)) | None => {
                match TailReader::open(path, FULL_READ_LIMIT, TAIL_WINDOW) {
                    Ok((reader, lines)) => {
                        self.reader = Some(reader);
                        self.summary = SubagentSummary::default();
                        lines
                    }
                    Err(e) => {
                        if e.kind() != io::ErrorKind::NotFound {
                            log_io("open", path, &e);
                        }
                        return;
                    }
                }
            }
        };
        for line in &lines {
            self.summary.apply_line(line);
        }
        if finished {
            self.reader = None;
            self.complete = true;
        }
    }
}

/// I/O the task runs on `spawn_blocking`.
#[derive(Default)]
struct Work {
    rescan: bool,
    /// Tick: retry the watchers of the dirs without a `projects` watcher
    /// and scan only those dirs.
    retry: bool,
    hooks: bool,
    /// Tick: re-check which sessions have a live process.
    live: bool,
    /// Tick: stat the output files of pending background commands.
    commands: bool,
    /// (Claude dir, transcript path).
    transcripts: BTreeSet<(PathBuf, PathBuf)>,
    /// (Claude dir, subagent file path).
    subagents: BTreeSet<(PathBuf, PathBuf)>,
    /// Codex homes whose `session_index.jsonl` changed.
    indexes: BTreeSet<PathBuf>,
}

impl Work {
    fn add(&mut self, msg: Msg) {
        match msg {
            Msg::Transcript(dir, p) => {
                self.transcripts.insert((dir, p));
            }
            Msg::Subagent(dir, p) => {
                self.subagents.insert((dir, p));
            }
            Msg::Index(home) => {
                self.indexes.insert(home);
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
        Agents::with_procs(config, clock, sink, Arc::new(MacProcTable))
    }

    /// [`Agents::new`] with a given process table.
    pub fn with_procs(
        config: AgentsConfig,
        clock: Arc<dyn Clock>,
        sink: Arc<dyn EventSink>,
        procs: Arc<dyn ProcTable + Send + Sync>,
    ) -> Arc<Agents> {
        if let Err(e) = fs::create_dir_all(&config.events_dir) {
            eprintln!(
                "Ramuri: agents: could not create {}: {e}",
                config.events_dir.display()
            );
        }
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let state = State {
            dirs: config.claude_dirs.clone(),
            codex_dirs: config.codex_dirs.clone(),
            ..State::default()
        };
        let notify_cache = AtomicBool::new(config.notify_cache_expiring);
        let notify_waiting = AtomicBool::new(config.notify_waiting);
        let started_at = clock.now();
        let svc = Arc::new(Agents {
            config,
            clock,
            sink,
            procs,
            state: Mutex::new(state),
            readers: Mutex::new(HashMap::new()),
            callbacks: Mutex::new(Vec::new()),
            watchers: Mutex::new(Some(Watchers::default())),
            tx,
            overflow: Arc::new(AtomicBool::new(false)),
            wake: Arc::new(Notify::new()),
            task: Mutex::new(None),
            scans: Mutex::new(HashMap::new()),
            notify_cache,
            notify_waiting,
            started_at,
        });
        let events = svc.watch(&svc.config.events_dir, RecursiveMode::Recursive, None);
        if let Some(w) = svc.watchers.lock().unwrap().as_mut() {
            w.events = events;
        }
        svc.ensure_watchers();
        let task = tokio::spawn(svc.clone().run(rx)).abort_handle();
        *svc.task.lock().unwrap() = Some(task);
        svc
    }

    /// Turns cache-expiry notices on or off. Waits that come due while off
    /// are still recorded, so turning it on never notices them late.
    pub fn set_notify_cache_expiring(&self, on: bool) {
        self.notify_cache.store(on, Ordering::Release);
    }

    /// Turns new-wait notices on or off. Waits that start while off are
    /// still recorded, so turning it on never notices them late.
    pub fn set_notify_waiting(&self, on: bool) {
        self.notify_waiting.store(on, Ordering::Release);
    }

    /// Every registry entry (main repos and linked worktrees), canonical roots.
    pub fn set_repos(&self, repos: Vec<(RepoId, PathBuf)>) {
        self.lock_state().repos = repos;
        self.wake.notify_one();
    }

    /// Detail of the first session with this id, in dir order, with its
    /// subagents read from the session's cache (see the module docs). The
    /// cache is moved out of the state while its files are read.
    pub fn detail(&self, session_id: &str) -> Option<AgentDetail> {
        let now = self.clock.now();
        let (key, folder, ended, mut cache) = {
            let mut st = self.lock_state();
            let key = first_key_any(&st, session_id)?;
            let s = st.sessions.get_mut(&key)?;
            let ended: HashSet<String> = s
                .tracker
                .view()
                .ended_background
                .into_iter()
                .map(|e| e.agent_id)
                .collect();
            let folder = s
                .transcript
                .as_ref()
                .filter(|_| matches!(s.tracker, Tracker::Claude(_)))
                .map(|t| t.with_extension("").join("subagents"));
            let cache = s
                .subagent_cache
                .take()
                .unwrap_or_else(|| SubagentCache::new(now));
            (key, folder, ended, cache)
        };
        cache.asked_at = now;
        if let Some(folder) = &folder {
            cache.refresh(folder, &ended);
        }
        let mut st = self.lock_state();
        let needs_permission = st.list.agents.iter().any(|a| {
            a.session_id == key.1 && a.home_dir == key.0 && a.state == AgentState::NeedsPermission
        });
        let mut kids: Vec<SubagentInfo> = st
            .sessions
            .iter()
            .filter(|((dir, _), _)| *dir == key.0)
            .filter_map(|(_, c)| c.tracker.codex())
            .filter(|t| {
                t.meta()
                    .is_some_and(|m| !m.internal && m.parent_thread_id.as_deref() == Some(&key.1))
            })
            .map(|t| t.subagent_info())
            .collect();
        kids.sort_by_key(|k| (k.state != SubagentState::Running, k.started_at));
        let s = st.sessions.get_mut(&key)?;
        let permission_agent = s
            .last_hook
            .as_ref()
            .filter(|h| needs_permission && matches!(h.kind, HookKind::Permission { .. }))
            .and_then(|h| h.agent_id.as_deref());
        let mut detail = s.tracker.detail(session_id);
        detail.subagents = merge_subagents(
            &s.tracker.view(),
            &cache.files(),
            s.closed_at,
            permission_agent,
            now,
        );
        s.subagent_cache = Some(cache);
        if matches!(s.tracker, Tracker::Codex(_)) {
            detail.subagents = kids;
        }
        let claude = matches!(s.tracker, Tracker::Claude(_));
        drop(st);
        detail.host = if claude {
            locate(&key.0, session_id, &MacProcTable)
        } else {
            self.codex_host_in(&key.0, session_id)
        };
        Some(detail)
    }

    /// Host of the live Codex session `session_id` (first home in dir
    /// order), from the pid its hooks named; `None` when unknown or dead.
    pub fn codex_host(&self, session_id: &str) -> Option<AgentHost> {
        let dir = first_key_any(&self.lock_state(), session_id)?.0;
        self.codex_host_in(&dir, session_id)
    }

    /// [`Self::codex_host`] for the session of one Codex home.
    pub fn codex_host_in(&self, dir: &Path, session_id: &str) -> Option<AgentHost> {
        let key = (dir.to_path_buf(), session_id.to_owned());
        let (pid, originator, source, cwd) = {
            let st = self.lock_state();
            let (pid, _) = *st.codex_pids.get(&key)?;
            let meta = st.sessions.get(&key)?.tracker.codex()?.meta();
            (
                pid,
                meta.and_then(|m| m.originator.clone()),
                meta.and_then(|m| m.source.clone()),
                meta.and_then(|m| m.cwd.clone()),
            )
        };
        locate_codex(
            pid,
            originator.as_deref(),
            source.as_deref(),
            cwd.as_deref(),
            self.procs.as_ref(),
        )
    }

    /// Subagent transcripts followed by a reader, over every session (tests).
    #[doc(hidden)]
    pub fn open_subagent_readers(&self) -> usize {
        self.lock_state()
            .sessions
            .values()
            .filter_map(|s| s.subagent_cache.as_ref())
            .map(SubagentCache::open_readers)
            .sum()
    }

    /// Drops the subagent caches not asked for in `SUBAGENT_CACHE_IDLE`.
    fn evict_subagent_caches(&self) {
        let oldest = self.clock.now() - SUBAGENT_CACHE_IDLE;
        for s in self.lock_state().sessions.values_mut() {
            if s.subagent_cache
                .as_ref()
                .is_some_and(|c| c.asked_at < oldest)
            {
                s.subagent_cache = None;
            }
        }
    }

    /// Hides a done or waiting agent (the first session with this id, in dir
    /// order) until it shows new activity; no-op for a working one.
    pub fn hide(&self, session_id: &str) {
        let mut st = self.lock_state();
        let Some(key) = first_key_any(&st, session_id) else {
            return;
        };
        let since = st
            .list
            .agents
            .iter()
            .find(|a| {
                a.session_id == session_id
                    && a.home_dir == key.0
                    && matches!(
                        a.state,
                        AgentState::Done | AgentState::NeedsPermission | AgentState::AsksQuestion
                    )
            })
            .map(|a| a.state_since);
        let Some((s, since)) = since.and_then(|t| st.sessions.get_mut(&key).map(|s| (s, t))) else {
            return;
        };
        s.hidden = true;
        s.hidden_entry = s.tracker.view().last_entry_at;
        s.hidden_since = Some(since);
        drop(st);
        self.wake.notify_one();
    }

    /// The Claude dirs (`settings.json`) and Codex homes (`config.toml`)
    /// that have the hooks installed.
    pub fn set_hooks_installed_dirs(&self, dirs: HashSet<PathBuf>) {
        let mut st = self.lock_state();
        if st.hooks_installed != dirs {
            st.hooks_installed = dirs;
            drop(st);
            self.wake.notify_one();
        }
    }

    /// The watched Claude dirs, the default one first.
    pub fn claude_dirs(&self) -> Vec<PathBuf> {
        self.lock_state().dirs.clone()
    }

    /// Replaces the watched Claude dirs (the default one first): an added
    /// dir is scanned like at startup, a removed one stops being watched and
    /// its sessions go. No-op when the list is the same.
    pub fn set_claude_dirs(&self, dirs: Vec<PathBuf>) {
        let all = {
            let mut st = self.lock_state();
            if st.dirs == dirs {
                return;
            }
            st.dirs = dirs;
            let all = st.all_dirs();
            st.sessions.retain(|(d, _), _| all.contains(d));
            drop(st);
            self.readers
                .lock()
                .unwrap()
                .retain(|(d, _), _| all.contains(d));
            all
        };
        if let Some(w) = self.watchers.lock().unwrap().as_mut() {
            w.dirs.retain(|d, _| all.contains(d));
        }
        if let Err(TrySendError::Full(_)) = self.tx.try_send(Msg::Rescan) {
            self.overflow.store(true, Ordering::Release);
            self.wake.notify_one();
        }
    }

    /// The Codex homes, the default one first.
    pub fn codex_dirs(&self) -> Vec<PathBuf> {
        self.lock_state().codex_dirs.clone()
    }

    /// Replaces the Codex homes: a removed one stops being known and its
    /// sessions go. No-op when the list is the same.
    pub fn set_codex_dirs(&self, dirs: Vec<PathBuf>) {
        let all = {
            let mut st = self.lock_state();
            if st.codex_dirs == dirs {
                return;
            }
            st.codex_dirs = dirs;
            let all = st.all_dirs();
            st.sessions.retain(|(d, _), _| all.contains(d));
            st.codex_titles.retain(|d, _| all.contains(d));
            st.codex_pids.retain(|(d, _), _| all.contains(d));
            st.codex_live.retain(|(d, _)| all.contains(d));
            drop(st);
            self.readers
                .lock()
                .unwrap()
                .retain(|(d, _), _| all.contains(d));
            all
        };
        if let Some(w) = self.watchers.lock().unwrap().as_mut() {
            w.dirs.retain(|d, _| all.contains(d));
        }
        if let Err(TrySendError::Full(_)) = self.tx.try_send(Msg::Rescan) {
            self.overflow.store(true, Ordering::Release);
            self.wake.notify_one();
        }
    }

    /// The tool whose home `dir` is; `None` when it is not a known home.
    pub fn tool_of(&self, dir: &Path) -> Option<AgentTool> {
        self.lock_state().tool_of(dir)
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
                    self.evict_subagent_caches();
                    let work = Work {
                        retry: !self.projects_watched(),
                        live: true,
                        commands: true,
                        ..Work::default()
                    };
                    self.clone().process(work).await;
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
        if work.rescan || work.live {
            self.refresh_live();
        }
        if work.rescan {
            self.ensure_watchers();
            self.scan_projects();
        } else if work.retry {
            let pending = self.unwatched_dirs();
            self.ensure_watchers();
            for dir in pending {
                self.scan_dir(&dir);
            }
        }
        for (dir, path) in &work.transcripts {
            self.read_transcript(dir, path, false);
        }
        for (dir, path) in &work.subagents {
            self.read_subagent(dir, path);
        }
        for home in &work.indexes {
            self.read_index(home);
        }
        if work.rescan || work.hooks {
            self.read_hooks();
        }
        if work.rescan || work.live || work.hooks {
            self.refresh_codex_live();
        }
        if work.rescan || work.commands {
            self.refresh_command_files();
        }
    }

    /// Marks live the Codex sessions whose recorded `codex` process still
    /// runs and started no later than [`START_SLACK_SECS`] after the hook
    /// that named it (an older pid reused by a newer process does not
    /// count); forgets the others. No lock probe: `open` comes only from
    /// hooks.
    fn refresh_codex_live(&self) {
        let pids: Vec<(Key, (u32, OffsetDateTime))> = self
            .lock_state()
            .codex_pids
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let (alive, gone): (Vec<_>, Vec<_>) = pids.into_iter().partition(|(_, (pid, at))| {
            self.procs
                .info(*pid)
                .and_then(|i| i.start_secs)
                .is_some_and(|s| s <= at.unix_timestamp() + START_SLACK_SECS)
        });
        let mut st = self.lock_state();
        for (key, rec) in gone {
            if st.codex_pids.get(&key) == Some(&rec) {
                st.codex_pids.remove(&key);
            }
        }
        st.codex_live = alive.into_iter().map(|(k, _)| k).collect();
    }

    /// Stats the output file of every pending background command (its sign
    /// of life). The state lock is not held during the I/O.
    fn refresh_command_files(&self) {
        let wanted: Vec<(Key, String, PathBuf)> = self
            .lock_state()
            .sessions
            .iter()
            .flat_map(|(key, s)| {
                s.tracker.background_commands().iter().filter_map(|c| {
                    c.output
                        .clone()
                        .map(|p| (key.clone(), c.task_id.clone(), p))
                })
            })
            .collect();
        let seen: Vec<(Key, String, OffsetDateTime)> = wanted
            .into_iter()
            .filter_map(|(key, id, path)| {
                let m = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
                Some((key, id, OffsetDateTime::from(m)))
            })
            .collect();
        let mut st = self.lock_state();
        for s in st.sessions.values_mut() {
            let pending: HashSet<&str> = s
                .tracker
                .background_commands()
                .iter()
                .map(|c| c.task_id.as_str())
                .collect();
            s.command_files
                .retain(|id, _| pending.contains(id.as_str()));
        }
        for (key, id, at) in seen {
            if let Some(s) = st.sessions.get_mut(&key) {
                s.command_files.insert(id, at);
            }
        }
    }

    /// Re-reads which sessions of every watched dir have a live process.
    fn refresh_live(&self) {
        let mut live = HashSet::new();
        for dir in self.claude_dirs() {
            for id in live_session_ids(&dir, self.procs.as_ref()) {
                live.insert((dir.clone(), id));
            }
        }
        self.lock_state().live = live;
    }

    /// Reads every tracked transcript and opens the untracked recent ones
    /// (or older ones whose process still runs), in every Claude dir and
    /// Codex home.
    fn scan_projects(&self) {
        let dirs = self.lock_state().all_dirs();
        for dir in dirs {
            self.scan_dir(&dir);
        }
    }

    /// [`Self::scan_projects`] for one Claude dir or Codex home.
    fn scan_dir(&self, dir: &Path) {
        *self
            .scans
            .lock()
            .unwrap()
            .entry(dir.to_path_buf())
            .or_default() += 1;
        match self.tool_of(dir) {
            Some(AgentTool::Claude) => self.scan_claude(dir),
            Some(AgentTool::Codex) => self.scan_codex(dir),
            None => {}
        }
    }

    /// Reads the titles of `session_index.jsonl`, then every tracked rollout
    /// `sessions/<y>/<m>/<d>/rollout-*.jsonl`, and opens the untracked
    /// recent ones.
    fn scan_codex(&self, home: &Path) {
        self.read_index(home);
        let oldest = self.clock.now() - self.config.startup_window;
        let days = subdirs(&home.join("sessions"))
            .flat_map(|y| subdirs(&y))
            .flat_map(|m| subdirs(&m));
        let mut all: HashMap<String, PathBuf> = HashMap::new();
        for day in days {
            let Ok(files) = fs::read_dir(&day) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                let Some(id) = codex_session_key(&path) else {
                    continue;
                };
                all.insert(id.clone(), path.clone());
                let key = (home.to_path_buf(), id);
                let tracked = self.readers.lock().unwrap().contains_key(&key);
                let recent = || {
                    file.metadata()
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| OffsetDateTime::from(t) >= oldest)
                };
                if tracked || recent() {
                    self.read_transcript(home, &path, true);
                }
            }
        }
        // A child's parent may be older than the window: open it too.
        let parents: HashSet<String> = {
            let st = self.lock_state();
            st.sessions
                .iter()
                .filter(|((dir, _), _)| dir == home)
                .filter_map(|(_, s)| s.tracker.codex()?.meta()?.parent_thread_id.clone())
                .filter(|p| !st.sessions.contains_key(&(home.to_path_buf(), p.clone())))
                .collect()
        };
        for parent in parents {
            if let Some(path) = all.get(&parent) {
                self.read_transcript(home, path, true);
            }
        }
    }

    /// Reads `<home>/session_index.jsonl` into the home's titles and gives
    /// each tracked session of that home its title (none when missing).
    fn read_index(&self, home: &Path) {
        let path = home.join("session_index.jsonl");
        let titles = match fs::read_to_string(&path) {
            Ok(text) => parse_index(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return log_io("read", &path, &e),
        };
        let mut st = self.lock_state();
        if !st.codex_dirs.iter().any(|d| d == home) {
            return;
        }
        for ((dir, id), s) in st.sessions.iter_mut() {
            if let (true, Tracker::Codex(t)) = (dir == home, &mut s.tracker) {
                t.set_index_title(titles.get(id).cloned());
            }
        }
        st.codex_titles.insert(home.to_path_buf(), titles);
    }

    /// [`Self::scan_dir`] for a Claude dir.
    fn scan_claude(&self, claude_dir: &Path) {
        let Ok(dirs) = fs::read_dir(claude_dir.join("projects")) else {
            return;
        };
        let oldest = self.clock.now() - self.config.startup_window;
        let live: HashSet<String> = self
            .lock_state()
            .live
            .iter()
            .filter(|(d, _)| d == claude_dir)
            .map(|(_, id)| id.clone())
            .collect();
        for dir in dirs.flatten() {
            let Ok(files) = fs::read_dir(dir.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                let Some(id) = session_key(&path) else {
                    continue;
                };
                let key = (claude_dir.to_path_buf(), id);
                let tracked = self.readers.lock().unwrap().contains_key(&key);
                let recent = || {
                    file.metadata()
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| OffsetDateTime::from(t) >= oldest)
                };
                if tracked || live.contains(&key.1) || recent() {
                    self.read_transcript(claude_dir, &path, true);
                }
            }
        }
    }

    /// How many times `claude_dir`'s `projects` was scanned (tests).
    #[doc(hidden)]
    pub fn scan_count(&self, claude_dir: &Path) -> u64 {
        self.scans
            .lock()
            .unwrap()
            .get(claude_dir)
            .copied()
            .unwrap_or(0)
    }

    /// Opens or tails one transcript of `claude_dir` and feeds its new lines
    /// to the session. Skipped once the dir is no longer watched. When
    /// `check_subagents` (or the transcript was opened afresh), the files of
    /// its pending background subagents are read too.
    fn read_transcript(&self, claude_dir: &Path, path: &Path, check_subagents: bool) {
        let Some(tool) = self.tool_of(claude_dir) else {
            return;
        };
        let id = match tool {
            AgentTool::Claude => session_key(path),
            AgentTool::Codex => codex_session_key(path),
        };
        let Some(id) = id else {
            return;
        };
        let key = (claude_dir.to_path_buf(), id);
        let mut readers = self.readers.lock().unwrap();
        let read = readers.get_mut(&key).map(TailReader::read_new);
        // `Some(partial)` when the transcript was (re)opened.
        let (opened, lines) = match read {
            Some(Ok(TailRead::Lines(lines))) => (None, lines),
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
                        let partial = reader.started_mid_file();
                        readers.insert(key.clone(), reader);
                        (Some(partial), lines)
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return,
                    Err(e) => return log_io("open", path, &e),
                }
            }
        };
        drop(readers);
        // A Codex rollout read from a tail window misses its `session_meta`
        // (only on line 1), without which it is never listed.
        let head = match opened {
            Some(true) if tool == AgentTool::Codex => first_line(path, FIRST_LINE_LIMIT),
            _ => None,
        };
        let mut st = self.lock_state();
        if !st.all_dirs().iter().any(|d| d == claude_dir) {
            // Removed while reading.
            drop(st);
            self.readers.lock().unwrap().remove(&key);
            return;
        }
        let index_title = st
            .codex_titles
            .get(claude_dir)
            .and_then(|t| t.get(&key.1))
            .cloned();
        let session = st.sessions.entry(key).or_insert_with(|| Session {
            tracker: Tracker::new(tool),
            ..Session::default()
        });
        session.transcript = Some(path.to_path_buf());
        let fresh = opened.is_some();
        if let Some(partial) = opened {
            session.tracker = Tracker::new(tool);
            if partial {
                session.tracker.set_partial();
            }
            if let Tracker::Codex(t) = &mut session.tracker {
                t.set_index_title(index_title);
            }
        }
        for line in head.iter().chain(&lines) {
            session.tracker.apply_line(line);
        }
        if !(check_subagents || fresh) || tool != AgentTool::Claude {
            return;
        }
        let pending: Vec<String> = session
            .tracker
            .background()
            .iter()
            .filter(|b| !session.finished.contains(&b.agent_id))
            .map(|b| b.agent_id.clone())
            .collect();
        drop(st);
        let folder = path.with_extension("").join("subagents");
        for id in pending {
            for ext in ["jsonl", "meta.json"] {
                self.read_subagent(claude_dir, &folder.join(format!("agent-{id}.{ext}")));
            }
        }
    }

    /// Records one subagent file of a known session: its mtime and, for a
    /// `meta.json`, whether the subagent finished. Never reads a subagent
    /// transcript; a missing file is skipped silently.
    fn read_subagent(&self, claude_dir: &Path, path: &Path) {
        let Some((session_id, agent_id, kind)) = subagent_file(path) else {
            return;
        };
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return,
            Err(e) => return log_io("stat", path, &e),
        };
        let at = meta.modified().ok().map(OffsetDateTime::from);
        let finished = kind == SubagentFile::Meta
            && meta.len() <= META_MAX_BYTES
            && match fs::read(path) {
                Ok(bytes) => meta_finished(&bytes) == Some(true),
                Err(e) => {
                    if e.kind() != io::ErrorKind::NotFound {
                        log_io("read", path, &e);
                    }
                    false
                }
            };
        let mut st = self.lock_state();
        let key = (claude_dir.to_path_buf(), session_id);
        let Some(s) = st.sessions.get_mut(&key) else {
            return;
        };
        s.subagent_at = s.subagent_at.max(at);
        if let Some(at) = at {
            let newest = s.subagent_files.entry(agent_id.clone()).or_insert(at);
            *newest = (*newest).max(at);
        }
        if finished {
            s.finished.insert(agent_id);
        }
    }

    /// Replays the drop folders: stale files deleted unread, others parsed
    /// and deleted. Claude files lie in the events dir itself, Codex ones in
    /// `codex/<hash>/`, which names their home (see [`Self::read_codex_hooks`]).
    fn read_hooks(&self) {
        let dir = &self.config.events_dir;
        let now = self.clock.now();
        let mut events: Vec<HookEvent> = match drain_drop_files(dir, now, false) {
            Ok(files) => files
                .into_iter()
                .filter_map(|f| parse_hook_file(&f.bytes, f.at))
                .collect(),
            Err(e) => {
                log_io("list", dir, &e);
                Vec::new()
            }
        };
        self.read_codex_hooks(now);
        if events.is_empty() {
            return;
        }
        events.sort_by_key(|e| e.at);
        let dirs: Vec<(PathBuf, Vec<PathBuf>)> = self
            .claude_dirs()
            .into_iter()
            .map(|d| {
                let projects = projects_forms(&d);
                (d, projects)
            })
            .collect();
        let mut st = self.lock_state();
        for ev in events {
            let dir = match &ev.transcript_path {
                Some(p) => {
                    let paths = forms(p);
                    dirs.iter()
                        .find(|(_, projects)| {
                            projects
                                .iter()
                                .any(|f| paths.iter().any(|p| p.starts_with(f)))
                        })
                        .map(|(d, _)| d.clone())
                }
                None => first_key(&st, &ev.session_id)
                    .map(|(d, _)| d)
                    .or_else(|| st.dirs.first().cloned()),
            };
            let Some(dir) = dir.filter(|d| st.all_dirs().contains(d)) else {
                continue;
            };
            let s = st.sessions.entry((dir, ev.session_id.clone())).or_default();
            apply_hook(s, ev);
        }
    }

    /// Reads the Codex drop folders `<events dir>/codex/<hash>/`. A folder
    /// belongs to the Codex home whose [`codex_events_dir`] it is; the files
    /// of a folder that matches no home are left unread and deleted once
    /// older than [`HOOK_FILE_MAX_AGE`]. Never falls back to another home or
    /// to a Claude dir. A file's pid (the first `-`-separated part of its
    /// name, the `codex` process) is recorded for the session by every
    /// event but `SessionEnd`, which forgets it.
    fn read_codex_hooks(&self, now: OffsetDateTime) {
        let root = self.config.events_dir.join("codex");
        let homes: Vec<PathBuf> = self.lock_state().codex_dirs.clone();
        let mut events: Vec<(PathBuf, HookEvent)> = Vec::new();
        for folder in subdirs(&root) {
            let home = homes
                .iter()
                .find(|h| codex_events_dir(&self.config.events_dir, h) == folder);
            let files = match drain_drop_files(&folder, now, home.is_none()) {
                Ok(f) => f,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    log_io("list", &folder, &e);
                    continue;
                }
            };
            let Some(home) = home else {
                continue;
            };
            for f in files {
                let pid = f.name.split('-').next().and_then(|p| p.parse().ok());
                if let Some(ev) = parse_codex_hook_file(&f.bytes, f.at, pid) {
                    events.push((home.clone(), ev));
                }
            }
        }
        if events.is_empty() {
            return;
        }
        events.sort_by_key(|(_, e)| e.at);
        let mut st = self.lock_state();
        for (home, ev) in events {
            if !st.codex_dirs.contains(&home) {
                continue;
            }
            let key = (home, ev.session_id.clone());
            match (ev.kind == HookKind::SessionEnd, ev.pid) {
                (true, _) => {
                    st.codex_pids.remove(&key);
                }
                (false, Some(pid)) => {
                    let newer = st.codex_pids.get(&key).is_none_or(|(_, at)| ev.at >= *at);
                    if newer {
                        st.codex_pids.insert(key.clone(), (pid, ev.at));
                    }
                }
                (false, None) => {}
            }
            let s = st.sessions.entry(key).or_insert_with(|| Session {
                tracker: Tracker::new(AgentTool::Codex),
                ..Session::default()
            });
            apply_hook(s, ev);
        }
    }

    /// Re-derives every session; emits when the list changed (or `force`),
    /// then fires the callbacks of the repos whose active flag flipped.
    fn emit(&self, force: bool) {
        let flipped: Vec<RepoId> = {
            let mut st = self.lock_state();
            let now = self.clock.now();
            let agents = derive_all(&mut st, now);
            let notices = due_notices(&agents, &mut st.notified, now);
            let waits = new_waits(&agents, &mut st.seen_waits, self.started_at);
            if !force && agents == st.list.agents {
                drop(st);
                self.emit_notices(notices, waits);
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
            self.emit_notices(notices, waits);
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

    fn emit_notices(&self, notices: Vec<CacheNotice>, waits: Vec<WaitNotice>) {
        if self.notify_waiting.load(Ordering::Acquire) {
            for n in waits {
                self.sink.emit(CoreEvent::AgentWaiting(n));
            }
        }
        if !self.notify_cache.load(Ordering::Acquire) {
            return;
        }
        for n in notices {
            self.sink.emit(CoreEvent::AgentCacheExpiring(n));
        }
    }

    /// Claude dirs and Codex homes without a transcripts watcher.
    fn unwatched_dirs(&self) -> Vec<PathBuf> {
        let dirs = self.lock_state().all_dirs();
        let slot = self.watchers.lock().unwrap();
        let Some(w) = slot.as_ref() else {
            return Vec::new();
        };
        dirs.into_iter()
            .filter(|d| w.dirs.get(d).is_none_or(|x| x.transcripts.is_none()))
            .collect()
    }

    fn projects_watched(&self) -> bool {
        self.watchers
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|w| w.dirs.values().all(|d| d.transcripts.is_some()))
    }

    /// Per Claude dir or Codex home: watches `projects` / `sessions` once
    /// it exists, and the home (if it exists) while it does not; a Codex
    /// home always (its `session_index.jsonl`). Drops the watchers of dirs
    /// no longer listed. Lock order: watchers, then state.
    fn ensure_watchers(&self) {
        let mut slot = self.watchers.lock().unwrap();
        let Some(w) = slot.as_mut() else {
            return;
        };
        let dirs: Vec<(PathBuf, AgentTool)> = {
            let st = self.lock_state();
            let claude = st.dirs.iter().map(|d| (d.clone(), AgentTool::Claude));
            let codex = st.codex_dirs.iter().map(|d| (d.clone(), AgentTool::Codex));
            claude.chain(codex).collect()
        };
        w.dirs.retain(|d, _| dirs.iter().any(|(x, _)| x == d));
        for (dir, tool) in dirs {
            let dw = w.dirs.entry(dir.clone()).or_default();
            let home = Some((dir.as_path(), tool));
            let transcripts = dir.join(transcripts_folder(tool));
            if dw.transcripts.is_none() && transcripts.is_dir() {
                dw.transcripts = self.watch(&transcripts, RecursiveMode::Recursive, home);
            }
            if dw.transcripts.is_some() && tool == AgentTool::Claude {
                dw.home = None;
            } else if dw.home.is_none() && dir.is_dir() {
                dw.home = self.watch(&dir, RecursiveMode::NonRecursive, home);
            }
        }
    }

    /// `home`: the Claude dir or Codex home whose transcripts this watcher
    /// reports, and its tool (`None` for the events folder).
    fn watch(
        &self,
        path: &Path,
        mode: RecursiveMode,
        home: Option<(&Path, AgentTool)>,
    ) -> Option<RecommendedWatcher> {
        let filter = match home {
            Some((dir, tool)) => PathFilter::with_tool(Some(dir), tool, &self.config.events_dir),
            None => PathFilter::new(None, &self.config.events_dir),
        };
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
            .any(|a| a.repo_id == repo && is_active(a))
    }

    fn on_active_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>) {
        self.callbacks.lock().unwrap().push(f);
    }
}

/// What a Codex parent's child rollouts say, by parent key.
#[derive(Clone, Copy, Default)]
struct Kids {
    /// Children working now.
    running: u32,
    /// Newest `last_entry_at` of any child.
    newest: Option<OffsetDateTime>,
}

/// Every listed agent: derived, mapped to a repo, sorted by session id.
/// Clears `hidden` of sessions that work or have a newer transcript entry
/// than when they were hidden.
fn derive_all(st: &mut State, now: OffsetDateTime) -> Vec<AgentInfo> {
    let State {
        repos,
        dirs,
        codex_dirs,
        sessions,
        canon,
        hooks_installed,
        compact,
        live,
        codex_live,
        ..
    } = st;
    // shortcut: a settings edit shows on the next derive (any session event), not at once.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    compact.retain(|d, _| dirs.contains(d));
    for d in dirs.iter() {
        let now_stamp = compact::stamp(d, home.as_deref());
        if compact.get(d).map(|(s, _)| s) != Some(&now_stamp) {
            compact.insert(d.clone(), (now_stamp, compact::read(d, home.as_deref())));
        }
    }
    let mut kids: HashMap<Key, Kids> = HashMap::new();
    for ((dir, _), s) in sessions.iter() {
        let Tracker::Codex(t) = &s.tracker else {
            continue;
        };
        let Some(parent) = t
            .meta()
            .filter(|m| !m.internal)
            .and_then(|m| m.parent_thread_id.clone())
        else {
            continue;
        };
        let view = t.view();
        let kid = kids.entry((dir.clone(), parent)).or_default();
        // A child silent for `STALE_AFTER` no longer counts as running.
        if view.state == TranscriptState::Working
            && view.last_entry_at.is_none_or(|l| l + STALE_AFTER > now)
        {
            kid.running += 1;
        }
        kid.newest = kid.newest.max(view.last_entry_at);
    }
    let mut agents = Vec::new();
    for ((dir, id), s) in sessions.iter_mut() {
        let tool = if matches!(s.tracker, Tracker::Codex(_)) {
            AgentTool::Codex
        } else {
            AgentTool::Claude
        };
        let kid = kids
            .get(&(dir.clone(), id.clone()))
            .copied()
            .unwrap_or_default();
        if let Tracker::Codex(t) = &s.tracker {
            // Threads Codex runs for itself and subagent threads are never
            // listed on their own.
            if t.meta()
                .is_none_or(|m| m.internal || m.parent_thread_id.is_some())
            {
                continue;
            }
        }
        let view = s.tracker.view();
        let hooks_active = hooks_installed.contains(dir) && s.hooks_seen;
        let Some(d) = derive(
            &view,
            s.last_hook.as_ref(),
            s.last_hook_at,
            s.closed_at,
            Background {
                pending: kid.running
                    + pending_background(&view, &s.finished, s.closed_at, &s.subagent_files, now),
                commands: pending_commands(&view, s.closed_at, &s.command_files, now),
                last_file_at: s
                    .subagent_at
                    .max(kid.newest)
                    .max(s.command_files.values().max().copied()),
            },
            hooks_active,
            now,
        ) else {
            continue;
        };
        // Closing changes `state_since` too, but is no new activity.
        let new_wait = !d.closed && Some(d.state_since) != s.hidden_since;
        if d.state == AgentState::Working || view.last_entry_at != s.hidden_entry || new_wait {
            s.hidden = false;
        }
        let hook_cwd = || s.last_hook.as_ref().and_then(|h| h.cwd.clone());
        let Some(cwd) = view.cwd.clone().or_else(hook_cwd) else {
            continue;
        };
        let Some(repo_id) = map_cwd(repos, canon, &cwd) else {
            continue;
        };
        let auto_compact_at = match (tool, &view.model, view.context_window, compact.get(dir)) {
            (AgentTool::Claude, Some(m), Some(w), Some((_, c))) => c.limit(m, w),
            _ => None,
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
            open: {
                let key = (dir.clone(), id.clone());
                live.contains(&key) || codex_live.contains(&key)
            },
            stale: d.stale,
            entrypoint: view.entrypoint,
            git_branch: view.git_branch,
            state_since: d.state_since,
            cache_expires_at: view.cache_expires_at,
            cache_ttl_secs: view.cache_ttl_secs,
            last_entry_at: view.last_entry_at,
            hidden: s.hidden,
            background_agents: d.background_agents,
            background_commands: d.background_commands,
            waiting_for_background: d.waiting_for_background,
            tool,
            home_dir: dir.clone(),
            // Whole seconds: subagent writes change the list at most once a second.
            subagents_changed_at: s
                .subagent_at
                .max(kid.newest)
                .and_then(|t| t.replace_nanosecond(0).ok()),
            model: view.model,
            permission_mode: view.permission_mode,
            context_tokens: view.context_tokens,
            context_window: view.context_window,
            auto_compact_at,
        });
    }
    let order = |d: &Path| dirs.iter().chain(codex_dirs.iter()).position(|x| x == d);
    agents.sort_by(|a, b| {
        (&a.session_id, order(&a.home_dir)).cmp(&(&b.session_id, order(&b.home_dir)))
    });
    agents
}

/// Records one hook event of a session: `SessionEnd` time, hooks seen,
/// newest hook time and the newest state-bearing event (merged).
fn apply_hook(s: &mut Session, ev: HookEvent) {
    if ev.kind == HookKind::SessionEnd {
        s.closed_at = s.closed_at.max(Some(ev.at));
    }
    s.hooks_seen = true;
    s.last_hook_at = s.last_hook_at.max(Some(ev.at));
    if ev.kind != HookKind::Other && s.last_hook.as_ref().is_none_or(|h| ev.at >= h.at) {
        s.last_hook = Some(merge_hook(s.last_hook.as_ref(), ev));
    }
}

/// One drop file read by [`drain_drop_files`].
struct DropFile {
    name: String,
    /// mtime (the event time).
    at: OffsetDateTime,
    bytes: Vec<u8>,
}

/// The `*.json` drop files directly in `dir` (names starting with `.` are
/// the hook's temp files). A file older than [`HOOK_FILE_MAX_AGE`] is
/// deleted unread; a fresher one is read and deleted, or, with
/// `keep_fresh`, left alone.
fn drain_drop_files(
    dir: &Path,
    now: OffsetDateTime,
    keep_fresh: bool,
) -> io::Result<Vec<DropFile>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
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
        let fresh = at + HOOK_FILE_MAX_AGE >= now;
        if fresh && keep_fresh {
            continue;
        }
        if fresh {
            match fs::read(&path) {
                Ok(bytes) => out.push(DropFile {
                    name: name.into_owned(),
                    at,
                    bytes,
                }),
                Err(e) => log_io("read", &path, &e),
            }
        }
        if let Err(e) = fs::remove_file(&path) {
            if e.kind() != io::ErrorKind::NotFound {
                log_io("delete", &path, &e);
            }
        }
    }
    Ok(out)
}

/// Key of the first session with this id, in dir order.
fn first_key(st: &State, session_id: &str) -> Option<Key> {
    st.dirs
        .iter()
        .map(|d| (d.clone(), session_id.to_owned()))
        .find(|k| st.sessions.contains_key(k))
}

/// [`first_key`] over the Claude dirs, then the Codex homes.
fn first_key_any(st: &State, session_id: &str) -> Option<Key> {
    st.all_dirs()
        .into_iter()
        .map(|d| (d, session_id.to_owned()))
        .find(|k| st.sessions.contains_key(k))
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

/// Working or waiting, and not hidden by the user.
fn is_active(a: &AgentInfo) -> bool {
    a.state != AgentState::Done && !a.hidden
}

fn active_repos(agents: &[AgentInfo]) -> BTreeSet<RepoId> {
    agents
        .iter()
        .filter(|a| is_active(a))
        .map(|a| a.repo_id)
        .collect()
}

/// Kind of a subagent file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubagentFile {
    Transcript,
    Meta,
}

/// (session id, agent id, kind) of `<session id>/subagents/agent-<agent
/// id>.jsonl` or `.meta.json`; `None` for any other path.
fn subagent_file(path: &Path) -> Option<(String, String, SubagentFile)> {
    let folder = path.parent()?;
    if folder.file_name()? != "subagents" {
        return None;
    }
    let session = folder.parent()?.file_name()?.to_str()?.to_string();
    let name = path.file_name()?.to_str()?.strip_prefix("agent-")?;
    let (agent, kind) = if let Some(a) = name.strip_suffix(".meta.json") {
        (a, SubagentFile::Meta)
    } else {
        (name.strip_suffix(".jsonl")?, SubagentFile::Transcript)
    };
    if agent.is_empty() || agent.contains('.') {
        return None;
    }
    Some((session, agent.to_string(), kind))
}

/// `finished` of a subagent `meta.json` (false when absent); `None` when it
/// is no JSON object (for example written only in part).
fn meta_finished(bytes: &[u8]) -> Option<bool> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    Some(v.as_object()?.get("finished").and_then(|f| f.as_bool()) == Some(true))
}

/// Session id of a `.jsonl` transcript: its file stem.
fn session_key(path: &Path) -> Option<String> {
    if path.extension()? != "jsonl" {
        return None;
    }
    Some(path.file_stem()?.to_string_lossy().into_owned())
}

/// Thread id of a Codex rollout `rollout-<date>T<time>-<uuid>[_…].jsonl`:
/// the 36 characters before the first `_` of the stem, when they form a
/// UUID (`8-4-4-4-12` hex digits).
fn codex_session_key(path: &Path) -> Option<String> {
    if path.extension()? != "jsonl" {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.strip_prefix("rollout-")?;
    let stem = stem.split('_').next()?;
    let id = stem.get(stem.len().checked_sub(36)?..)?;
    let groups: Vec<&str> = id.split('-').collect();
    let lens = groups.iter().map(|g| g.len()).collect::<Vec<_>>();
    let hex = groups
        .iter()
        .all(|g| g.chars().all(|c| c.is_ascii_hexdigit()));
    (lens == [8, 4, 4, 4, 12] && hex).then(|| id.to_string())
}

/// Latest `thread_name` per thread `id` of a `session_index.jsonl` (the
/// last line of an id wins), cut to one line; lines without both are skipped.
fn parse_index(text: &str) -> HashMap<String, String> {
    let mut titles = HashMap::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let (Some(id), Some(name)) = (v["id"].as_str(), v["thread_name"].as_str()) else {
            continue;
        };
        let name = one_line(name, TITLE_MAX_CHARS);
        if !name.is_empty() {
            titles.insert(id.to_string(), name);
        }
    }
    titles
}

/// Folder under a home that holds its transcripts.
fn transcripts_folder(tool: AgentTool) -> &'static str {
    match tool {
        AgentTool::Claude => "projects",
        AgentTool::Codex => "sessions",
    }
}

/// The sub-folders of `dir` (none when it cannot be listed).
fn subdirs(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
}

/// Most bytes read for the first line of a Codex rollout read from a tail
/// window (its `session_meta`); a longer line is skipped.
const FIRST_LINE_LIMIT: u64 = 1024 * 1024;

/// The first line of `path` when it ends within `limit` bytes; `None` when
/// longer, unreadable or not UTF-8.
fn first_line(path: &Path, limit: u64) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    io::BufReader::new(file.take(limit))
        .read_until(b'\n', &mut buf)
        .ok()?;
    if buf.pop() != Some(b'\n') {
        return None;
    }
    String::from_utf8(buf).ok()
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
    /// Claude dir or Codex home of the transcripts; `None`: no transcripts.
    claude_dir: Option<PathBuf>,
    tool: AgentTool,
    /// `projects` (Claude) or `sessions` (Codex).
    projects: Vec<PathBuf>,
    /// `session_index.jsonl` of a Codex home.
    index: Vec<PathBuf>,
    events: Vec<PathBuf>,
}

impl PathFilter {
    /// A filter for a Claude dir.
    fn new(claude_dir: Option<&Path>, events_dir: &Path) -> PathFilter {
        PathFilter::with_tool(claude_dir, AgentTool::Claude, events_dir)
    }

    fn with_tool(home: Option<&Path>, tool: AgentTool, events_dir: &Path) -> PathFilter {
        let sub = |name: &str| home.map(|h| child_forms(h, name)).unwrap_or_default();
        PathFilter {
            claude_dir: home.map(Path::to_path_buf),
            tool,
            projects: sub(transcripts_folder(tool)),
            index: match tool {
                AgentTool::Claude => Vec::new(),
                AgentTool::Codex => sub("session_index.jsonl"),
            },
            events: forms(events_dir),
        }
    }

    /// The message for a path under a Codex home, if any.
    fn classify_codex(&self, home: &Path, path: PathBuf) -> Option<Msg> {
        let in_sessions = || {
            path.ancestors()
                .nth(4)
                .is_some_and(|d| self.projects.iter().any(|p| p == d))
        };
        if codex_session_key(&path).is_some() && in_sessions() {
            Some(Msg::Transcript(home.to_path_buf(), path))
        } else if self.index.contains(&path) {
            Some(Msg::Index(home.to_path_buf()))
        } else if self.projects.contains(&path) {
            Some(Msg::Rescan)
        } else {
            None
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
            // Claude drop files lie in the events dir, Codex ones deeper.
            if self
                .events
                .iter()
                .any(|e| path.starts_with(e) && path != *e)
            {
                out.push(Msg::Hooks);
            } else if let Some(home) = self
                .claude_dir
                .as_ref()
                .filter(|_| self.tool == AgentTool::Codex)
            {
                out.extend(self.classify_codex(home, path));
            } else if let Some(dir) = self.claude_dir.as_ref().filter(|_| {
                path.extension().is_some_and(|e| e == "jsonl")
                    && parent
                        .and_then(Path::parent)
                        .is_some_and(|d| self.projects.iter().any(|p| p == d))
            }) {
                out.push(Msg::Transcript(dir.clone(), path));
            } else if let Some(dir) = self.claude_dir.as_ref().filter(|_| {
                subagent_file(&path).is_some()
                    && path
                        .ancestors()
                        .nth(4)
                        .is_some_and(|d| self.projects.iter().any(|p| p == d))
            }) {
                out.push(Msg::Subagent(dir.clone(), path));
            } else if self.projects.contains(&path) {
                out.push(Msg::Rescan);
            }
        }
        out
    }
}

/// `<claude dir>/projects` in every form (given, canonical dir, canonical
/// `projects`).
fn projects_forms(claude_dir: &Path) -> Vec<PathBuf> {
    child_forms(claude_dir, "projects")
}

/// `<dir>/<name>` in every form (given, canonical dir, canonical child).
fn child_forms(dir: &Path, name: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = forms(dir).into_iter().map(|d| d.join(name)).collect();
    out.extend(forms(&dir.join(name)));
    out.dedup();
    out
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
        let filter = PathFilter::new(
            Some(Path::new("/nowhere/claude")),
            Path::new("/nowhere/events"),
        );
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
            ["Transcript(\"/nowhere/claude\", \"/nowhere/claude/projects/-r/s1.jsonl\")"]
        );
        assert!(kinds("/nowhere/claude/projects/-r/s1/subagents/a.jsonl").is_empty());
        assert_eq!(
            kinds("/nowhere/claude/projects/-r/s1/subagents/agent-a1.jsonl"),
            ["Subagent(\"/nowhere/claude\", \"/nowhere/claude/projects/-r/s1/subagents/agent-a1.jsonl\")"]
        );
        assert_eq!(
            kinds("/nowhere/claude/projects/-r/s1/subagents/agent-a1.meta.json"),
            ["Subagent(\"/nowhere/claude\", \"/nowhere/claude/projects/-r/s1/subagents/agent-a1.meta.json\")"]
        );
        assert!(kinds("/nowhere/claude/projects/-r/s1/subagents/agent-a1.prefix.json").is_empty());
        assert!(kinds("/nowhere/claude/projects/-r/s1/other/agent-a1.jsonl").is_empty());
        assert!(kinds("/nowhere/claude/projects/s1/subagents/agent-a1.jsonl").is_empty());
        assert!(kinds("/nowhere/claude/projects/-r/notes.txt").is_empty());
        assert_eq!(kinds("/nowhere/events/1-2.json"), ["Hooks"]);
        assert_eq!(kinds("/nowhere/claude/projects"), ["Rescan"]);

        // The events watcher reports no transcripts.
        let events_only = PathFilter::new(None, Path::new("/nowhere/events"));
        assert!(events_only
            .classify(event("/nowhere/claude/projects/-r/s1.jsonl"))
            .is_empty());
    }

    #[test]
    fn subagent_file_names() {
        let p = |s: &str| subagent_file(Path::new(s));
        assert_eq!(
            p("/c/projects/-r/s1/subagents/agent-a1.jsonl"),
            Some(("s1".into(), "a1".into(), SubagentFile::Transcript))
        );
        assert_eq!(
            p("/c/projects/-r/s1/subagents/agent-a1.meta.json"),
            Some(("s1".into(), "a1".into(), SubagentFile::Meta))
        );
        assert_eq!(p("/c/projects/-r/s1/subagents/agent-a1.prefix.json"), None);
        assert_eq!(p("/c/projects/-r/s1/subagents/agent-.jsonl"), None);
        assert_eq!(p("/c/projects/-r/s1/subagents/notes.jsonl"), None);
        assert_eq!(p("/c/projects/-r/s1/agent-a1.jsonl"), None);
    }

    #[test]
    fn parse_meta_finished() {
        assert_eq!(
            meta_finished(br#"{"toolUseId":"t","finished":true}"#),
            Some(true)
        );
        assert_eq!(meta_finished(br#"{"toolUseId":"t"}"#), Some(false));
        assert_eq!(meta_finished(br#"{"finished":"yes"}"#), Some(false));
        assert_eq!(meta_finished(br#"{"fini"#), None);
        assert_eq!(meta_finished(b"[]"), None);
    }

    #[test]
    fn codex_session_key_parses_ids() {
        let id = "01a24cf9-8700-7603-b19d-d73581e745df";
        let key = |s: &str| codex_session_key(Path::new(s));
        assert_eq!(
            key(&format!(
                "/h/sessions/2026/12/06/rollout-2026-12-06T22-09-11-{id}.jsonl"
            )),
            Some(id.to_string())
        );
        assert_eq!(
            key(&format!("rollout-2026-12-06T22-09-11-{id}_abc.jsonl")),
            Some(id.to_string())
        );
        assert_eq!(key("foo.jsonl"), None);
        assert_eq!(key("rollout-x.json"), None);
        assert_eq!(key("rollout-x.jsonl"), None);
        assert_eq!(
            key("rollout-2026-12-06T22-09-11-01a24cf9-8700-7603-b19d-d73581e745dz.jsonl"),
            None
        );
    }

    #[test]
    fn codex_paths_classified() {
        let filter = PathFilter::with_tool(
            Some(Path::new("/nowhere/codex")),
            AgentTool::Codex,
            Path::new("/nowhere/events"),
        );
        let kinds = |p: &str| {
            let event = Event::new(EventKind::Modify(notify::event::ModifyKind::Any))
                .add_path(PathBuf::from(p));
            filter
                .classify(Ok(event))
                .into_iter()
                .map(|m| format!("{m:?}"))
                .collect::<Vec<_>>()
        };
        let id = "01a24cf9-8700-7603-b19d-d73581e745df";
        let rollout =
            format!("/nowhere/codex/sessions/2026/12/06/rollout-2026-12-06T22-09-11-{id}.jsonl");
        assert_eq!(
            kinds(&rollout),
            [format!("Transcript(\"/nowhere/codex\", \"{rollout}\")")]
        );
        assert!(kinds(&format!(
            "/nowhere/codex/sessions/2026/12/rollout-2026-12-06T22-09-11-{id}.jsonl"
        ))
        .is_empty());
        assert!(kinds("/nowhere/codex/sessions/2026/12/06/notes.jsonl").is_empty());
        assert_eq!(
            kinds("/nowhere/codex/session_index.jsonl"),
            ["Index(\"/nowhere/codex\")"]
        );
        assert_eq!(kinds("/nowhere/codex/sessions"), ["Rescan"]);
        assert!(kinds("/nowhere/codex/config.toml").is_empty());
        assert_eq!(kinds("/nowhere/events/1-2.json"), ["Hooks"]);
        // Codex drop files lie under the events dir, in `codex/<hash>/`.
        assert_eq!(
            kinds("/nowhere/events/codex/0123456789abcdef/1-2-3.json"),
            ["Hooks"]
        );
        let events_only = PathFilter::new(None, Path::new("/nowhere/events"));
        let event = Event::new(EventKind::Create(notify::event::CreateKind::Any)).add_path(
            PathBuf::from("/nowhere/events/codex/0123456789abcdef/1-2-3.json"),
        );
        assert_eq!(events_only.classify(Ok(event)).len(), 1);
        assert!(kinds("/nowhere/events").is_empty());
    }

    #[test]
    fn codex_home_prefers_non_empty_env() {
        assert_eq!(
            codex_home_from(Some("/x".into()), Some("/h".into())),
            PathBuf::from("/x")
        );
        assert_eq!(
            codex_home_from(Some("".into()), Some("/h".into())),
            PathBuf::from("/h/.codex")
        );
        assert_eq!(codex_home_from(None, None), PathBuf::from(".codex"));
    }
}
