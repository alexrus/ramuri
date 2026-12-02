//! The `Terminals` service through `Core`: lifecycle, events, activity.
//!
//! Every test runs real shells (`/bin/sh` unless noted) in temp repos and
//! checks that no process of a closed terminal's session survives.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ramuri_core::runtime::CoreEvent;
use ramuri_core::{
    ActivityReason, Core, CoreOptions, ProcEnv, RepoActivity, RepoId, SnapshotStatus,
    TerminalCommand, TerminalError, TerminalId, TerminalInfo, TerminalList, Terminals,
    TerminalsConfig,
};
use support::sink::RecordingSink;
use support::TestRepo;
use tokio::runtime::Runtime;

const WAIT: Duration = Duration::from_secs(10);
const ZSH: &str = "/bin/zsh";

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

fn sh_config() -> TerminalsConfig {
    TerminalsConfig {
        shell: Some(PathBuf::from("/bin/sh")),
        poll_interval: Duration::from_millis(100),
        close_grace: Duration::from_millis(500),
        integration: false,
        ..TerminalsConfig::default()
    }
}

/// The test process's `PATH`, `/bin/sh` and the first `git` on it (no
/// login shell resolution).
fn proc_env() -> ProcEnv {
    let path = std::env::var_os("PATH").expect("PATH set");
    let git = std::env::split_paths(&path)
        .map(|d| d.join("git"))
        .find(|p| p.is_file())
        .expect("git on PATH");
    ProcEnv {
        path,
        shell: PathBuf::from("/bin/sh"),
        git,
    }
}

struct Fixture {
    core: Core,
    sink: Arc<RecordingSink>,
    _data_dir: tempfile::TempDir,
    _home: tempfile::TempDir,
}

/// Must run inside `rt.enter()`. Shells get an empty temp `HOME`: the
/// real user's dotfiles are never read.
fn start(config: TerminalsConfig) -> Fixture {
    let data_dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let options = CoreOptions {
        terminals_config: Some(TerminalsConfig {
            home: Some(home.path().to_path_buf()),
            ..config
        }),
        env: Some(proc_env()),
        ..CoreOptions::default()
    };
    let core = Core::start_with(data_dir.path().to_path_buf(), sink.clone(), None, options)
        .expect("core starts");
    Fixture {
        core,
        sink,
        _data_dir: data_dir,
        _home: home,
    }
}

fn repo() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("initial");
    repo
}

fn add(f: &Fixture, root: &Path) -> RepoId {
    let result = f.core.add_repos(&[root.to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    let id = result.added[0].id;
    f.sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );
    id
}

fn lists(sink: &RecordingSink) -> Vec<TerminalList> {
    sink.events()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::TerminalsChanged(l) => Some(l),
            _ => None,
        })
        .collect()
}

/// Waits for a `TerminalsChanged` whose list satisfies `pred`.
fn wait_list(sink: &RecordingSink, pred: impl Fn(&TerminalList) -> bool) -> TerminalList {
    match sink.wait_for(
        |e| matches!(e, CoreEvent::TerminalsChanged(l) if pred(l)),
        WAIT,
    ) {
        CoreEvent::TerminalsChanged(l) => l,
        _ => unreachable!(),
    }
}

fn find(list: &TerminalList, id: TerminalId) -> Option<&TerminalInfo> {
    list.terminals.iter().find(|t| t.id == id)
}

/// Waits for a list in which terminal `id` satisfies `pred`.
fn wait_term(
    sink: &RecordingSink,
    id: TerminalId,
    pred: impl Fn(&TerminalInfo) -> bool,
) -> TerminalInfo {
    let list = wait_list(sink, |l| find(l, id).is_some_and(&pred));
    find(&list, id).unwrap().clone()
}

fn buffer_text(f: &Fixture, id: TerminalId) -> String {
    String::from_utf8_lossy(&f.core.get_terminal_buffer(id).unwrap().bytes).into_owned()
}

/// Polls the terminal's buffer until it contains `needle`.
fn wait_output(f: &Fixture, id: TerminalId, needle: &str) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let text = buffer_text(f, id);
        if text.contains(needle) {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {needle:?}; output: {text:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// The shell's pid, which is also its session id (`echo` of `$$`). The
/// typed line is echoed as `P''ID=$$.`, so only the output reads `PID=<n>.`.
fn shell_pid(f: &Fixture, id: TerminalId) -> i32 {
    f.core.write_terminal(id, b"echo P''ID=$$.\n").unwrap();
    let deadline = Instant::now() + WAIT;
    loop {
        let text = buffer_text(f, id);
        if let Some(pid) = parse_pid(&text) {
            return pid;
        }
        assert!(Instant::now() < deadline, "no pid line in {text:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn parse_pid(text: &str) -> Option<i32> {
    text.match_indices("PID=").find_map(|(i, _)| {
        let rest = &text[i + 4..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let complete = rest[digits.len()..].starts_with('.');
        (!digits.is_empty() && complete)
            .then(|| digits.parse().ok())
            .flatten()
    })
}

/// Every pid whose session id is `sid`.
fn session_pids(sid: i32) -> Vec<i32> {
    // SAFETY: a null buffer asks for the number of pids.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return Vec::new();
    }
    let mut pids = vec![0 as libc::pid_t; count as usize + 64];
    let bytes = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: `pids` is valid for `bytes` bytes.
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(n.max(0) as usize);
    pids.into_iter()
        .filter(|&pid| pid > 0 && unsafe { libc::getsid(pid) } == sid)
        .collect()
}

fn wait_session_gone(sid: i32, within: Duration) {
    let deadline = Instant::now() + within;
    loop {
        let left = session_pids(sid);
        if left.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "session {sid} still has {left:?} after {within:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn shutdown(rt: &Runtime, f: Fixture) {
    rt.block_on(f.core.shutdown());
}

#[test]
fn open_emits_and_lists_in_creation_order() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());

    let a = f.core.open_terminal(id).unwrap();
    let b = f.core.open_terminal(id).unwrap();
    assert_ne!(a, b);
    let list = wait_list(&f.sink, |l| l.terminals.len() == 2);
    let ids: Vec<TerminalId> = list.terminals.iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![a, b]);
    assert!(list.terminals.iter().all(|t| t.repo_id == id));
    assert_eq!(list.terminals[0].shell_name, "sh");
    // No later change (no command runs): the last event is the list.
    assert_eq!(lists(&f.sink).last().unwrap(), &f.core.list_terminals());
    assert_eq!(
        f.core
            .list_terminals()
            .terminals
            .iter()
            .map(|t| t.id)
            .collect::<Vec<_>>(),
        vec![a, b]
    );
    shutdown(&rt, f);
}

#[test]
fn list_last_id_counts_closed_terminals() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());

    let a = f.core.open_terminal(id).unwrap();
    let b = f.core.open_terminal(id).unwrap();
    f.core.close_terminal(a).unwrap();
    f.core.close_terminal(b).unwrap();
    let list = wait_list(&f.sink, |l| l.terminals.is_empty() && l.rev > 0);
    assert_eq!(list.last_id, 2);
    assert_eq!(f.core.list_terminals().last_id, 2);
    shutdown(&rt, f);
}

#[test]
fn rev_strictly_increases() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());

    let a = f.core.open_terminal(id).unwrap();
    let b = f.core.open_terminal(id).unwrap();
    let c = f.core.open_terminal(id).unwrap();
    f.core.close_terminal(a).unwrap();
    f.core.close_terminal(b).unwrap();
    wait_list(&f.sink, |l| {
        l.terminals.len() == 1 && l.terminals[0].id == c
    });
    let revs: Vec<u64> = lists(&f.sink).iter().map(|l| l.rev).collect();
    assert!(revs.len() >= 5, "{revs:?}");
    assert!(revs.windows(2).all(|w| w[1] > w[0]), "{revs:?}");
    assert_eq!(f.core.list_terminals().rev, *revs.last().unwrap());
    shutdown(&rt, f);
}

#[test]
fn open_refused_while_deactivated_allowed_after_activate() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());

    f.core.deactivate_repo(id).unwrap();
    assert_eq!(
        f.core.open_terminal(id),
        Err(TerminalError::RepoDeactivated)
    );
    assert!(lists(&f.sink).iter().all(|l| l.terminals.is_empty()));

    f.core.activate_repo(id).unwrap();
    f.core.open_terminal(id).expect("open after activate");
    shutdown(&rt, f);
}

#[test]
fn open_refused_on_child_entry_of_deactivated_parent() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let main = repo();
    let siblings = tempfile::tempdir().unwrap();
    let wt = siblings.path().canonicalize().unwrap().join("wt");
    main.git(&["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "feat"]);
    let parent = add(&f, main.path());
    let deadline = Instant::now() + WAIT;
    let child = loop {
        if let Some(c) = f
            .core
            .list_repos()
            .iter()
            .find(|r| r.parent == Some(parent))
        {
            break c.id;
        }
        assert!(Instant::now() < deadline, "no child entry");
        thread::sleep(Duration::from_millis(50));
    };

    f.core.deactivate_repo(parent).unwrap();
    assert_eq!(
        f.core.open_terminal(child),
        Err(TerminalError::RepoDeactivated)
    );
    assert_eq!(
        f.core.open_terminal(parent),
        Err(TerminalError::RepoDeactivated)
    );
    shutdown(&rt, f);
}

#[test]
fn open_on_missing_repo_errors() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let gone = repo();
    let id = add(&f, gone.path());
    let root = gone.path().to_path_buf();
    // A scan may be writing into `.git` meanwhile: retry until gone.
    let deadline = Instant::now() + WAIT;
    while root.exists() {
        let _ = std::fs::remove_dir_all(&root);
        assert!(Instant::now() < deadline, "could not delete {root:?}");
    }

    assert_eq!(
        f.core.open_terminal(id),
        Err(TerminalError::RepoMissing(root))
    );
    assert_eq!(
        f.core.open_terminal(RepoId(999)),
        Err(TerminalError::UnknownRepo(RepoId(999)))
    );
    assert!(lists(&f.sink).is_empty());
    shutdown(&rt, f);
}

#[test]
fn close_terminals_closes_all_without_asking() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());

    let idle = f.core.open_terminal(id).unwrap();
    let busy = f.core.open_terminal(id).unwrap();
    let idle_sid = shell_pid(&f, idle);
    let busy_sid = shell_pid(&f, busy);
    f.core.write_terminal(busy, b"sleep 100\n").unwrap();
    wait_term(&f.sink, busy, |t| t.running);

    let start_len = f.sink.len();
    f.core.close_terminals(id);
    // Gone at once: the call itself emitted the empty list.
    assert!(f.core.list_terminals().terminals.is_empty());
    assert!(f.sink.events()[start_len..]
        .iter()
        .any(|e| matches!(e, CoreEvent::TerminalsChanged(l) if l.terminals.is_empty())));
    wait_session_gone(idle_sid, Duration::from_secs(1));
    wait_session_gone(busy_sid, Duration::from_secs(1));
    shutdown(&rt, f);
}

fn has_terminal_reason(a: &RepoActivity) -> bool {
    matches!(a, RepoActivity::Active { reasons, .. } if reasons.contains(&ActivityReason::Terminal))
}

#[test]
fn running_flag_adds_terminal_reason() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());

    let t = f.core.open_terminal(id).unwrap();
    f.core.write_terminal(t, b"sleep 1\n").unwrap();
    let info = wait_term(&f.sink, t, |i| i.running);
    assert!(info.foreground.unwrap().label.starts_with("sleep 1"));
    f.sink.wait_for(
        |e| matches!(e, CoreEvent::RepoActivity(a) if a.repo_id == id && has_terminal_reason(&a.activity)),
        WAIT,
    );
    let entry = f
        .core
        .get_activity()
        .into_iter()
        .find(|e| e.repo_id == id)
        .unwrap();
    assert!(
        matches!(&entry.activity, RepoActivity::Active { reasons, until: None }
            if reasons.contains(&ActivityReason::Terminal)),
        "{entry:?}"
    );

    wait_term(&f.sink, t, |i| !i.running && i.foreground.is_none());
    let deadline = Instant::now() + WAIT;
    while f.core.activity(id).is_some_and(|a| has_terminal_reason(&a)) {
        assert!(Instant::now() < deadline, "Terminal reason stays");
        thread::sleep(Duration::from_millis(20));
    }
    shutdown(&rt, f);
}

#[test]
fn short_command_does_not_touch_activity() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());
    let t = f.core.open_terminal(id).unwrap();
    shell_pid(&f, t);

    let start_len = f.sink.len();
    f.core
        .write_terminal(t, b"/usr/bin/true; echo DO''NE\n")
        .unwrap();
    wait_output(&f, t, "DONE");
    // A few more polls: a late `running` would show up in them.
    thread::sleep(Duration::from_millis(400));
    let events = f.sink.events();
    let later = &events[start_len..];
    assert!(
        !later.iter().any(
            |e| matches!(e, CoreEvent::TerminalsChanged(l) if l.terminals.iter().any(|t| t.running))
        ),
        "{later:#?}"
    );
    assert!(
        !later
            .iter()
            .any(|e| matches!(e, CoreEvent::RepoActivity(a) if a.repo_id == id)),
        "{later:#?}"
    );
    shutdown(&rt, f);
}

#[test]
fn exit_zero_removes_terminal() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());
    let t = f.core.open_terminal(id).unwrap();
    let sid = shell_pid(&f, t);

    f.core.write_terminal(t, b"exit 0\n").unwrap();
    wait_list(&f.sink, |l| l.terminals.is_empty());
    assert!(f.core.list_terminals().terminals.is_empty());
    assert_eq!(
        f.core.get_terminal_buffer(t),
        Err(TerminalError::UnknownTerminal(t))
    );
    wait_session_gone(sid, Duration::from_secs(1));
    shutdown(&rt, f);
}

#[test]
fn nonzero_exit_leaves_dead_terminal_not_running() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());
    let t = f.core.open_terminal(id).unwrap();

    f.core.write_terminal(t, b"exit 3\n").unwrap();
    let info = wait_term(&f.sink, t, |i| i.dead.is_some());
    assert_eq!(info.dead, Some(3));
    assert!(!info.running);
    assert!(f.core.running_processes().is_empty());
    let text = wait_output(&f, t, "Process exited with 3]\r\n");
    assert!(text.ends_with("Process exited with 3]\r\n"), "{text:?}");

    // A dead terminal closes like any other.
    f.core.close_terminal(t).unwrap();
    assert!(f.core.list_terminals().terminals.is_empty());
    shutdown(&rt, f);
}

fn zsh_config() -> Option<TerminalsConfig> {
    if !Path::new(ZSH).is_file() {
        println!("skipped: {ZSH} is not installed");
        return None;
    }
    Some(TerminalsConfig {
        shell: Some(PathBuf::from(ZSH)),
        integration: true,
        ..sh_config()
    })
}

/// Runs `sleep 1; false` until it ended and its end mark was read.
fn run_failing_command(f: &Fixture, t: TerminalId) {
    f.core.write_terminal(t, b"sleep 1; false\n").unwrap();
    wait_term(&f.sink, t, |i| i.running);
    wait_term(&f.sink, t, |i| !i.running && i.foreground.is_none());
    // The end mark comes before the next command's output.
    f.core.write_terminal(t, b"echo AF''TER\n").unwrap();
    wait_output(f, t, "AFTER");
}

#[test]
fn marker_set_when_not_shown_and_cleared_by_seen() {
    let Some(config) = zsh_config() else { return };
    let rt = runtime();
    let _g = rt.enter();
    let f = start(config);
    let r = repo();
    let id = add(&f, r.path());
    let t = f.core.open_terminal(id).unwrap();
    f.core.set_shown_terminal(None).unwrap();

    run_failing_command(&f, t);
    let info = wait_term(&f.sink, t, |i| i.exit_marker.is_some());
    assert_eq!(info.exit_marker.unwrap().code, 1);

    f.core.mark_terminal_seen(t).unwrap();
    let info = find(&f.core.list_terminals(), t).unwrap().clone();
    assert_eq!(info.exit_marker, None);
    shutdown(&rt, f);
}

#[test]
fn no_marker_when_shown() {
    let Some(config) = zsh_config() else { return };
    let rt = runtime();
    let _g = rt.enter();
    let f = start(config);
    let r = repo();
    let id = add(&f, r.path());
    let t = f.core.open_terminal(id).unwrap();
    f.core.set_shown_terminal(Some(t)).unwrap();

    run_failing_command(&f, t);
    let info = find(&f.core.list_terminals(), t).unwrap().clone();
    assert_eq!(info.exit_marker, None);
    assert!(lists(&f.sink)
        .iter()
        .all(|l| l.terminals.iter().all(|i| i.exit_marker.is_none())));
    shutdown(&rt, f);
}

#[test]
fn remove_repo_closes_terminals() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());
    let t = f.core.open_terminal(id).unwrap();
    let sid = shell_pid(&f, t);
    f.core.write_terminal(t, b"sleep 100\n").unwrap();
    wait_term(&f.sink, t, |i| i.running);

    f.core.remove_repo(id).unwrap();
    assert!(f.core.list_terminals().terminals.is_empty());
    wait_session_gone(sid, Duration::from_secs(1));
    shutdown(&rt, f);
}

#[test]
fn shutdown_closes_all() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r = repo();
    let id = add(&f, r.path());
    let a = f.core.open_terminal(id).unwrap();
    let b = f.core.open_terminal(id).unwrap();
    let sid_a = shell_pid(&f, a);
    let sid_b = shell_pid(&f, b);
    f.core.write_terminal(a, b"sleep 100\n").unwrap();
    wait_term(&f.sink, a, |i| i.running);

    let started = Instant::now();
    rt.block_on(f.core.shutdown());
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(session_pids(sid_a).is_empty(), "{:?}", session_pids(sid_a));
    assert!(session_pids(sid_b).is_empty(), "{:?}", session_pids(sid_b));
    let start_len = f.sink.len();
    assert_eq!(f.core.open_terminal(id), Err(TerminalError::Unavailable));
    assert!(
        !f.sink.events()[start_len..]
            .iter()
            .any(|e| matches!(e, CoreEvent::TerminalsChanged(_))),
        "open after shutdown emitted"
    );
}

#[test]
fn running_processes_grouped_by_repo() {
    let rt = runtime();
    let _g = rt.enter();
    let f = start(sh_config());
    let r1 = repo();
    let r2 = repo();
    let id1 = add(&f, r1.path());
    let id2 = add(&f, r2.path());

    // Repo 2's terminal is created first: the order is by repo.
    let t2 = f.core.open_terminal(id2).unwrap();
    let t1 = f.core.open_terminal(id1).unwrap();
    let _idle = f.core.open_terminal(id1).unwrap();
    f.core.write_terminal(t1, b"sleep 100\n").unwrap();
    f.core.write_terminal(t2, b"sleep 99\n").unwrap();
    wait_list(&f.sink, |l| {
        find(l, t1).is_some_and(|i| i.running) && find(l, t2).is_some_and(|i| i.running)
    });

    let procs = f.core.running_processes();
    assert_eq!(procs.len(), 2, "{procs:?}");
    assert_eq!((procs[0].repo_id, procs[0].terminal_id), (id1, t1));
    assert_eq!((procs[1].repo_id, procs[1].terminal_id), (id2, t2));
    assert!(procs[0].label.starts_with("sleep 100"), "{procs:?}");
    assert!(procs[1].label.starts_with("sleep 99"), "{procs:?}");
    shutdown(&rt, f);
}

#[test]
fn methods_without_service_are_unavailable() {
    let rt = runtime();
    let _g = rt.enter();
    let data_dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let options = CoreOptions {
        env: Some(proc_env()),
        ..CoreOptions::default()
    };
    let core = Core::start_with(data_dir.path().to_path_buf(), sink, None, options).unwrap();
    assert_eq!(
        core.open_terminal(RepoId(1)),
        Err(TerminalError::Unavailable)
    );
    assert!(core.running_processes().is_empty());
    rt.block_on(core.shutdown());
}

#[test]
fn expiry_keeps_terminal_with_foreground() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let sink = Arc::new(RecordingSink::new());
    // Polls 2 s apart: a command seen by one poll stays un-debounced long
    // enough to act on it.
    let config = TerminalsConfig {
        poll_interval: Duration::from_secs(2),
        home: Some(home.path().to_path_buf()),
        ..sh_config()
    };
    let terminals = Terminals::new(config, proc_env(), dir.path(), sink.clone());
    let repo_id = RepoId(1);
    let busy = terminals.open(repo_id, &root).unwrap();
    let idle = terminals.open(repo_id, &root).unwrap();
    terminals.write(busy, b"sleep 100\n").unwrap();
    let info = wait_term(&sink, busy, |i| i.foreground.is_some());
    assert!(!info.running, "{info:?}");

    terminals.close_idle_terminals(repo_id);
    let ids: Vec<TerminalId> = terminals.list().terminals.iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![busy]);
    assert_ne!(busy, idle);
    terminals.shutdown();
}

#[test]
fn open_with_command_runs_it_and_labels_row() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let config = TerminalsConfig {
        home: Some(home.path().to_path_buf()),
        ..sh_config()
    };
    let terminals = Terminals::new(config, proc_env(), dir.path(), sink.clone());
    let cmd = TerminalCommand {
        label: "api shell".into(),
        command: "echo hi; exit 3".into(),
    };
    let t = terminals.open_with(RepoId(1), &root, Some(cmd)).unwrap();

    let info = wait_term(&sink, t, |i| i.dead.is_some());
    assert_eq!(info.shell_name, "api shell");
    assert_eq!(info.dead, Some(3));
    let text = String::from_utf8_lossy(&terminals.buffer(t).unwrap().bytes).into_owned();
    assert!(text.contains("hi"), "{text:?}");
    terminals.shutdown();
}

#[test]
fn command_terminal_counts_as_running_while_alive() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let config = TerminalsConfig {
        home: Some(home.path().to_path_buf()),
        ..sh_config()
    };
    let terminals = Terminals::new(config, proc_env(), dir.path(), sink.clone());
    let repo_id = RepoId(1);
    let cmd = TerminalCommand {
        label: "api shell".into(),
        command: "sleep 5".into(),
    };
    let t = terminals.open_with(repo_id, &root, Some(cmd)).unwrap();

    let info = wait_term(&sink, t, |i| i.running);
    assert_eq!(info.shell_name, "api shell");
    assert!(terminals.running(repo_id));
    let procs = terminals.running_processes();
    assert_eq!(procs.len(), 1, "{procs:?}");
    assert_eq!(procs[0].terminal_id, t);
    assert_eq!(procs[0].label, "api shell");
    // Polls see no group in front (`sh -c` execs the command): still running.
    thread::sleep(Duration::from_millis(300));
    assert!(terminals.running(repo_id));

    terminals.close_idle_terminals(repo_id);
    let ids: Vec<TerminalId> = terminals.list().terminals.iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![t]);
    terminals.shutdown();
}

#[test]
fn command_terminal_exit_zero_closes() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let config = TerminalsConfig {
        home: Some(home.path().to_path_buf()),
        ..sh_config()
    };
    let terminals = Terminals::new(config, proc_env(), dir.path(), sink.clone());
    let cmd = TerminalCommand {
        label: "api shell".into(),
        command: "sleep 0.3; exit 0".into(),
    };
    let t = terminals.open_with(RepoId(1), &root, Some(cmd)).unwrap();
    wait_list(&sink, |l| find(l, t).is_some());
    wait_list(&sink, |l| find(l, t).is_none());
    assert!(terminals.list().terminals.is_empty());
    assert!(!terminals.running(RepoId(1)));
    terminals.shutdown();
}
