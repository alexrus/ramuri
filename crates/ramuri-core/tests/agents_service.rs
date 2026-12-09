//! The `Agents` service against temp Claude dirs: startup reads, live
//! appends, repo mapping, hook drop files, hiding, the activity flag and
//! the re-evaluation tick. Never touches the real `~/.claude`.

mod support;

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use ramuri_core::agents::codex_install::codex_events_dir;
use ramuri_core::agents::locate::{ProcInfo, ProcTable};
use ramuri_core::agents::{
    AgentInfo, AgentList, AgentState, AgentTool, AgentWait, Agents, AgentsConfig, SubagentInfo,
    SubagentState,
};
use ramuri_core::providers::AgentProvider;
use ramuri_core::runtime::{CoreEvent, FakeClock};
use ramuri_core::RepoId;
use support::sink::RecordingSink;
use tempfile::TempDir;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::runtime::Runtime;

const WAIT: Duration = Duration::from_secs(10);

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// A canonical temp dir (macOS temp dirs live behind `/var -> /private/var`).
fn canon_dir() -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().canonicalize().unwrap();
    (d, p)
}

fn ts(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap()
}

fn user_line(session: &str, cwd: &Path, at: OffsetDateTime, text: &str) -> String {
    serde_json::json!({
        "type": "user", "isSidechain": false, "sessionId": session,
        "cwd": cwd, "entrypoint": "cli", "timestamp": ts(at),
        "message": {"role": "user", "content": text}
    })
    .to_string()
}

fn tool_line(
    session: &str,
    cwd: &Path,
    at: OffsetDateTime,
    name: &str,
    input: serde_json::Value,
) -> String {
    serde_json::json!({
        "type": "assistant", "isSidechain": false, "sessionId": session,
        "cwd": cwd, "timestamp": ts(at),
        "message": {"id": format!("msg_{name}"), "role": "assistant", "stop_reason": "tool_use",
            "content": [{"type": "tool_use", "id": format!("toolu_{name}"), "name": name, "input": input}]}
    })
    .to_string()
}

fn end_line(session: &str, cwd: &Path, at: OffsetDateTime, text: &str) -> String {
    serde_json::json!({
        "type": "assistant", "isSidechain": false, "sessionId": session,
        "cwd": cwd, "timestamp": ts(at),
        "message": {"id": "msg_end", "role": "assistant", "stop_reason": "end_turn",
            "content": [{"type": "text", "text": text}]}
    })
    .to_string()
}

fn question_input() -> serde_json::Value {
    serde_json::json!({"questions": [{"question": "Which one?", "header": "Pick",
        "multiSelect": false, "options": [{"label": "A"}, {"label": "B"}]}]})
}

/// Writes `projects/<dir>/<session>.jsonl` under `claude`.
fn write_transcript(claude: &Path, dir: &str, session: &str, lines: &[String]) -> PathBuf {
    let folder = claude.join("projects").join(dir);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{session}.jsonl"));
    let mut text = lines.join("\n");
    text.push('\n');
    fs::write(&path, text).unwrap();
    path
}

fn append(path: &Path, line: &str) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(format!("{line}\n").as_bytes()).unwrap();
}

fn set_mtime(path: &Path, ago: Duration) {
    let f = fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - ago).unwrap();
}

/// Writes a hook drop file like the hook does: a dot temp file, then a rename.
fn drop_hook(events: &Path, name: &str, json: serde_json::Value) -> PathBuf {
    let tmp = events.join(format!(".{name}.tmp"));
    fs::write(&tmp, json.to_string()).unwrap();
    let path = events.join(format!("{name}.json"));
    fs::rename(&tmp, &path).unwrap();
    path
}

fn poll(what: &str, cond: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Process table the test changes at runtime.
#[derive(Default)]
struct FakeProcs(Mutex<HashMap<u32, ProcInfo>>);

impl ProcTable for FakeProcs {
    fn info(&self, pid: u32) -> Option<ProcInfo> {
        self.0.lock().unwrap().get(&pid).cloned()
    }
}

impl FakeProcs {
    fn set_alive(&self, pid: u32, alive: bool) {
        let mut m = self.0.lock().unwrap();
        if alive {
            m.insert(
                pid,
                ProcInfo {
                    ppid: 1,
                    sid: 1,
                    start_secs: Some(1000),
                    tty: None,
                    path: None,
                },
            );
        } else {
            m.remove(&pid);
        }
    }
}

/// Writes `sessions/<pid>.json` for `session` (started at 1000 s).
fn write_session_proc(claude: &Path, pid: u32, session: &str, entrypoint: &str) {
    let dir = claude.join("sessions");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(format!("{pid}.json")),
        serde_json::json!({"pid": pid, "sessionId": session, "entrypoint": entrypoint,
            "startedAt": 1_000_000})
        .to_string(),
    )
    .unwrap();
}

struct Fx {
    svc: Arc<Agents>,
    procs: Arc<FakeProcs>,
    sink: Arc<RecordingSink>,
    clock: Arc<FakeClock>,
    events: PathBuf,
    /// Claude dirs, canonical; the first is the default.
    claude: Vec<PathBuf>,
    /// Codex homes, canonical parents; the first is the default.
    codex: Vec<PathBuf>,
    _dirs: Vec<TempDir>,
    _rt: Runtime,
}

impl Drop for Fx {
    fn drop(&mut self) {
        self.svc.shutdown();
    }
}

impl Fx {
    /// `setup` writes files into the Claude dir and the drop folder before
    /// the service starts.
    fn start(clock: Arc<FakeClock>, setup: impl FnOnce(&Path, &Path)) -> Fx {
        Fx::start_dirs(clock, 1, 1, |dirs, events| setup(&dirs[0], events))
    }

    /// `total` temp Claude dirs, of which the first `watched` are given to
    /// the service. `setup` writes into them before the service starts.
    fn start_dirs(
        clock: Arc<FakeClock>,
        total: usize,
        watched: usize,
        setup: impl FnOnce(&[PathBuf], &Path),
    ) -> Fx {
        Fx::start_with(clock, total, watched, true, setup)
    }

    /// [`Fx::start_dirs`] with the initial cache-expiry notice flag.
    fn start_with(
        clock: Arc<FakeClock>,
        total: usize,
        watched: usize,
        notify_cache_expiring: bool,
        setup: impl FnOnce(&[PathBuf], &Path),
    ) -> Fx {
        let mut temps = Vec::new();
        let mut claude = Vec::new();
        for _ in 0..total {
            let (t, p) = canon_dir();
            temps.push(t);
            claude.push(p);
        }
        let (data_dir, data) = canon_dir();
        temps.push(data_dir);
        let events = data.join("agent-events");
        fs::create_dir_all(&events).unwrap();
        Fx::start_procs(
            clock,
            claude,
            temps,
            events,
            watched,
            notify_cache_expiring,
            Arc::default(),
            setup,
        )
    }

    /// Starts the service on prepared dirs with a given process table.
    #[allow(clippy::too_many_arguments)]
    fn start_procs(
        clock: Arc<FakeClock>,
        claude: Vec<PathBuf>,
        temps: Vec<TempDir>,
        events: PathBuf,
        watched: usize,
        notify_cache_expiring: bool,
        procs: Arc<FakeProcs>,
        setup: impl FnOnce(&[PathBuf], &Path),
    ) -> Fx {
        Fx::start_full(
            clock,
            claude,
            Vec::new(),
            temps,
            events,
            watched,
            notify_cache_expiring,
            procs,
            setup,
        )
    }

    /// One temp Claude dir and one Codex home `<temp>/.codex`, which is not
    /// created: `setup` writes into the Codex home before the service starts.
    fn start_codex(clock: Arc<FakeClock>, setup: impl FnOnce(&Path, &Path)) -> Fx {
        let (claude_temp, claude) = canon_dir();
        let (codex_temp, codex_base) = canon_dir();
        let codex = codex_base.join(".codex");
        let (data_temp, data) = canon_dir();
        let events = data.join("agent-events");
        fs::create_dir_all(&events).unwrap();
        let home = codex.clone();
        Fx::start_full(
            clock,
            vec![claude],
            vec![codex],
            vec![claude_temp, codex_temp, data_temp],
            events,
            1,
            true,
            Arc::default(),
            |_, events| setup(&home, events),
        )
    }

    /// Starts the service on prepared Claude dirs and Codex homes.
    #[allow(clippy::too_many_arguments)]
    fn start_full(
        clock: Arc<FakeClock>,
        claude: Vec<PathBuf>,
        codex: Vec<PathBuf>,
        temps: Vec<TempDir>,
        events: PathBuf,
        watched: usize,
        notify_cache_expiring: bool,
        procs: Arc<FakeProcs>,
        setup: impl FnOnce(&[PathBuf], &Path),
    ) -> Fx {
        setup(&claude, &events);
        let rt = runtime();
        let sink = Arc::new(RecordingSink::new());
        let config = AgentsConfig {
            claude_dirs: claude[..watched].to_vec(),
            codex_dirs: codex.clone(),
            events_dir: events.clone(),
            tick: Duration::from_secs(1),
            startup_window: Duration::from_secs(24 * 3600),
            notify_cache_expiring,
            notify_waiting: false,
        };
        let svc = {
            let _g = rt.enter();
            Agents::with_procs(config, clock.clone(), sink.clone(), procs.clone())
        };
        Fx {
            svc,
            procs,
            sink,
            clock,
            events,
            claude,
            codex,
            _dirs: temps,
            _rt: rt,
        }
    }

    fn hooks_in(&self, dirs: &[usize]) {
        self.svc
            .set_hooks_installed_dirs(dirs.iter().map(|&i| self.claude[i].clone()).collect());
    }

    /// First `AgentsChanged` list at index >= `start` matching `pred`.
    fn wait_list_after(&self, start: usize, pred: impl Fn(&AgentList) -> bool) -> AgentList {
        match self.sink.wait_for_after(
            start,
            |e| matches!(e, CoreEvent::AgentsChanged(l) if pred(l)),
            WAIT,
        ) {
            CoreEvent::AgentsChanged(l) => l,
            _ => unreachable!(),
        }
    }

    fn wait_list(&self, pred: impl Fn(&AgentList) -> bool) -> AgentList {
        self.wait_list_after(0, pred)
    }
}

fn agent<'a>(list: &'a AgentList, session: &str) -> Option<&'a AgentInfo> {
    list.agents.iter().find(|a| a.session_id == session)
}

fn has(list: &AgentList, session: &str, pred: impl Fn(&AgentInfo) -> bool) -> bool {
    agent(list, session).is_some_and(pred)
}

fn now_clock() -> Arc<FakeClock> {
    FakeClock::new(OffsetDateTime::now_utc())
}

#[test]
fn startup_lists_recent_session_in_repo() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-tmp-repo",
            "s1",
            &[user_line("s1", &repo, t0, "Fix the bug")],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.repo_id, RepoId(1));
    assert_eq!(a.state, AgentState::Working);
    assert_eq!(a.title, "Fix the bug");
    assert_eq!(a.tool, AgentTool::Claude);
    assert_eq!(a.home_dir, fx.claude[0]);
    assert_eq!(fx.svc.list(), list);
    assert!(fx.svc.detail("s1").is_some());
}

/// One Claude dir, the given live pids, and `setup` run before start.
fn start_live(clock: Arc<FakeClock>, alive: &[u32], setup: impl FnOnce(&Path)) -> Fx {
    let (t, claude) = canon_dir();
    let (data_dir, data) = canon_dir();
    let events = data.join("agent-events");
    fs::create_dir_all(&events).unwrap();
    let procs = Arc::new(FakeProcs::default());
    for &pid in alive {
        procs.set_alive(pid, true);
    }
    Fx::start_procs(
        clock,
        vec![claude],
        vec![t, data_dir],
        events,
        1,
        true,
        procs,
        |dirs, _| setup(&dirs[0]),
    )
}

#[test]
fn open_set_from_live_process() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = start_live(clock, &[42], |claude| {
        write_transcript(
            claude,
            "-tmp-repo",
            "s1",
            &[user_line("s1", &repo, t0, "One")],
        );
        write_transcript(
            claude,
            "-tmp-repo",
            "s2",
            &[user_line("s2", &repo, t0, "Two")],
        );
        write_session_proc(claude, 42, "s1", "cli");
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some() && agent(l, "s2").is_some());
    assert!(agent(&list, "s1").unwrap().open, "{list:#?}");
    assert!(!agent(&list, "s2").unwrap().open, "{list:#?}");
}

#[test]
fn open_flips_on_tick() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = start_live(clock, &[42], |claude| {
        write_transcript(
            claude,
            "-tmp-repo",
            "s1",
            &[user_line("s1", &repo, t0, "One")],
        );
        write_session_proc(claude, 42, "s1", "cli");
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.open));
    let start = fx.sink.len();
    fx.procs.set_alive(42, false);
    ticks(&fx, 3);
    fx.wait_list_after(start, |l| has(l, "s1", |a| !a.open));
}

#[test]
fn live_old_session_loaded_at_startup() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = start_live(clock, &[42], |claude| {
        for id in ["live", "dead"] {
            let p = write_transcript(claude, "-tmp-repo", id, &[user_line(id, &repo, t0, id)]);
            set_mtime(&p, Duration::from_secs(25 * 3600));
        }
        write_transcript(
            claude,
            "-tmp-repo",
            "new",
            &[user_line("new", &repo, t0, "New")],
        );
        write_session_proc(claude, 42, "live", "claude-desktop");
        write_session_proc(claude, 43, "dead", "cli");
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "new").is_some() && agent(l, "live").is_some());
    assert!(agent(&list, "live").unwrap().open);
    assert!(agent(&list, "dead").is_none(), "{list:#?}");
}

#[test]
fn old_transcript_ignored_on_startup() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        let old = write_transcript(
            claude,
            "-tmp-repo",
            "old",
            &[user_line("old", &repo, t0, "Old")],
        );
        set_mtime(&old, Duration::from_secs(25 * 3600));
        write_transcript(
            claude,
            "-tmp-repo",
            "new",
            &[user_line("new", &repo, t0, "New")],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "new").is_some());
    assert!(agent(&list, "old").is_none(), "{list:#?}");
}

#[test]
fn appended_end_turn_emits_done() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let mut path = PathBuf::new();
    let fx = Fx::start(clock, |claude, _| {
        path = write_transcript(
            claude,
            "-tmp-repo",
            "s1",
            &[user_line("s1", &repo, t0, "Go")],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Working));
    let start = fx.sink.len();
    append(
        &path,
        &end_line("s1", &repo, t0 + time::Duration::seconds(5), "Done."),
    );
    fx.wait_list_after(start, |l| has(l, "s1", |a| a.state == AgentState::Done));
}

#[test]
fn appended_tool_use_emits_newer_last_entry_at_with_same_state() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let mut path = PathBuf::new();
    let fx = Fx::start(clock, |claude, _| {
        path = write_transcript(
            claude,
            "-tmp-repo",
            "s1",
            &[user_line("s1", &repo, t0, "Go")],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let first = fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Working));
    let before = agent(&first, "s1").unwrap().last_entry_at;
    assert!(before.is_some());
    let start = fx.sink.len();
    append(
        &path,
        &tool_line(
            "s1",
            &repo,
            t0 + time::Duration::seconds(3),
            "Read",
            serde_json::json!({"file_path": "/x"}),
        ),
    );
    let next = fx.wait_list_after(start, |l| has(l, "s1", |a| a.last_entry_at > before));
    assert_eq!(agent(&next, "s1").unwrap().state, AgentState::Working);
}

#[test]
fn worktree_beats_parent() {
    let (_r, repo) = canon_dir();
    let wt = repo.join(".claude/worktrees/a");
    fs::create_dir_all(wt.join("src")).unwrap();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let cwd = wt.join("src");
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-r-a", "s1", &[user_line("s1", &cwd, t0, "Go")]);
    });
    fx.svc
        .set_repos(vec![(RepoId(1), repo.clone()), (RepoId(2), wt.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.repo_id == RepoId(2)));
}

#[test]
fn unmapped_cwd_not_listed() {
    let (_r, repo) = canon_dir();
    let (_o, other) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-other",
            "lost",
            &[user_line("lost", &other, t0, "x")],
        );
        write_transcript(claude, "-repo", "s1", &[user_line("s1", &repo, t0, "y")]);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    assert!(agent(&list, "lost").is_none(), "{list:#?}");
}

#[test]
fn removed_root_drops_agent_and_activity() {
    let (_r, repo) = canon_dir();
    // A linked worktree beside its parent, as `git worktree add ../wt` makes.
    let (_w, wt) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-wt", "s1", &[user_line("s1", &wt, t0, "Go")]);
    });
    let fired = Arc::new(Mutex::new(Vec::new()));
    let f = fired.clone();
    fx.svc
        .on_active_changed(Box::new(move |r| f.lock().unwrap().push(r)));
    fx.svc
        .set_repos(vec![(RepoId(1), repo.clone()), (RepoId(2), wt.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.repo_id == RepoId(2)));
    assert!(fx.svc.active(RepoId(2)));
    // The activation callback runs after the emit: wait for it before clearing.
    poll("activation callback for repo 2", || {
        fired.lock().unwrap().contains(&RepoId(2))
    });
    fired.lock().unwrap().clear();

    let start = fx.sink.len();
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list_after(start, |l| l.agents.is_empty());
    assert!(!fx.svc.active(RepoId(2)));
    assert!(!fx.svc.active(RepoId(1)));
    poll("callback for repo 2", || {
        fired.lock().unwrap().contains(&RepoId(2))
    });
}

#[test]
fn removed_nested_worktree_hides_agent() {
    let (_r, repo) = canon_dir();
    let wt = repo.join(".claude/worktrees/a");
    fs::create_dir_all(&wt).unwrap();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-r-a", "s1", &[user_line("s1", &wt, t0, "Go")]);
    });
    fx.svc
        .set_repos(vec![(RepoId(1), repo.clone()), (RepoId(2), wt.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.repo_id == RepoId(2)));

    fs::remove_dir_all(&wt).unwrap();
    let start = fx.sink.len();
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list_after(start, |l| l.agents.is_empty());
    assert!(!fx.svc.active(RepoId(1)));
    assert!(!fx.svc.active(RepoId(2)));
}

#[test]
fn cwd_created_later_is_mapped_then() {
    let (_r, repo) = canon_dir();
    let later = repo.join("later");
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-repo", "s0", &[user_line("s0", &repo, t0, "Here")]);
        write_transcript(claude, "-later", "s1", &[user_line("s1", &later, t0, "Go")]);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s0").is_some());
    assert!(agent(&list, "s1").is_none(), "missing cwd is not mapped");

    fs::create_dir_all(&later).unwrap();
    let start = fx.sink.len();
    fx.clock.advance(time::Duration::seconds(2));
    fx.wait_list_after(start, |l| has(l, "s1", |a| a.repo_id == RepoId(1)));
}

#[test]
fn drop_file_permission_sets_needs_permission_and_is_deleted() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &[
                user_line("s1", &repo, t0, "Go"),
                tool_line(
                    "s1",
                    &repo,
                    t0,
                    "Bash",
                    serde_json::json!({"command": "rm -rf build"}),
                ),
            ],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Working));
    let start = fx.sink.len();
    let file = drop_hook(
        &fx.events,
        "123-1800000000",
        serde_json::json!({
            "session_id": "s1", "cwd": repo, "hook_event_name": "Notification",
            "notification_type": "permission_prompt",
            "message": "Claude needs your permission to use Bash"
        }),
    );
    let list = fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.state == AgentState::NeedsPermission)
    });
    assert!(agent(&list, "s1").unwrap().wait.is_some());
    poll("drop file deleted", || !file.exists());
    assert!(fx.svc.active(RepoId(1)));
}

#[test]
fn other_hook_after_permission_keeps_needs_permission() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let fx = Fx::start(clock, |claude, events| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &[
                user_line("s1", &repo, t0, "Go"),
                tool_line(
                    "s1",
                    &repo,
                    t0,
                    "Bash",
                    serde_json::json!({"command": "rm -rf build"}),
                ),
            ],
        );
        let perm = drop_hook(
            events,
            "1-1",
            serde_json::json!({
                "session_id": "s1", "cwd": repo, "hook_event_name": "Notification",
                "notification_type": "permission_prompt", "message": "permission"
            }),
        );
        set_mtime(&perm, Duration::from_secs(30));
        let idle = drop_hook(
            events,
            "1-2",
            serde_json::json!({
                "session_id": "s1", "cwd": repo, "hook_event_name": "Notification",
                "notification_type": "idle_prompt", "message": "Claude is waiting"
            }),
        );
        set_mtime(&idle, Duration::from_secs(20));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    assert_eq!(
        agent(&list, "s1").unwrap().state,
        AgentState::NeedsPermission
    );
}

#[test]
fn may_need_you_until_session_sends_hooks() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &[
                user_line("s1", &repo, t0, "Go"),
                tool_line(
                    "s1",
                    &repo,
                    t0,
                    "Bash",
                    serde_json::json!({"command": "sleep 600"}),
                ),
            ],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.hooks_in(&[0]);
    // Started before Install: no hook events, so the hint stays.
    let list = fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Working));
    let a = agent(&list, "s1").unwrap();
    assert!(a.may_need_you);
    assert!(!a.hooks_active);

    let start = fx.sink.len();
    drop_hook(
        &fx.events,
        "2-1",
        serde_json::json!({
            "session_id": "s1", "cwd": repo, "hook_event_name": "Notification",
            "notification_type": "idle_prompt", "message": "Claude is waiting"
        }),
    );
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.hooks_active));
    let a = agent(&list, "s1").unwrap();
    assert!(!a.may_need_you);
    assert_eq!(a.state, AgentState::Working);

    // Uninstalled: the session's hooks no longer count.
    let start = fx.sink.len();
    fx.hooks_in(&[]);
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| !a.hooks_active));
    assert!(agent(&list, "s1").unwrap().may_need_you);
}

#[test]
fn stale_drop_file_deleted_unread() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let mut file = PathBuf::new();
    let fx = Fx::start(clock, |claude, events| {
        write_transcript(claude, "-repo", "s1", &[user_line("s1", &repo, t0, "Go")]);
        file = drop_hook(
            events,
            "1-1",
            serde_json::json!({
                "session_id": "s1", "cwd": repo, "hook_event_name": "Notification",
                "notification_type": "permission_prompt", "message": "permission"
            }),
        );
        set_mtime(&file, Duration::from_secs(2 * 3600));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    assert_eq!(agent(&list, "s1").unwrap().state, AgentState::Working);
    poll("stale drop file deleted", || !file.exists());
    assert_eq!(
        agent(&fx.svc.list(), "s1").unwrap().state,
        AgentState::Working
    );
}

#[test]
fn hide_hides_done_until_working_again() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let mut path = PathBuf::new();
    let fx = Fx::start(clock, |claude, _| {
        path = write_transcript(
            claude,
            "-repo",
            "s1",
            &[
                user_line("s1", &repo, t0, "Go"),
                end_line("s1", &repo, t0 + time::Duration::seconds(1), "Done."),
            ],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Done && !a.hidden));

    let start = fx.sink.len();
    fx.svc.hide("s1");
    fx.wait_list_after(start, |l| has(l, "s1", |a| a.hidden));

    let start = fx.sink.len();
    append(
        &path,
        &user_line("s1", &repo, t0 + time::Duration::seconds(2), "Again"),
    );
    fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.state == AgentState::Working && !a.hidden)
    });

    // Hiding a working agent is a no-op: once done it shows again.
    fx.svc.hide("s1");
    let start = fx.sink.len();
    append(
        &path,
        &end_line("s1", &repo, t0 + time::Duration::seconds(3), "Ok."),
    );
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.state == AgentState::Done));
    assert!(!agent(&list, "s1").unwrap().hidden);
}

#[test]
fn hidden_agent_shows_again_after_whole_turn_in_one_read() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let mut path = PathBuf::new();
    let fx = Fx::start(clock, |claude, _| {
        path = write_transcript(
            claude,
            "-repo",
            "s1",
            &[
                user_line("s1", &repo, t0, "Go"),
                end_line("s1", &repo, t0 + time::Duration::seconds(1), "Done."),
            ],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Done));
    let start = fx.sink.len();
    fx.svc.hide("s1");
    fx.wait_list_after(start, |l| has(l, "s1", |a| a.hidden));

    // Prompt and end of turn in one write: the service never sees it working.
    let start = fx.sink.len();
    append(
        &path,
        &format!(
            "{}\n{}",
            user_line("s1", &repo, t0 + time::Duration::seconds(2), "More"),
            end_line("s1", &repo, t0 + time::Duration::seconds(3), "Done again.")
        ),
    );
    fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.state == AgentState::Done && !a.hidden)
    });
}

/// A session `s1` in `repo` asking a question since `t0 + 1s`.
fn question_turn(repo: &Path, t0: OffsetDateTime) -> Vec<String> {
    vec![
        user_line("s1", repo, t0, "Go"),
        tool_line(
            "s1",
            repo,
            t0 + time::Duration::seconds(1),
            "AskUserQuestion",
            question_input(),
        ),
    ]
}

#[test]
fn hide_hides_waiting_until_new_entry() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let mut path = PathBuf::new();
    let fx = Fx::start(clock, |claude, _| {
        path = write_transcript(claude, "-repo", "s1", &question_turn(&repo, t0));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| {
        has(l, "s1", |a| {
            a.state == AgentState::AsksQuestion && !a.hidden
        })
    });

    let start = fx.sink.len();
    fx.svc.hide("s1");
    fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.state == AgentState::AsksQuestion && a.hidden)
    });

    // The answer is a new transcript entry: the agent shows again.
    let start = fx.sink.len();
    append(
        &path,
        &user_line("s1", &repo, t0 + time::Duration::seconds(2), "Answer"),
    );
    fx.wait_list_after(start, |l| has(l, "s1", |a| !a.hidden));
}

#[test]
fn hidden_waiting_agent_stays_hidden_after_session_end() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-repo", "s1", &question_turn(&repo, t0));
    });
    fx.hooks_in(&[0]);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::AsksQuestion));

    let start = fx.sink.len();
    fx.svc.hide("s1");
    fx.wait_list_after(start, |l| has(l, "s1", |a| a.hidden));

    let start = fx.sink.len();
    drop_hook(
        &fx.events,
        "1-end",
        serde_json::json!({"hook_event_name": "SessionEnd", "session_id": "s1"}),
    );
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.closed));
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.state, AgentState::Done);
    assert!(a.hidden, "closing does not show a hidden agent again");
}

#[test]
fn hidden_waiting_agent_shows_again_on_hook_only_permission() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-repo", "s1", &question_turn(&repo, t0));
    });
    fx.hooks_in(&[0]);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::AsksQuestion));

    let start = fx.sink.len();
    fx.svc.hide("s1");
    fx.wait_list_after(start, |l| has(l, "s1", |a| a.hidden));

    // A background subagent asks for permission: a hook, no new transcript entry.
    let start = fx.sink.len();
    drop_hook(
        &fx.events,
        "2-1800000000",
        serde_json::json!({
            "session_id": "s1", "cwd": repo, "hook_event_name": "Notification",
            "notification_type": "permission_prompt", "agent_id": "a1",
            "message": "Claude needs your permission to use Bash"
        }),
    );
    fx.wait_list_after(start, |l| {
        has(l, "s1", |a| {
            a.state == AgentState::NeedsPermission && !a.hidden
        })
    });
}

#[test]
fn hidden_waiting_agent_keeps_no_repo_active() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-repo", "s1", &question_turn(&repo, t0));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::AsksQuestion));
    assert!(fx.svc.active(RepoId(1)));

    let start = fx.sink.len();
    fx.svc.hide("s1");
    fx.wait_list_after(start, |l| has(l, "s1", |a| a.hidden));
    assert!(!fx.svc.active(RepoId(1)));
}

#[test]
fn active_only_for_working_and_waiting() {
    let (_a, r1) = canon_dir();
    let (_b, r2) = canon_dir();
    let (_c, r3) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-r1", "w", &[user_line("w", &r1, t0, "Work")]);
        write_transcript(
            claude,
            "-r2",
            "q",
            &[
                user_line("q", &r2, t0, "Ask"),
                tool_line("q", &r2, t0, "AskUserQuestion", question_input()),
            ],
        );
        write_transcript(
            claude,
            "-r3",
            "d",
            &[
                user_line("d", &r3, t0, "Done"),
                end_line("d", &r3, t0 + time::Duration::seconds(1), "Ok."),
            ],
        );
    });
    fx.svc.set_repos(vec![
        (RepoId(1), r1.clone()),
        (RepoId(2), r2.clone()),
        (RepoId(3), r3.clone()),
    ]);
    let list = fx.wait_list(|l| l.agents.len() == 3);
    assert_eq!(agent(&list, "q").unwrap().state, AgentState::AsksQuestion);
    let ids: Vec<&str> = list.agents.iter().map(|a| a.session_id.as_str()).collect();
    assert_eq!(ids, ["d", "q", "w"], "sorted by session id");
    assert!(fx.svc.active(RepoId(1)));
    assert!(fx.svc.active(RepoId(2)));
    assert!(!fx.svc.active(RepoId(3)));
}

#[test]
fn tick_marks_silent_working_agent_stale() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-repo", "s1", &[user_line("s1", &repo, t0, "Go")]);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Working));
    let start = fx.sink.len();
    fx.clock.advance(time::Duration::minutes(31));
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.stale));
    assert_eq!(agent(&list, "s1").unwrap().state, AgentState::Done);
    assert!(!fx.svc.active(RepoId(1)));
}

#[test]
fn config_from_env_defaults_to_home_claude() {
    let env = ramuri_core::ProcEnv {
        path: "/usr/bin:/bin".into(),
        shell: "/bin/sh".into(),
        git: "/usr/bin/git".into(),
    };
    let c = AgentsConfig::from_env(&env, Path::new("/data"));
    assert_eq!(c.events_dir, Path::new("/data/agent-events"));
    assert_eq!(c.tick, Duration::from_secs(30));
    assert_eq!(c.startup_window, Duration::from_secs(24 * 3600));
    assert_eq!(c.claude_dirs.len(), 1);
    assert!(c.default_claude_dir().is_absolute());
}

fn clock_now(clock: &Arc<FakeClock>) -> OffsetDateTime {
    use ramuri_core::runtime::Clock;
    clock.now()
}

fn agent_in<'a>(list: &'a AgentList, session: &str, dir: &Path) -> Option<&'a AgentInfo> {
    list.agents
        .iter()
        .find(|a| a.session_id == session && a.home_dir == dir)
}

#[test]
fn sessions_from_every_claude_dir_listed_with_their_dir() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let fx = Fx::start_dirs(clock, 2, 2, |dirs, _| {
        write_transcript(&dirs[0], "-repo", "s1", &[user_line("s1", &repo, t0, "A")]);
        write_transcript(&dirs[1], "-repo", "s2", &[user_line("s2", &repo, t0, "B")]);
        // Same stem in both dirs: two distinct sessions.
        write_transcript(
            &dirs[0],
            "-repo",
            "dup",
            &[user_line("dup", &repo, t0, "dA")],
        );
        write_transcript(
            &dirs[1],
            "-repo",
            "dup",
            &[user_line("dup", &repo, t0, "dB")],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let (a, b) = (fx.claude[0].clone(), fx.claude[1].clone());
    let list = fx.wait_list(|l| l.agents.len() == 4);
    assert!(agent_in(&list, "s1", &a).is_some());
    assert!(agent_in(&list, "s2", &b).is_some());
    assert_eq!(agent_in(&list, "dup", &a).unwrap().title, "dA");
    assert_eq!(agent_in(&list, "dup", &b).unwrap().title, "dB");
    assert_eq!(fx.svc.claude_dirs(), vec![a, b]);
}

#[test]
fn set_claude_dirs_adds_and_drops_sessions() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let mut second = PathBuf::new();
    let fx = Fx::start_dirs(clock, 2, 1, |dirs, _| {
        write_transcript(&dirs[0], "-repo", "s1", &[user_line("s1", &repo, t0, "A")]);
        second = write_transcript(&dirs[1], "-repo", "s2", &[user_line("s2", &repo, t0, "B")]);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let (a, b) = (fx.claude[0].clone(), fx.claude[1].clone());
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    assert!(agent(&list, "s2").is_none());

    // Added: its recent session shows, and it is watched from then on.
    let start = fx.sink.len();
    fx.svc.set_claude_dirs(vec![a.clone(), b.clone()]);
    let list = fx.wait_list_after(start, |l| agent_in(l, "s2", &b).is_some());
    assert_eq!(agent(&list, "s2").unwrap().state, AgentState::Working);
    let start = fx.sink.len();
    append(
        &second,
        &end_line("s2", &repo, t0 + time::Duration::seconds(1), "ok"),
    );
    fx.wait_list_after(start, |l| has(l, "s2", |x| x.state == AgentState::Done));

    // Removed: its sessions go, the others stay.
    let start = fx.sink.len();
    fx.svc.set_claude_dirs(vec![a.clone()]);
    let list = fx.wait_list_after(start, |l| agent(l, "s2").is_none());
    assert!(agent_in(&list, "s1", &a).is_some());
    assert_eq!(fx.svc.claude_dirs(), vec![a]);
}

#[test]
fn removed_claude_dir_drops_activity() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_dirs(clock, 2, 2, |dirs, _| {
        write_transcript(&dirs[1], "-repo", "s2", &[user_line("s2", &repo, t0, "B")]);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s2", |a| a.state == AgentState::Working));
    assert!(fx.svc.active(RepoId(1)));
    let start = fx.sink.len();
    fx.svc.set_claude_dirs(vec![fx.claude[0].clone()]);
    fx.wait_list_after(start, |l| l.agents.is_empty());
    assert!(!fx.svc.active(RepoId(1)));
}

#[test]
fn hooks_active_only_for_dirs_with_hooks_installed() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let mut paths = Vec::new();
    let fx = Fx::start_dirs(clock, 2, 2, |dirs, events| {
        for (i, s) in ["s1", "s2"].iter().enumerate() {
            let p = write_transcript(&dirs[i], "-repo", s, &[user_line(s, &repo, t0, "Go")]);
            drop_hook(
                events,
                &format!("{i}-1"),
                serde_json::json!({
                    "session_id": s, "cwd": repo, "hook_event_name": "UserPromptSubmit",
                    "transcript_path": p,
                }),
            );
            paths.push(p);
        }
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.hooks_in(&[0]);
    let list = fx.wait_list(|l| has(l, "s1", |a| a.hooks_active));
    assert!(!agent(&list, "s2").unwrap().hooks_active);
    assert_eq!(agent(&list, "s1").unwrap().home_dir, fx.claude[0]);

    let start = fx.sink.len();
    fx.hooks_in(&[1]);
    let list = fx.wait_list_after(start, |l| has(l, "s2", |a| a.hooks_active));
    assert!(!agent(&list, "s1").unwrap().hooks_active);
}

#[test]
fn hook_with_unwatched_transcript_path_ignored() {
    let (_r, repo) = canon_dir();
    let (_o, other) = canon_dir();
    let clock = now_clock();
    let fx = Fx::start(clock, |_, events| {
        drop_hook(
            events,
            "1-1",
            serde_json::json!({
                "session_id": "x1", "cwd": repo, "hook_event_name": "UserPromptSubmit",
                "transcript_path": other.join("projects/-repo/x1.jsonl"),
            }),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    // A later session of a watched dir proves the hook was read by then.
    drop_hook(
        &fx.events,
        "2-1",
        serde_json::json!({
            "session_id": "y1", "cwd": repo, "hook_event_name": "UserPromptSubmit",
            "transcript_path": fx.claude[0].join("projects/-repo/y1.jsonl"),
        }),
    );
    let list = fx.wait_list(|l| agent(l, "y1").is_some());
    assert!(agent(&list, "x1").is_none());
    assert_eq!(agent(&list, "y1").unwrap().home_dir, fx.claude[0]);
}

#[test]
fn effective_claude_dirs_default_first_then_extras_deduped() {
    use ramuri_core::agents::effective_claude_dirs;
    let (_h, home) = canon_dir();
    let default = home.join(".claude");
    let two = home.join(".claude-two");
    fs::create_dir_all(&default).unwrap();
    fs::create_dir_all(&two).unwrap();
    // A symlink to the default dir is the same dir.
    let link = home.join("link");
    std::os::unix::fs::symlink(&default, &link).unwrap();
    let extras: Vec<String> = vec![
        "~/.claude-two".into(),
        link.to_string_lossy().into_owned(),
        two.to_string_lossy().into_owned(),
        "/missing/claude".into(),
        "/missing/claude/".into(),
        "relative/dir".into(),
    ];
    let dirs = effective_claude_dirs(std::slice::from_ref(&default), &extras, Some(&home));
    assert_eq!(dirs, vec![default, two, PathBuf::from("/missing/claude")]);
}

#[test]
fn resume_command_prefixes_config_dir_off_default() {
    use ramuri_core::agents::resume_command;
    let default = Path::new("/h/.claude");
    assert_eq!(
        resume_command("s-1", default, default),
        "claude --resume s-1"
    );
    assert_eq!(
        resume_command("s-1", Path::new("/h/my claude"), default),
        "CLAUDE_CONFIG_DIR='/h/my claude' claude --resume s-1"
    );
    assert_eq!(
        resume_command("it's", default, default),
        "claude --resume 'it'\\''s'"
    );
}

#[test]
fn tick_scans_only_dirs_without_projects_watcher() {
    let (_r, repo) = canon_dir();
    let (_m, missing_base) = canon_dir();
    let missing = missing_base.join("claude-later");
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let mut fx = Fx::start_dirs(clock.clone(), 1, 1, |dirs, _| {
        write_transcript(&dirs[0], "-repo", "s1", &[user_line("s1", &repo, t0, "Go")]);
    });
    fx.claude.push(missing.clone());
    let populated = fx.claude[0].clone();
    fx.svc
        .set_claude_dirs(vec![populated.clone(), missing.clone()]);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| agent(l, "s1").is_some());
    // The rescan of set_claude_dirs is done once the missing dir was scanned.
    poll("first scan of the missing dir", || {
        fx.svc.scan_count(&missing) > 0
    });
    // Let a startup rescan still in flight finish (no tick runs meanwhile).
    thread::sleep(Duration::from_millis(300));
    let populated_scans = fx.svc.scan_count(&populated);

    // Ticks retry only the dir without a `projects` watcher.
    let before = fx.svc.scan_count(&missing);
    poll("tick scans the missing dir", || {
        fx.clock.advance(time::Duration::seconds(2));
        thread::sleep(Duration::from_millis(30));
        fx.svc.scan_count(&missing) >= before + 2
    });
    assert_eq!(fx.svc.scan_count(&populated), populated_scans);

    // Once its `projects` appears, a tick picks its sessions up.
    write_transcript(
        &missing,
        "-repo",
        "s2",
        &[user_line("s2", &repo, t0, "Later")],
    );
    poll("session of the late dir", || {
        fx.clock.advance(time::Duration::seconds(2));
        thread::sleep(Duration::from_millis(30));
        agent(&fx.svc.list(), "s2").is_some()
    });
    // (Starting the new watcher may report the fresh `projects` folder
    // itself, a one-time full rescan.) With every dir watched, ticks scan
    // nothing.
    thread::sleep(Duration::from_millis(300));
    let (a, b) = (fx.svc.scan_count(&populated), fx.svc.scan_count(&missing));
    for _ in 0..3 {
        fx.clock.advance(time::Duration::seconds(2));
        thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(fx.svc.scan_count(&populated), a);
    assert_eq!(fx.svc.scan_count(&missing), b);
}

// Background subagents (spec 2026-11-29).

/// The prompt, an async `Agent` launch of `agent_id` and the end of the turn.
fn background_turn(session: &str, cwd: &Path, at: OffsetDateTime, agent_id: &str) -> Vec<String> {
    let s = time::Duration::seconds;
    vec![
        user_line(session, cwd, at, "Scan the repo"),
        tool_line(session, cwd, at + s(1), "Agent", serde_json::json!({"prompt": "x"})),
        serde_json::json!({
            "type": "user", "isSidechain": false, "sessionId": session,
            "cwd": cwd, "timestamp": ts(at + s(2)),
            "toolUseResult": {"isAsync": true, "status": "async_launched", "agentId": agent_id},
            "message": {"role": "user",
                "content": [{"type": "tool_result", "tool_use_id": "toolu_Agent", "content": "launched"}]}
        })
        .to_string(),
        end_line(session, cwd, at + s(3), "Running in the background."),
    ]
}

/// Writes `projects/<dir>/<session>/subagents/agent-<agent>.<ext>`.
fn write_subagent(claude: &Path, dir: &str, session: &str, agent: &str, ext: &str, text: &str) {
    let folder = claude
        .join("projects")
        .join(dir)
        .join(session)
        .join("subagents");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(format!("agent-{agent}.{ext}")), text).unwrap();
}

#[test]
fn background_subagent_keeps_agent_working_until_meta_finished() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &background_turn("s1", &repo, t0, "a1"),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.state, AgentState::Working);
    assert_eq!(a.background_agents, 1);
    assert!(a.waiting_for_background);
    assert!(fx.svc.active(RepoId(1)));
    let start = fx.sink.len();
    write_subagent(
        &fx.claude[0],
        "-repo",
        "s1",
        "a1",
        "meta.json",
        r#"{"toolUseId":"toolu_Agent","requestShape":"background","finished":true}"#,
    );
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.state == AgentState::Done));
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.background_agents, 0);
    assert!(!a.waiting_for_background);
}

#[test]
fn finished_meta_present_at_startup_is_not_pending() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &background_turn("s1", &repo, t0, "a1"),
        );
        write_subagent(
            claude,
            "-repo",
            "s1",
            "a1",
            "meta.json",
            r#"{"finished":true}"#,
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.state, AgentState::Done);
    assert_eq!(a.background_agents, 0);
}

#[test]
fn unfinished_meta_at_startup_keeps_pending() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &background_turn("s1", &repo, t0, "a1"),
        );
        write_subagent(
            claude,
            "-repo",
            "s1",
            "a1",
            "meta.json",
            r#"{"finished":false}"#,
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.state, AgentState::Working);
    assert_eq!(a.background_agents, 1);
}

#[test]
fn subagent_jsonl_write_counts_as_activity_without_parsing() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::minutes(40);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &background_turn("s1", &repo, t0, "a1"),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    let a = agent(&list, "s1").unwrap();
    // Silent for 40 minutes: the subagent no longer counts.
    assert_eq!(a.state, AgentState::Done);
    assert_eq!(a.background_agents, 0);
    let start = fx.sink.len();
    let line = user_line("agent-a1", &repo, clock_now(&fx.clock), "Subagent prompt");
    write_subagent(&fx.claude[0], "-repo", "s1", "a1", "jsonl", &line);
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.state == AgentState::Working));
    let a = agent(&list, "s1").unwrap();
    assert!(!a.stale);
    assert!(a.waiting_for_background);
    assert_eq!(a.background_agents, 1);
    assert!(agent(&list, "agent-a1").is_none(), "{list:#?}");
    assert_eq!(
        fx.svc.detail("s1").unwrap().prompt.as_deref(),
        Some("Scan the repo")
    );
}

#[test]
fn closed_session_does_not_count_background() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, events| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &background_turn("s1", &repo, t0, "a1"),
        );
        drop_hook(
            events,
            "1-end",
            serde_json::json!({"hook_event_name": "SessionEnd", "session_id": "s1"}),
        );
    });
    fx.hooks_in(&[0]);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| has(l, "s1", |a| a.closed));
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.state, AgentState::Done);
    assert_eq!(a.background_agents, 0);
}

/// `tool_line` whose request wrote a 1 h prompt cache.
fn tool_line_1h(
    session: &str,
    cwd: &Path,
    at: OffsetDateTime,
    name: &str,
    input: serde_json::Value,
) -> String {
    let mut v: serde_json::Value =
        serde_json::from_str(&tool_line(session, cwd, at, name, input)).unwrap();
    v["message"]["usage"] =
        serde_json::json!({"cache_creation": {"ephemeral_1h_input_tokens": 100}});
    v.to_string()
}

fn expiring_count(fx: &Fx, session: &str) -> usize {
    fx.sink
        .events()
        .iter()
        .filter(|e| matches!(e, CoreEvent::AgentCacheExpiring(n) if n.session_id == session))
        .count()
}

/// Lets the 1 s test tick run `n` times.
fn ticks(fx: &Fx, n: usize) {
    for _ in 0..n {
        fx.clock.advance(time::Duration::seconds(1));
        thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn cache_expiring_notice_emitted_once() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    // Cache written 49m30s ago: 10m30s left, not due yet.
    let t0 = clock_now(&clock) - time::Duration::seconds(49 * 60 + 30);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "q",
            &[
                user_line("q", &repo, t0, "Ask"),
                tool_line_1h("q", &repo, t0, "AskUserQuestion", question_input()),
            ],
        );
        write_session_proc(claude, 42, "q", "cli");
    });
    fx.procs.set_alive(42, true);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "q", |a| a.state == AgentState::AsksQuestion));
    assert_eq!(expiring_count(&fx, "q"), 0, "10m30s left is not due");
    let start = fx.sink.len();
    fx.clock.advance(time::Duration::minutes(1));
    let e = fx.sink.wait_for_after(
        start,
        |e| matches!(e, CoreEvent::AgentCacheExpiring(n) if n.session_id == "q"),
        WAIT,
    );
    let CoreEvent::AgentCacheExpiring(n) = e else {
        unreachable!()
    };
    assert_eq!(n.minutes_left, 10);
    ticks(&fx, 3);
    assert_eq!(expiring_count(&fx, "q"), 1);
}

#[test]
fn setting_off_suppresses_and_records() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(50 * 60 + 30);
    let fx = Fx::start(clock, |claude, _| {
        write_session_proc(claude, 42, "q", "cli")
    });
    fx.procs.set_alive(42, true);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.svc.set_notify_cache_expiring(false);
    write_transcript(
        &fx.claude[0],
        "-repo",
        "q",
        &[
            user_line("q", &repo, t0, "Ask"),
            tool_line_1h("q", &repo, t0, "AskUserQuestion", question_input()),
        ],
    );
    fx.wait_list(|l| has(l, "q", |a| a.state == AgentState::AsksQuestion));
    ticks(&fx, 2);
    assert_eq!(expiring_count(&fx, "q"), 0);
    fx.svc.set_notify_cache_expiring(true);
    ticks(&fx, 2);
    assert_eq!(expiring_count(&fx, "q"), 0, "same wait stays recorded");
}

#[test]
fn setting_off_at_start_never_notifies_startup_wait() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(50 * 60 + 30);
    let fx = Fx::start_with(clock, 1, 1, false, |dirs, _| {
        write_transcript(
            &dirs[0],
            "-repo",
            "q",
            &[
                user_line("q", &repo, t0, "Ask"),
                tool_line_1h("q", &repo, t0, "AskUserQuestion", question_input()),
            ],
        );
        write_session_proc(&dirs[0], 42, "q", "cli");
    });
    fx.procs.set_alive(42, true);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "q", |a| a.state == AgentState::AsksQuestion));
    ticks(&fx, 2);
    assert_eq!(expiring_count(&fx, "q"), 0);
}

fn waiting_count(fx: &Fx, session: &str) -> usize {
    fx.sink
        .events()
        .iter()
        .filter(|e| matches!(e, CoreEvent::AgentWaiting(n) if n.session_id == session))
        .count()
}

/// Writes a session `q` that asks a question now.
fn ask_now(fx: &Fx, repo: &Path) {
    let t0 = clock_now(&fx.clock);
    write_transcript(
        &fx.claude[0],
        "-repo",
        "q",
        &[
            user_line("q", repo, t0, "Ask"),
            tool_line("q", repo, t0, "AskUserQuestion", question_input()),
        ],
    );
}

#[test]
fn waiting_notice_on_new_question() {
    let (_r, repo) = canon_dir();
    let fx = Fx::start(now_clock(), |claude, _| {
        write_session_proc(claude, 42, "q", "cli")
    });
    fx.procs.set_alive(42, true);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.svc.set_notify_waiting(true);
    let start = fx.sink.len();
    ask_now(&fx, &repo);
    let e = fx.sink.wait_for_after(
        start,
        |e| matches!(e, CoreEvent::AgentWaiting(n) if n.session_id == "q"),
        WAIT,
    );
    let CoreEvent::AgentWaiting(n) = e else {
        unreachable!()
    };
    assert!(matches!(n.wait, Some(AgentWait::Question { .. })));
    ticks(&fx, 3);
    assert_eq!(waiting_count(&fx, "q"), 1);
}

#[test]
fn waiting_notice_off_by_default_and_recorded() {
    let (_r, repo) = canon_dir();
    let fx = Fx::start(now_clock(), |claude, _| {
        write_session_proc(claude, 42, "q", "cli")
    });
    fx.procs.set_alive(42, true);
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    ask_now(&fx, &repo);
    fx.wait_list(|l| has(l, "q", |a| a.state == AgentState::AsksQuestion));
    ticks(&fx, 2);
    assert_eq!(waiting_count(&fx, "q"), 0);
    fx.svc.set_notify_waiting(true);
    ticks(&fx, 2);
    assert_eq!(waiting_count(&fx, "q"), 0, "same wait stays recorded");
}

// Subagent cards (spec 2026-11-30).

/// A sidechain `assistant` entry with one tool use `toolu_<n>`.
fn sub_step(at: OffsetDateTime, n: u32) -> String {
    serde_json::json!({
        "type": "assistant", "isSidechain": true, "agentId": "a1", "timestamp": ts(at),
        "message": {"role": "assistant", "content": [{"type": "tool_use",
            "id": format!("toolu_{n}"), "name": "Bash", "input": {"command": format!("step {n}")}}]}
    })
    .to_string()
}

/// `n` steps, one line each, newline-terminated.
fn sub_steps(at: OffsetDateTime, n: u32) -> String {
    (1..=n).map(|i| sub_step(at, i) + "\n").collect()
}

fn subagent_path(claude: &Path, session: &str, agent: &str, ext: &str) -> PathBuf {
    claude
        .join("projects")
        .join("-repo")
        .join(session)
        .join("subagents")
        .join(format!("agent-{agent}.{ext}"))
}

fn only_subagent(fx: &Fx, session: &str) -> SubagentInfo {
    let mut subs = fx.svc.detail(session).unwrap().subagents;
    assert_eq!(subs.len(), 1, "{subs:#?}");
    subs.remove(0)
}

const EXPLORE_META: &str = r#"{"agentType":"Explore","description":"Scan","toolUseId":"toolu_Agent","requestShape":"background"}"#;

/// A session with a background subagent `a1` whose files `setup` writes.
fn subagent_fx(setup: impl FnOnce(&Path, OffsetDateTime)) -> (TempDir, Fx, OffsetDateTime) {
    let (r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &background_turn("s1", &repo, t0, "a1"),
        );
        setup(claude, t0);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| agent(l, "s1").is_some());
    (r, fx, t0)
}

#[test]
fn detail_lists_subagents() {
    let (_r, fx, _) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "meta.json", EXPLORE_META);
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 2));
    });
    let sub = only_subagent(&fx, "s1");
    assert_eq!(sub.agent_id, "a1");
    assert_eq!(sub.steps, 2);
    assert_eq!(sub.agent_type.as_deref(), Some("Explore"));
    assert_eq!(sub.description.as_deref(), Some("Scan"));
    assert_eq!(sub.state, SubagentState::Running);
}

#[test]
fn detail_reads_only_new_lines() {
    let (_r, fx, t0) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "meta.json", EXPLORE_META);
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 2));
    });
    assert_eq!(only_subagent(&fx, "s1").steps, 2);
    assert_eq!(fx.svc.open_subagent_readers(), 1);
    append(
        &subagent_path(&fx.claude[0], "s1", "a1", "jsonl"),
        &sub_step(t0, 3),
    );
    assert_eq!(only_subagent(&fx, "s1").steps, 3);
    assert_eq!(fx.svc.open_subagent_readers(), 1);
}

#[test]
fn finished_subagents_parsed_once() {
    let (_r, fx, _) = subagent_fx(|claude, t0| {
        write_subagent(
            claude,
            "-repo",
            "s1",
            "a1",
            "meta.json",
            r#"{"agentType":"Explore","requestShape":"background","finished":true}"#,
        );
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 2));
    });
    let sub = only_subagent(&fx, "s1");
    assert_eq!(sub.steps, 2);
    assert_eq!(sub.state, SubagentState::Done);
    assert_eq!(fx.svc.open_subagent_readers(), 0);
    fs::write(
        subagent_path(&fx.claude[0], "s1", "a1", "jsonl"),
        "garbage\n".repeat(100),
    )
    .unwrap();
    assert_eq!(only_subagent(&fx, "s1").steps, 2);
    assert_eq!(fx.svc.open_subagent_readers(), 0);
}

#[test]
fn detail_picks_up_meta_written_later() {
    let (_r, fx, _) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 1));
    });
    let sub = only_subagent(&fx, "s1");
    assert_eq!(sub.agent_type, None);
    assert_eq!(sub.steps, 1);
    write_subagent(
        &fx.claude[0],
        "-repo",
        "s1",
        "a1",
        "meta.json",
        EXPLORE_META,
    );
    let sub = only_subagent(&fx, "s1");
    assert_eq!(sub.agent_type.as_deref(), Some("Explore"));
    assert_eq!(sub.steps, 1);
}

#[test]
fn detail_restarts_truncated_subagent() {
    let (_r, fx, t0) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 3));
    });
    assert_eq!(only_subagent(&fx, "s1").steps, 3);
    fs::write(
        subagent_path(&fx.claude[0], "s1", "a1", "jsonl"),
        sub_steps(t0, 1),
    )
    .unwrap();
    assert_eq!(only_subagent(&fx, "s1").steps, 1);
    assert_eq!(fx.svc.open_subagent_readers(), 1);
}

#[test]
fn no_subagent_reads_without_detail() {
    let (_r, fx, t0) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 1));
    });
    let start = fx.sink.len();
    let path = subagent_path(&fx.claude[0], "s1", "a1", "jsonl");
    append(&path, &sub_step(t0, 2));
    // `subagents_changed_at` has whole seconds: move to a later one.
    mtime_later(&path);
    fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.subagents_changed_at.is_some())
    });
    assert_eq!(fx.svc.open_subagent_readers(), 0);
}

#[test]
fn subagent_event_changes_subagents_changed_at() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &[
                user_line("s1", &repo, t0, "Go"),
                end_line("s1", &repo, t0, "Done."),
            ],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    assert_eq!(agent(&list, "s1").unwrap().subagents_changed_at, None);
    let start = fx.sink.len();
    // A subagent the transcript does not list as background (e.g. foreground).
    write_subagent(
        &fx.claude[0],
        "-repo",
        "s1",
        "f1",
        "jsonl",
        &sub_steps(t0, 1),
    );
    let list = fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.subagents_changed_at.is_some())
    });
    assert_eq!(agent(&list, "s1").unwrap().state, AgentState::Done);
}

#[test]
fn permission_hook_with_agent_id_marks_subagent() {
    let (_r, fx, _) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "meta.json", EXPLORE_META);
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 1));
    });
    let start = fx.sink.len();
    drop_hook(
        &fx.events,
        "1-perm",
        serde_json::json!({
            "session_id": "s1", "hook_event_name": "Notification",
            "notification_type": "permission_prompt", "agent_id": "a1",
            "message": "Claude needs your permission to use Bash"
        }),
    );
    fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.state == AgentState::NeedsPermission)
    });
    assert_eq!(
        only_subagent(&fx, "s1").state,
        SubagentState::NeedsPermission
    );
}

#[test]
fn idle_subagent_cache_evicted_after_ten_minutes() {
    let (_r, fx, _) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 1));
    });
    only_subagent(&fx, "s1");
    assert_eq!(fx.svc.open_subagent_readers(), 1);
    fx.clock.advance(time::Duration::minutes(11));
    poll("cache evicted", || fx.svc.open_subagent_readers() == 0);
}

#[test]
fn subagents_changed_at_is_whole_seconds() {
    let (_r, fx, t0) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 1));
    });
    let start = fx.sink.len();
    let path = subagent_path(&fx.claude[0], "s1", "a1", "jsonl");
    append(&path, &sub_step(t0, 2));
    let later = OffsetDateTime::from(mtime_later(&path));
    let second = later.replace_nanosecond(0).unwrap();
    let list = fx.wait_list_after(start, |l| {
        has(l, "s1", |a| {
            a.subagents_changed_at.is_some_and(|t| t >= second)
        })
    });
    let at = agent(&list, "s1").unwrap().subagents_changed_at.unwrap();
    assert_eq!(at, second, "mtime {later}");
}

/// Sets the mtime of `path` 2.5 s ahead, so a write lands in a later second
/// than the one before.
fn mtime_later(path: &Path) -> std::time::SystemTime {
    let later = std::time::SystemTime::now() + std::time::Duration::from_millis(2500);
    fs::File::options()
        .append(true)
        .open(path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    later
}

#[cfg(unix)]
#[test]
fn unreadable_meta_retried_on_next_detail() {
    use std::os::unix::fs::PermissionsExt;
    let (_r, fx, _) = subagent_fx(|claude, t0| {
        write_subagent(claude, "-repo", "s1", "a1", "meta.json", EXPLORE_META);
        write_subagent(claude, "-repo", "s1", "a1", "jsonl", &sub_steps(t0, 1));
    });
    let meta = subagent_path(&fx.claude[0], "s1", "a1", "meta.json");
    // A read error (mode 000) leaves the mtime and size unchanged.
    fs::set_permissions(&meta, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&meta).is_ok() {
        // Running as root: the read cannot fail, nothing to check.
        return;
    }
    assert_eq!(only_subagent(&fx, "s1").agent_type, None);
    fs::set_permissions(&meta, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        only_subagent(&fx, "s1").agent_type.as_deref(),
        Some("Explore")
    );
}

// Background commands.

/// The prompt, a `Bash` moved to the background as `task` (output in
/// `output`) and the end of the turn.
fn command_turn(
    session: &str,
    cwd: &Path,
    at: OffsetDateTime,
    task: &str,
    output: &Path,
) -> Vec<String> {
    let s = time::Duration::seconds;
    vec![
        user_line(session, cwd, at, "Run the tests"),
        tool_line(session, cwd, at + s(1), "Bash", serde_json::json!({"command": "cargo test", "run_in_background": true})),
        serde_json::json!({
            "type": "user", "isSidechain": false, "sessionId": session,
            "cwd": cwd, "timestamp": ts(at + s(2)),
            "toolUseResult": {"stdout": "", "stderr": "", "interrupted": false, "backgroundTaskId": task},
            "message": {"role": "user",
                "content": [{"type": "tool_result", "tool_use_id": "toolu_Bash",
                    "content": format!("Command running in background with ID: {task}. Output is being written to: {}. You will be notified when it completes.", output.display())}]}
        })
        .to_string(),
        end_line(session, cwd, at + s(3), "Waiting for the tests."),
    ]
}

#[test]
fn background_command_keeps_agent_working_until_notification() {
    let (_r, repo) = canon_dir();
    let (_o, out) = canon_dir();
    let output = out.join("bash1.output");
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "s1",
            &command_turn("s1", &repo, t0, "bash1", &output),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "s1").is_some());
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.state, AgentState::Working);
    assert!(a.waiting_for_background);
    assert_eq!(a.background_commands, 1);
    assert_eq!(a.background_agents, 0);
    let start = fx.sink.len();
    let path = fx.claude[0].join("projects/-repo/s1.jsonl");
    append(
        &path,
        &serde_json::json!({"type": "queue-operation", "operation": "enqueue", "sessionId": "s1",
            "timestamp": ts(t0 + time::Duration::seconds(20)),
            "content": "<task-notification>\n<task-id>bash1</task-id>\n<tool-use-id>toolu_Bash</tool-use-id>\n<status>completed</status>\n</task-notification>"})
        .to_string(),
    );
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.state == AgentState::Done));
    assert_eq!(agent(&list, "s1").unwrap().background_commands, 0);
}

#[test]
fn quiet_old_command_counts_only_while_output_changes() {
    let (_r, repo) = canon_dir();
    let (_o, out) = canon_dir();
    let writing = out.join("w.output");
    let silent = out.join("s.output");
    fs::write(&writing, "still going").unwrap();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::minutes(40);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(
            claude,
            "-repo",
            "w",
            &command_turn("w", &repo, t0, "bw", &writing),
        );
        write_transcript(
            claude,
            "-repo",
            "s",
            &command_turn("s", &repo, t0, "bs", &silent),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx
        .wait_list(|l| has(l, "w", |a| a.state == AgentState::Working) && agent(l, "s").is_some());
    let s = agent(&list, "s").unwrap();
    assert_eq!(s.state, AgentState::Done, "{list:#?}");
    assert_eq!(agent(&list, "w").unwrap().background_commands, 1);
}

#[test]
fn pre_tool_use_question_survives_permission_notification() {
    // Claude Code writes the AskUserQuestion call to the transcript only once
    // it resolves: the transcript ends at the prompt.
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(60);
    let fx = Fx::start(clock, |claude, _| {
        write_transcript(claude, "-repo", "s1", &[user_line("s1", &repo, t0, "Ask")]);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, "s1", |a| a.state == AgentState::Working));

    let start = fx.sink.len();
    drop_hook(
        &fx.events,
        "1-1800000000",
        serde_json::json!({
            "session_id": "s1", "cwd": repo, "hook_event_name": "PreToolUse",
            "tool_name": "AskUserQuestion", "tool_input": question_input()
        }),
    );
    fx.wait_list_after(start, |l| {
        has(l, "s1", |a| a.state == AgentState::AsksQuestion)
    });

    let file = drop_hook(
        &fx.events,
        "2-1800000005",
        serde_json::json!({
            "session_id": "s1", "cwd": repo, "hook_event_name": "Notification",
            "notification_type": "permission_prompt",
            "message": "Claude needs your permission"
        }),
    );
    poll("drop file deleted", || !file.exists());
    // Force a fresh list: hiding changes nothing but the hidden flag.
    let start = fx.sink.len();
    fx.svc.hide("s1");
    let list = fx.wait_list_after(start, |l| has(l, "s1", |a| a.hidden));
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.state, AgentState::AsksQuestion);
    assert_eq!(
        a.wait,
        Some(AgentWait::Question {
            question: "Which one?".into(),
            options: vec!["A".into(), "B".into()],
        })
    );
}

#[test]
fn agent_info_carries_session_info() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start(clock, |claude, _| {
        let mut user: serde_json::Value =
            serde_json::from_str(&user_line("s1", &repo, t0, "Plan it")).unwrap();
        user["permissionMode"] = serde_json::json!("plan");
        let reply = serde_json::json!({
            "type": "assistant", "isSidechain": false, "sessionId": "s1",
            "cwd": &repo, "timestamp": ts(t0 + time::Duration::seconds(1)),
            "message": {"id": "msg_1", "role": "assistant", "model": "claude-sonnet-5-5",
                "stop_reason": "end_turn",
                "usage": {"input_tokens": 1, "cache_creation_input_tokens": 0,
                    "cache_read_input_tokens": 999, "output_tokens": 1},
                "content": [{"type": "text", "text": "ok"}]}
        });
        std::fs::write(
            claude.join("settings.json"),
            r#"{"modelSettings": {"sonnet": {"autoCompactWindow": 300000}}}"#,
        )
        .unwrap();
        write_transcript(
            claude,
            "-tmp-repo",
            "s1",
            &[user.to_string(), reply.to_string()],
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| has(l, "s1", |a| a.model.is_some()));
    let a = agent(&list, "s1").unwrap();
    assert_eq!(a.model.as_deref(), Some("claude-sonnet-5-5"));
    assert_eq!(a.permission_mode.as_deref(), Some("plan"));
    assert_eq!(a.context_tokens, Some(1000));
    assert_eq!(a.context_window, Some(1_000_000));
    assert_eq!(a.auto_compact_at, Some(300_000));
}

#[test]
fn set_codex_dirs_round_trips() {
    let fx = Fx::start(FakeClock::new(OffsetDateTime::now_utc()), |_, _| {});
    let (_t, codex) = canon_dir();
    assert!(fx.svc.codex_dirs().is_empty());
    fx.svc.set_codex_dirs(vec![codex.clone()]);
    assert_eq!(fx.svc.codex_dirs(), vec![codex.clone()]);
    assert_eq!(fx.svc.tool_of(&codex), Some(AgentTool::Codex));
    assert_eq!(fx.svc.tool_of(&fx.claude[0]), Some(AgentTool::Claude));
    assert_eq!(fx.svc.tool_of(Path::new("/nowhere")), None);
    assert_eq!(fx.svc.claude_dirs(), vec![fx.claude[0].clone()]);
}

// Codex sessions (spec 2026-12-09).

const CODEX_ID: &str = "00000000-0000-4000-8000-000000000001";

/// A Codex rollout fixture with `/w/repo` replaced by `repo` and fresh
/// timestamps: `t0` for the first line, 100 ms more for each next one.
fn codex_lines(name: &str, repo: &Path, t0: OffsetDateTime) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/agents/codex")
        .join(format!("{name}.jsonl"));
    let text = fs::read_to_string(path).unwrap();
    let text = text.replace("/w/repo", &repo.to_string_lossy());
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, l)| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            v["timestamp"] = ts(t0 + time::Duration::milliseconds(100 * i as i64)).into();
            v.to_string()
        })
        .collect()
}

/// Writes `sessions/2026/12/09/rollout-…-<id>.jsonl` under the Codex `home`.
fn write_rollout(home: &Path, id: &str, lines: &[String]) -> PathBuf {
    let folder = home.join("sessions/2026/12/09");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("rollout-2026-12-09T10-00-00-{id}.jsonl"));
    let mut text = lines.join("\n");
    text.push('\n');
    fs::write(&path, text).unwrap();
    path
}

fn codex_task_started(at: OffsetDateTime, turn: &str) -> String {
    serde_json::json!({"timestamp": ts(at), "type": "event_msg",
        "payload": {"type": "task_started", "turn_id": turn}})
    .to_string()
}

#[test]
fn codex_session_listed_in_repo() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    let a = agent(&list, CODEX_ID).unwrap();
    assert_eq!(a.tool, AgentTool::Codex);
    assert_eq!(a.home_dir, fx.codex[0]);
    assert_eq!(a.repo_id, RepoId(1));
    assert_eq!(a.state, AgentState::Done);
    assert_eq!(a.title, "fix the build");
    assert_eq!(a.auto_compact_at, None);
    let detail = fx.svc.detail(CODEX_ID).unwrap();
    assert_eq!(detail.prompt.as_deref(), Some("fix the build"));
}

#[test]
fn codex_appended_turn_goes_working() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let mut path = PathBuf::new();
    let fx = Fx::start_codex(clock.clone(), |home, _| {
        path = write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, CODEX_ID, |a| a.state == AgentState::Done));
    append(
        &path,
        &codex_task_started(clock_now(&clock) - time::Duration::seconds(1), "turn-2"),
    );
    fx.wait_list(|l| has(l, CODEX_ID, |a| a.state == AgentState::Working));
}

#[test]
fn codex_guardian_not_listed() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
        write_rollout(
            home,
            "00000000-0000-4000-8000-000000000003",
            &codex_lines("guardian", &repo, t0),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    assert_eq!(list.agents.len(), 1, "{:?}", list.agents);
}

#[test]
fn title_from_index_updates() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
        fs::write(
            home.join("session_index.jsonl"),
            "{\"id\":\"someone-else\",\"thread_name\":\"Other\"}\nnot json\n",
        )
        .unwrap();
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, CODEX_ID, |a| a.title == "fix the build"));
    let index = fx.codex[0].join("session_index.jsonl");
    append(
        &index,
        &serde_json::json!({"id": CODEX_ID, "thread_name": "Old name",
            "updated_at": "2026-12-09T10:00:00Z"})
        .to_string(),
    );
    append(
        &index,
        &serde_json::json!({"id": CODEX_ID, "thread_name": "Build fix",
            "updated_at": "2026-12-09T10:00:01Z"})
        .to_string(),
    );
    fx.wait_list(|l| has(l, CODEX_ID, |a| a.title == "Build fix"));
}

#[test]
fn codex_title_from_index_at_startup() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
        fs::write(
            home.join("session_index.jsonl"),
            format!("{{\"id\":\"{CODEX_ID}\",\"thread_name\":\"Named\"}}\n"),
        )
        .unwrap();
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, CODEX_ID, |a| a.title == "Named"));
}

#[test]
fn missing_codex_home_is_quiet() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let fx = Fx::start_codex(clock.clone(), |_, _| {});
    let home = fx.codex[0].clone();
    assert!(!home.exists());
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|_| true);
    assert!(list.agents.is_empty());

    // The service keeps working: a Claude session still shows.
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    write_transcript(
        &fx.claude[0],
        "-repo",
        "s1",
        &[user_line("s1", &repo, t0, "Go")],
    );
    poll("claude session", || {
        fx.clock.advance(time::Duration::seconds(2));
        thread::sleep(Duration::from_millis(30));
        agent(&fx.svc.list(), "s1").is_some()
    });

    // A Codex home created later is picked up after a tick.
    write_rollout(&home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
    poll("codex session of the late home", || {
        fx.clock.advance(time::Duration::seconds(2));
        thread::sleep(Duration::from_millis(30));
        agent(&fx.svc.list(), CODEX_ID).is_some()
    });
}

#[test]
fn codex_and_claude_same_id_are_two_sessions() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
    });
    write_transcript(
        &fx.claude[0],
        "-repo",
        CODEX_ID,
        &[user_line(CODEX_ID, &repo, t0, "Claude prompt")],
    );
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| {
        agent_in(l, CODEX_ID, &fx.claude[0]).is_some()
            && agent_in(l, CODEX_ID, &fx.codex[0]).is_some()
    });
    let claude = agent_in(&list, CODEX_ID, &fx.claude[0]).unwrap();
    let codex = agent_in(&list, CODEX_ID, &fx.codex[0]).unwrap();
    assert_eq!(claude.tool, AgentTool::Claude);
    assert_eq!(claude.title, "Claude prompt");
    assert_eq!(codex.tool, AgentTool::Codex);
    assert_eq!(codex.title, "fix the build");
    assert_eq!(list.agents.len(), 2);
}

// Codex subagents under their parent.

const CODEX_CHILD_ID: &str = "00000000-0000-4000-8000-000000000002";

/// Child rollout lines, without the final `task_complete` when `working`.
fn child_lines(repo: &Path, t0: OffsetDateTime, working: bool) -> Vec<String> {
    let mut lines = codex_lines("child_spawn", repo, t0);
    if working {
        lines.pop();
    }
    lines
}

#[test]
fn codex_child_shown_under_parent() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
        write_rollout(home, CODEX_CHILD_ID, &child_lines(&repo, t0, false));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    assert_eq!(list.agents.len(), 1, "{:?}", list.agents);
    let detail = fx.svc.detail(CODEX_ID).unwrap();
    assert_eq!(detail.subagents.len(), 1, "{:?}", detail.subagents);
    assert_eq!(detail.subagents[0].description.as_deref(), Some("Ada"));
    assert_eq!(detail.subagents[0].agent_id, CODEX_CHILD_ID);
}

#[test]
fn codex_child_running_counts() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
        write_rollout(home, CODEX_CHILD_ID, &child_lines(&repo, t0, true));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| has(l, CODEX_ID, |a| a.background_agents == 1));
    assert_eq!(list.agents.len(), 1, "{:?}", list.agents);
    let a = agent(&list, CODEX_ID).unwrap();
    assert!(a.subagents_changed_at.is_some());
    let detail = fx.svc.detail(CODEX_ID).unwrap();
    assert_eq!(
        detail.subagents[0].state,
        ramuri_core::agents::SubagentState::Running
    );
}

#[test]
fn codex_old_parent_opened_for_recent_child() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        let parent = write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
        let old = SystemTime::now() - Duration::from_secs(48 * 3600);
        fs::File::options()
            .write(true)
            .open(parent)
            .unwrap()
            .set_modified(old)
            .unwrap();
        write_rollout(home, CODEX_CHILD_ID, &child_lines(&repo, t0, false));
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    assert_eq!(list.agents.len(), 1, "{:?}", list.agents);
}

#[test]
fn codex_orphan_child_hidden() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = Fx::start_codex(clock, |home, _| {
        write_rollout(home, CODEX_CHILD_ID, &child_lines(&repo, t0, false));
        write_rollout(
            home,
            "00000000-0000-4000-8000-000000000009",
            &codex_lines("paginated_done", &repo, t0),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, "00000000-0000-4000-8000-000000000009").is_some());
    assert_eq!(list.agents.len(), 1, "{:?}", list.agents);
    assert!(agent(&list, CODEX_CHILD_ID).is_none());
}

// Codex hook events, open and closed.

/// One Claude dir and `homes` Codex homes `<temp>/.codex` with the given
/// process table; `setup` writes into the Codex homes before the start.
fn start_codex_homes(
    clock: Arc<FakeClock>,
    homes: usize,
    procs: Arc<FakeProcs>,
    setup: impl FnOnce(&[PathBuf]),
) -> Fx {
    let (claude_temp, claude) = canon_dir();
    let (data_temp, data) = canon_dir();
    let events = data.join("agent-events");
    fs::create_dir_all(&events).unwrap();
    let mut temps = vec![claude_temp, data_temp];
    let mut codex = Vec::new();
    for _ in 0..homes {
        let (t, base) = canon_dir();
        temps.push(t);
        codex.push(base.join(".codex"));
    }
    setup(&codex);
    Fx::start_full(
        clock,
        vec![claude],
        codex,
        temps,
        events,
        1,
        true,
        procs,
        |_, _| {},
    )
}

/// Writes a Codex hook drop file `<pid>-<pid+1>-<epoch>.json` into the drop
/// folder of Codex home `home` (a dot temp file, then a rename).
fn drop_codex_hook(fx: &Fx, home: usize, pid: u32, json: serde_json::Value) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1_800_000_000);
    let dir = codex_events_dir(&fx.events, &fx.codex[home]);
    fs::create_dir_all(&dir).unwrap();
    let name = format!("{pid}-{}-{}", pid + 1, SEQ.fetch_add(1, Ordering::Relaxed));
    let tmp = dir.join(format!(".{name}.tmp"));
    fs::write(&tmp, json.to_string()).unwrap();
    let path = dir.join(format!("{name}.json"));
    fs::rename(&tmp, &path).unwrap();
    path
}

fn codex_hook(event: &str, repo: &Path) -> serde_json::Value {
    serde_json::json!({"session_id": CODEX_ID, "transcript_path": null, "cwd": repo,
        "hook_event_name": event, "model": "gpt-5", "turn_id": "u1"})
}

#[test]
fn codex_permission_hook_needs_permission() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = start_codex_homes(clock, 1, Arc::default(), |homes| {
        write_rollout(
            &homes[0],
            CODEX_ID,
            &codex_lines("paginated_done", &repo, t0),
        );
    });
    fx.svc
        .set_hooks_installed_dirs([fx.codex[0].clone()].into_iter().collect());
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, CODEX_ID, |a| a.state == AgentState::Done));
    let start = fx.sink.len();
    let mut json = codex_hook("PermissionRequest", &repo);
    json["tool_name"] = "Bash".into();
    json["tool_input"] = serde_json::json!({"command": "rm -rf build"});
    let file = drop_codex_hook(&fx, 0, 4242, json);
    let list = fx.wait_list_after(start, |l| {
        has(l, CODEX_ID, |a| a.state == AgentState::NeedsPermission)
    });
    let a = agent(&list, CODEX_ID).unwrap();
    assert_eq!(a.tool, AgentTool::Codex);
    assert!(a.hooks_active);
    assert_eq!(
        a.wait,
        Some(AgentWait::Permission {
            tool: "Bash".into(),
            input: "rm -rf build".into(),
        })
    );
    poll("codex drop file deleted", || !file.exists());
}

#[test]
fn codex_hook_goes_to_its_home() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = start_codex_homes(clock, 2, Arc::default(), |homes| {
        for home in homes {
            write_rollout(home, CODEX_ID, &codex_lines("paginated_done", &repo, t0));
        }
    });
    fx.svc
        .set_hooks_installed_dirs(fx.codex.iter().cloned().collect());
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| {
        agent_in(l, CODEX_ID, &fx.codex[0]).is_some_and(|a| a.state == AgentState::Done)
            && agent_in(l, CODEX_ID, &fx.codex[1]).is_some_and(|a| a.state == AgentState::Done)
    });
    let start = fx.sink.len();
    drop_codex_hook(&fx, 1, 4242, codex_hook("UserPromptSubmit", &repo));
    let list = fx.wait_list_after(start, |l| {
        agent_in(l, CODEX_ID, &fx.codex[1]).is_some_and(|a| a.state == AgentState::Working)
    });
    let a = agent_in(&list, CODEX_ID, &fx.codex[0]).unwrap();
    assert_eq!(a.state, AgentState::Done, "{list:#?}");
    assert!(!a.hooks_active, "{list:#?}");
    assert!(
        agent_in(&list, CODEX_ID, &fx.codex[1])
            .unwrap()
            .hooks_active
    );
    assert_eq!(list.agents.len(), 2);
}

#[test]
fn codex_hook_of_unwatched_home_ignored() {
    let (_r, repo) = canon_dir();
    let (_o, other) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let fx = start_codex_homes(clock, 1, Arc::default(), |homes| {
        write_rollout(
            &homes[0],
            CODEX_ID,
            &codex_lines("paginated_done", &repo, t0),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| has(l, CODEX_ID, |a| a.state == AgentState::Done));
    // A fresh file of an unwatched home is kept (unread) until it is old.
    let dir = codex_events_dir(&fx.events, &other.join(".codex"));
    fs::create_dir_all(&dir).unwrap();
    let fresh = dir.join("7-8-1.json");
    fs::write(&fresh, codex_hook("UserPromptSubmit", &repo).to_string()).unwrap();
    let stale = dir.join("7-8-2.json");
    fs::write(&stale, codex_hook("UserPromptSubmit", &repo).to_string()).unwrap();
    set_mtime(&stale, Duration::from_secs(2 * 3600));
    // A Claude drop file next to the `codex` folder still routes as before.
    let claude_file = drop_hook(&fx.events, "1-2", serde_json::json!({"session_id": "x"}));
    poll("claude drop file read", || !claude_file.exists());
    poll("stale codex file deleted", || !stale.exists());
    assert!(fresh.exists());
    ticks(&fx, 2);
    let list = fx.svc.list();
    assert_eq!(list.agents.len(), 1, "{list:#?}");
    assert_eq!(agent(&list, CODEX_ID).unwrap().state, AgentState::Done);
}

#[test]
fn codex_session_start_sets_open() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let procs = Arc::new(FakeProcs::default());
    procs.set_alive(4242, true);
    let fx = start_codex_homes(clock, 1, procs, |homes| {
        write_rollout(
            &homes[0],
            CODEX_ID,
            &codex_lines("paginated_done", &repo, t0),
        );
    });
    fx.svc
        .set_hooks_installed_dirs([fx.codex[0].clone()].into_iter().collect());
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    assert!(!agent(&list, CODEX_ID).unwrap().open);
    let start = fx.sink.len();
    drop_codex_hook(&fx, 0, 4242, codex_hook("SessionStart", &repo));
    fx.wait_list_after(start, |l| has(l, CODEX_ID, |a| a.open && !a.closed));
    let start = fx.sink.len();
    fx.procs.set_alive(4242, false);
    ticks(&fx, 3);
    fx.wait_list_after(start, |l| has(l, CODEX_ID, |a| !a.open));
}

#[test]
fn codex_session_start_of_reused_pid_not_open() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let procs = Arc::new(FakeProcs::default());
    // A process that started long after the hook ran is not the session's.
    procs.0.lock().unwrap().insert(
        4242,
        ProcInfo {
            ppid: 1,
            sid: 1,
            start_secs: Some(i64::MAX / 2),
            tty: None,
            path: None,
        },
    );
    let fx = start_codex_homes(clock, 1, procs, |homes| {
        write_rollout(
            &homes[0],
            CODEX_ID,
            &codex_lines("paginated_done", &repo, t0),
        );
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    let file = drop_codex_hook(&fx, 0, 4242, codex_hook("SessionStart", &repo));
    poll("codex drop file deleted", || !file.exists());
    ticks(&fx, 2);
    assert!(!agent(&fx.svc.list(), CODEX_ID).unwrap().open);
}

#[test]
fn codex_session_end_closes() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let procs = Arc::new(FakeProcs::default());
    procs.set_alive(4242, true);
    let fx = start_codex_homes(clock, 1, procs, |homes| {
        write_rollout(
            &homes[0],
            CODEX_ID,
            &codex_lines("paginated_done", &repo, t0),
        );
    });
    fx.svc
        .set_hooks_installed_dirs([fx.codex[0].clone()].into_iter().collect());
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    let start = fx.sink.len();
    drop_codex_hook(&fx, 0, 4242, codex_hook("SessionStart", &repo));
    fx.wait_list_after(start, |l| has(l, CODEX_ID, |a| a.open));
    let start = fx.sink.len();
    drop_codex_hook(&fx, 0, 4242, codex_hook("SessionEnd", &repo));
    let list = fx.wait_list_after(start, |l| has(l, CODEX_ID, |a| a.closed && !a.open));
    assert_eq!(agent(&list, CODEX_ID).unwrap().state, AgentState::Done);
}

#[test]
fn resume_command_codex_default() {
    use ramuri_core::agents::{resume_command_for, AgentTool};
    let d = Path::new("/h/.codex");
    assert_eq!(
        resume_command_for(AgentTool::Codex, "abc", d, d),
        "codex resume abc"
    );
}

#[test]
fn resume_command_codex_other_home() {
    use ramuri_core::agents::{resume_command_for, AgentTool};
    assert_eq!(
        resume_command_for(
            AgentTool::Codex,
            "abc",
            Path::new("/x/.codex"),
            Path::new("/h/.codex")
        ),
        "CODEX_HOME=/x/.codex codex resume abc"
    );
}

#[test]
fn resume_command_for_claude_delegates() {
    use ramuri_core::agents::{resume_command_for, AgentTool};
    let d = Path::new("/h/.claude");
    assert_eq!(
        resume_command_for(AgentTool::Claude, "s-1", Path::new("/h/my claude"), d),
        "CLAUDE_CONFIG_DIR='/h/my claude' claude --resume s-1"
    );
}

#[test]
fn codex_rollout_over_read_limit_still_listed() {
    let (_r, repo) = canon_dir();
    let clock = now_clock();
    let t0 = clock_now(&clock) - time::Duration::seconds(10);
    let lines = codex_lines("paginated_done", &repo, t0);
    // Head: `session_meta` and the turn start; filler past the full-read
    // limit; tail: the rest of the turn without `task_complete`.
    let pad = serde_json::json!({"type": "world_state",
        "payload": {"pad": "x".repeat(64 * 1024)}})
    .to_string();
    let filler = (ramuri_core::agents::FULL_READ_LIMIT / pad.len() as u64 + 8) as usize;
    let mut all: Vec<String> = lines[..9].to_vec();
    all.extend(std::iter::repeat_n(pad, filler));
    all.extend_from_slice(&lines[9..12]);
    let fx = Fx::start_codex(clock, |home, _| {
        let path = write_rollout(home, CODEX_ID, &all);
        assert!(fs::metadata(path).unwrap().len() > ramuri_core::agents::FULL_READ_LIMIT);
    });
    fx.svc.set_repos(vec![(RepoId(1), repo.clone())]);
    let list = fx.wait_list(|l| agent(l, CODEX_ID).is_some());
    let a = agent(&list, CODEX_ID).unwrap();
    assert_eq!(a.tool, AgentTool::Codex);
    assert_eq!(a.repo_id, RepoId(1));
    assert_eq!(a.cwd, repo);
    assert_eq!(a.state, AgentState::Working);
}
