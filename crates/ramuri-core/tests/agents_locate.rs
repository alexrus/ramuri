use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ramuri_core::agents::locate::{
    live_session_ids, locate, locate_codex, read_session_procs, ProcInfo, ProcTable,
};
use ramuri_core::agents::HostPlace;

struct FakeProcs(HashMap<u32, ProcInfo>);

impl ProcTable for FakeProcs {
    fn info(&self, pid: u32) -> Option<ProcInfo> {
        self.0.get(&pid).cloned()
    }
}

/// [`FakeProcs`] that also lists its pids and knows their working folders.
struct FakeProcsCwd(HashMap<u32, ProcInfo>, HashMap<u32, PathBuf>);

impl ProcTable for FakeProcsCwd {
    fn info(&self, pid: u32) -> Option<ProcInfo> {
        self.0.get(&pid).cloned()
    }
    fn pids(&self) -> Vec<u32> {
        self.0.keys().copied().collect()
    }
    fn cwd(&self, pid: u32) -> Option<PathBuf> {
        self.1.get(&pid).cloned()
    }
}

fn pi(ppid: u32, path: Option<&str>) -> ProcInfo {
    ProcInfo {
        ppid,
        sid: 7,
        start_secs: Some(900),
        tty: Some("/dev/ttys004".into()),
        path: path.map(PathBuf::from),
    }
}

fn anc(ppid: u32, path: Option<&str>) -> ProcInfo {
    ProcInfo {
        sid: 99,
        ..pi(ppid, path)
    }
}

fn setup(json: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let s = dir.path().join("sessions");
    std::fs::create_dir_all(&s).unwrap();
    std::fs::write(s.join("42.json"), json).unwrap();
    dir
}

fn cli() -> String {
    r#"{"pid":42,"sessionId":"s1","entrypoint":"cli","startedAt":1000000}"#.into()
}

fn fake(entries: Vec<(u32, ProcInfo)>) -> FakeProcs {
    FakeProcs(entries.into_iter().collect())
}

#[test]
fn reads_session_file() {
    let dir = setup(&cli());
    std::fs::write(dir.path().join("sessions/garbage.json"), "nope").unwrap();
    let v = read_session_procs(&dir.path().join("sessions"));
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].pid, 42);
    assert_eq!(v[0].session_id, "s1");
}

#[test]
fn dead_pid_gives_none() {
    let dir = setup(&cli());
    assert_eq!(locate(dir.path(), "s1", &fake(vec![])), None);
}

#[test]
fn reused_pid_is_rejected() {
    let dir = setup(&cli());
    let mut p = pi(1, None);
    p.start_secs = Some(1000 + 60);
    assert_eq!(locate(dir.path(), "s1", &fake(vec![(42, p)])), None);
}

#[test]
fn unknown_start_is_rejected() {
    let dir = setup(&cli());
    let mut p = pi(1, None);
    p.start_secs = None;
    assert_eq!(locate(dir.path(), "s1", &fake(vec![(42, p)])), None);
}

#[test]
fn live_session_ids_lists_alive() {
    let dir = setup(&cli());
    let ids = live_session_ids(dir.path(), &fake(vec![(42, pi(1, None))]));
    assert_eq!(ids.into_iter().collect::<Vec<_>>(), vec!["s1".to_string()]);
}

#[test]
fn dead_pid_is_not_live() {
    let dir = setup(&cli());
    assert!(live_session_ids(dir.path(), &fake(vec![])).is_empty());
}

#[test]
fn reused_pid_is_not_live() {
    let dir = setup(&cli());
    let p = ProcInfo {
        start_secs: Some(5000),
        ..pi(1, None)
    };
    assert!(live_session_ids(dir.path(), &fake(vec![(42, p)])).is_empty());
}

#[test]
fn missing_sessions_dir_gives_empty_set() {
    let dir = tempfile::tempdir().unwrap();
    assert!(live_session_ids(dir.path(), &fake(vec![(42, pi(1, None))])).is_empty());
}

#[test]
fn classify_desktop() {
    let dir = setup(
        r#"{"pid":42,"sessionId":"s1","entrypoint":"claude-desktop","hostSessionId":"local_ab-12","startedAt":1000000}"#,
    );
    let h = locate(dir.path(), "s1", &fake(vec![(42, pi(1, None))])).unwrap();
    assert_eq!(
        h.place,
        HostPlace::ClaudeDesktop {
            local_id: "local_ab-12".into()
        }
    );
}

#[test]
fn desktop_without_local_id_walks_chain() {
    let dir =
        setup(r#"{"pid":42,"sessionId":"s1","entrypoint":"claude-desktop","startedAt":1000000}"#);
    let t = "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal";
    let h = locate(
        dir.path(),
        "s1",
        &fake(vec![(42, pi(39, None)), (39, pi(1, Some(t)))]),
    )
    .unwrap();
    assert!(matches!(h.place, HostPlace::TerminalApp { .. }));
}

#[test]
fn classify_terminal_app() {
    let dir = setup(&cli());
    let t = "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal";
    let procs = fake(vec![
        (42, pi(41, Some("/usr/local/bin/claude"))),
        (41, anc(40, Some("/bin/zsh"))),
        (40, anc(39, Some("/usr/bin/login"))),
        (39, anc(1, Some(t))),
    ]);
    let h = locate(dir.path(), "s1", &procs).unwrap();
    assert_eq!(h.pid, 42);
    assert_eq!(h.sid, 7);
    assert_eq!(
        h.place,
        HostPlace::TerminalApp {
            tty: "/dev/ttys004".into()
        }
    );
}

#[test]
fn classify_vscode() {
    let dir = setup(&cli());
    let v = "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper.app/Contents/MacOS/Code Helper";
    let procs = fake(vec![(42, pi(41, None)), (41, pi(1, Some(v)))]);
    assert_eq!(
        locate(dir.path(), "s1", &procs).unwrap().place,
        HostPlace::VsCode
    );
}

#[test]
fn unknown_chain_is_other() {
    let dir = setup(&cli());
    let procs = fake(vec![(42, pi(41, None)), (41, pi(1, Some("/bin/zsh")))]);
    assert_eq!(
        locate(dir.path(), "s1", &procs).unwrap().place,
        HostPlace::Other
    );
}

#[test]
fn cyclic_ppid_terminates() {
    let dir = setup(r#"{"pid":5,"sessionId":"s1","entrypoint":"cli","startedAt":1000000}"#);
    let procs = fake(vec![(5, pi(6, None)), (6, pi(5, None))]);
    assert_eq!(
        locate(dir.path(), "s1", &procs).unwrap().place,
        HostPlace::Other
    );
}

#[cfg(target_os = "macos")]
#[test]
fn mac_proc_table_sees_self() {
    use ramuri_core::agents::locate::MacProcTable;
    let info = MacProcTable.info(std::process::id()).expect("self visible");
    assert!(info.ppid > 0);
    assert!(info.start_secs.is_some_and(|s| s > 0));
    assert!(info.path.as_ref().is_some_and(|p| p.exists()));
    assert_eq!(MacProcTable.info(u32::MAX - 1), None);
}

/// Terminal.app puts a root-owned `login` between itself and the shell; the
/// chain walk must still see processes of other users.
#[cfg(target_os = "macos")]
#[test]
fn mac_proc_table_sees_root_process() {
    use ramuri_core::agents::locate::MacProcTable;
    let info = MacProcTable.info(1).expect("launchd visible");
    assert_eq!(info.ppid, 0);
}

mod focus {
    use std::path::Path;

    use ramuri_core::agents::focus::{focus_action, FocusAction};
    use ramuri_core::agents::HostPlace;

    #[test]
    fn focus_action_desktop() {
        let place = HostPlace::ClaudeDesktop {
            local_id: "local_ab-12".into(),
        };
        assert_eq!(
            focus_action(&place, Path::new("/repo")),
            Some(FocusAction::OpenUrl(
                "claude://code/continue?session=local_ab-12".into()
            ))
        );
    }

    #[test]
    fn focus_action_terminal_contains_tty() {
        let place = HostPlace::TerminalApp {
            tty: "/dev/ttys004".into(),
        };
        match focus_action(&place, Path::new("/repo")) {
            Some(FocusAction::Osascript {
                script,
                fallback_app,
            }) => {
                assert!(script.contains("\"/dev/ttys004\""), "{script}");
                assert!(script.contains("activate"), "{script}");
                assert_eq!(fallback_app, "Terminal");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn focus_action_terminal_escapes_tty() {
        let place = HostPlace::TerminalApp {
            tty: "a\"b\\c".into(),
        };
        match focus_action(&place, Path::new("/repo")) {
            Some(FocusAction::Osascript { script, .. }) => {
                assert!(script.contains(r#""a\"b\\c""#), "{script}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn focus_action_terminal_unminimizes_before_raising() {
        let place = HostPlace::TerminalApp {
            tty: "/dev/ttys004".into(),
        };
        match focus_action(&place, Path::new("/repo")) {
            Some(FocusAction::Osascript { script, .. }) => {
                // The window is pinned by id first: un-minimizing can reorder
                // `windows`, so a positional `w` could point elsewhere after.
                let pin = script.find("set tw to window id (id of w)").expect(&script);
                let unmin = script
                    .find("set miniaturized of tw to false")
                    .expect(&script);
                let raise = script.find("set index of tw to 1").expect(&script);
                assert!(pin < unmin && unmin < raise, "{script}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn focus_action_vscode_uses_repo_root() {
        assert_eq!(
            focus_action(&HostPlace::VsCode, Path::new("/repo")),
            Some(FocusAction::OpenApp {
                app: "Visual Studio Code",
                path: Some("/repo".into())
            })
        );
    }

    #[test]
    fn focus_action_other_is_none() {
        assert_eq!(focus_action(&HostPlace::Other, Path::new("/repo")), None);
    }
}

#[test]
fn two_sessions_same_dir_each_get_own_host() {
    let dir = setup(&cli());
    std::fs::write(
        dir.path().join("sessions/43.json"),
        r#"{"pid":43,"sessionId":"s2","entrypoint":"cli","startedAt":1000000}"#,
    )
    .unwrap();
    let t = "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal";
    let v = "/Applications/Visual Studio Code.app/Contents/MacOS/Electron";
    let with_sid = |sid: i32, p: ProcInfo| ProcInfo { sid, ..p };
    let procs = fake(vec![
        (42, with_sid(42, pi(41, Some("/usr/local/bin/claude")))),
        (41, anc(1, Some(t))),
        (
            43,
            ProcInfo {
                tty: Some("/dev/ttys009".into()),
                ..with_sid(43, pi(44, Some("/usr/local/bin/claude")))
            },
        ),
        (44, anc(1, Some(v))),
    ]);
    let a = locate(dir.path(), "s1", &procs).unwrap();
    assert_eq!(a.sid, 42);
    assert_eq!(
        a.place,
        HostPlace::TerminalApp {
            tty: "/dev/ttys004".into()
        }
    );
    let b = locate(dir.path(), "s2", &procs).unwrap();
    assert_eq!(b.sid, 43);
    assert_eq!(b.place, HostPlace::VsCode);
}

#[test]
fn locate_codex_desktop_by_originator() {
    let procs = fake(vec![(42, pi(1, Some("/usr/local/bin/codex")))]);
    let h = locate_codex(42, Some("codex_work_desktop"), Some("vscode"), None, &procs).unwrap();
    assert_eq!(h.pid, 42);
    assert_eq!(h.sid, 7);
    assert_eq!(h.place, HostPlace::CodexDesktop);
}

#[test]
fn locate_codex_terminal_by_chain() {
    let t = "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal";
    let procs = fake(vec![
        (42, pi(41, Some("/usr/local/bin/codex"))),
        (41, anc(39, Some("/bin/zsh"))),
        (39, anc(1, Some(t))),
    ]);
    let h = locate_codex(42, Some("codex_cli_rs"), Some("cli"), None, &procs).unwrap();
    assert_eq!(
        h.place,
        HostPlace::TerminalApp {
            tty: "/dev/ttys004".into()
        }
    );
}

#[test]
fn locate_codex_dead_pid_is_none() {
    assert_eq!(locate_codex(42, None, None, None, &fake(vec![])), None);
}

#[test]
fn locate_codex_unknown_chain_is_other() {
    let procs = fake(vec![(42, pi(1, Some("/usr/local/bin/codex")))]);
    let h = locate_codex(42, Some("codex_cli_rs"), None, None, &procs).unwrap();
    assert_eq!(h.place, HostPlace::Other);
}

const TERMINAL: &str = "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal";
const DAEMON: &str = "/h/.codex/packages/app-server-daemon/releases/0.175.0/bin/codex";
const TUI: &str = "/h/.codex/packages/standalone/current/bin/codex";

/// A `codex app-server` daemon (50, no tty, under launchd) running the hooks,
/// and Codex TUIs in Terminal.app: `(pid, tty, cwd)` each.
fn app_server(tuis: &[(u32, &str, &str)]) -> FakeProcsCwd {
    let mut procs = HashMap::from([
        (
            50,
            ProcInfo {
                tty: None,
                sid: 50,
                ..pi(49, Some(DAEMON))
            },
        ),
        (
            49,
            ProcInfo {
                tty: None,
                sid: 49,
                ..pi(1, Some(DAEMON))
            },
        ),
        (20, anc(1, Some(TERMINAL))),
    ]);
    let mut cwds = HashMap::new();
    for (pid, tty, cwd) in tuis {
        procs.insert(
            *pid,
            ProcInfo {
                tty: Some((*tty).into()),
                sid: *pid as i32 - 1,
                ..pi(pid - 1, Some(TUI))
            },
        );
        procs.insert(
            pid - 1,
            ProcInfo {
                sid: *pid as i32 - 1,
                ..anc(20, Some("/bin/zsh"))
            },
        );
        cwds.insert(*pid, PathBuf::from(cwd));
    }
    FakeProcsCwd(procs, cwds)
}

#[test]
fn locate_codex_tui_behind_app_server() {
    let procs = app_server(&[
        (61, "/dev/ttys002", "/w/repo"),
        (71, "/dev/ttys003", "/w/other"),
    ]);
    let h = locate_codex(
        50,
        Some("codex-tui"),
        Some("vscode"),
        Some(Path::new("/w/repo")),
        &procs,
    )
    .unwrap();
    assert_eq!(h.pid, 61);
    assert_eq!(h.sid, 60);
    assert_eq!(
        h.place,
        HostPlace::TerminalApp {
            tty: "/dev/ttys002".into()
        }
    );
}

#[test]
fn locate_codex_two_tuis_in_one_folder_stay_other() {
    let procs = app_server(&[
        (61, "/dev/ttys002", "/w/repo"),
        (71, "/dev/ttys003", "/w/repo"),
    ]);
    let h = locate_codex(
        50,
        Some("codex-tui"),
        Some("vscode"),
        Some(Path::new("/w/repo")),
        &procs,
    )
    .unwrap();
    assert_eq!(h.pid, 50);
    assert_eq!(h.place, HostPlace::Other);
}

#[test]
fn locate_codex_app_server_without_tui_stays_other() {
    let procs = app_server(&[]);
    let h = locate_codex(
        50,
        Some("codex-tui"),
        Some("vscode"),
        Some(Path::new("/w/repo")),
        &procs,
    )
    .unwrap();
    assert_eq!(h.pid, 50);
    assert_eq!(h.place, HostPlace::Other);
}
