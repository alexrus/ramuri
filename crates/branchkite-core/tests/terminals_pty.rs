//! Real PTY: spawn, cwd, resize, close sequence, exit status.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use branchkite_core::terminals::{close_session, shell_env, PtyProcess, ShellExit, SpawnSpec};

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const PROMPT: &str = "pty-test$ ";

fn spec(cwd: &Path) -> SpawnSpec {
    let shell = PathBuf::from("/bin/sh");
    let path = std::env::var_os("PATH").unwrap_or_else(|| OsString::from("/usr/bin:/bin"));
    let mut env = shell_env(std::env::vars_os().collect(), &path, &shell);
    env.retain(|(k, _)| k != "PS1");
    env.push(("PS1".into(), PROMPT.into()));
    SpawnSpec {
        env,
        shell,
        args: Vec::new(),
        cwd: cwd.to_path_buf(),
        cols: 80,
        rows: 24,
    }
}

/// Pumps the PTY output into a channel so reads can time out.
fn pump(mut reader: Box<dyn Read + Send>) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    rx
}

/// Reads until the accumulated output contains `needle`; panics after 5 s.
fn read_until(rx: &Receiver<Vec<u8>>, out: &mut Vec<u8>, needle: &str) {
    let deadline = Instant::now() + READ_TIMEOUT;
    while !String::from_utf8_lossy(out).contains(needle) {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(chunk) => out.extend_from_slice(&chunk),
            Err(_) => panic!(
                "timed out waiting for {needle:?}; output: {:?}",
                String::from_utf8_lossy(out)
            ),
        }
    }
}

/// The shell ran a command and printed its next prompt, so it reads input
/// and readline has finished preparing the terminal (its `set_winsize`
/// would otherwise revert a resize racing with it).
fn wait_ready(proc: &PtyProcess, rx: &Receiver<Vec<u8>>, out: &mut Vec<u8>) {
    proc.write(b"echo READY$((1+1))\n").unwrap();
    read_until(rx, out, &format!("READY2\r\n{PROMPT}"));
}

/// The reaped shell pid is gone (no zombie left behind).
fn assert_reaped(pid: i32) {
    let ps = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&ps.stdout);
    assert!(stat.trim().is_empty(), "pid {pid} still exists: {stat:?}");
}

fn session_pids(sid: i32) -> Vec<i32> {
    let ps = std::process::Command::new("ps")
        .args(["-A", "-o", "pid="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&ps.stdout)
        .split_whitespace()
        .filter_map(|p| p.parse::<i32>().ok())
        .filter(|&p| unsafe { libc::getsid(p) } == sid)
        .collect()
}

/// Waits (up to 5 s) until the session holds at least `n` processes.
fn wait_for_session_size(sid: i32, n: usize) {
    let deadline = Instant::now() + READ_TIMEOUT;
    while session_pids(sid).len() < n {
        assert!(
            Instant::now() < deadline,
            "session {sid} has {:?}, want {n} processes",
            session_pids(sid)
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn starts_in_repo_root_with_spaces() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp
        .path()
        .canonicalize()
        .unwrap()
        .join("My Repos/proiect-ăîș");
    std::fs::create_dir_all(&root).unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(&root)).unwrap();
    let rx = pump(reader);
    let mut out = Vec::new();
    proc.write(b"pwd\n").unwrap();
    read_until(&rx, &mut out, root.to_str().unwrap());
    proc.write(b"exit 0\n").unwrap();
    assert_eq!(proc.wait().code, Some(0));
    assert_reaped(proc.shell_pid());
}

#[test]
fn resize_delivers_sigwinch() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let rx = pump(reader);
    let mut out = Vec::new();
    wait_ready(&proc, &rx, &mut out);
    proc.resize(100, 30).unwrap();
    proc.write(b"stty size\n").unwrap();
    read_until(&rx, &mut out, "30 100");
    proc.write(b"exit 0\n").unwrap();
    assert_eq!(proc.wait().code, Some(0));
    assert_reaped(proc.shell_pid());
}

#[test]
fn close_kills_hup_ignoring_child() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let proc = Arc::new(proc);
    let rx = pump(reader);
    let mut out = Vec::new();
    // The waiter thread blocks in wait() while the test keeps writing.
    let waiter = {
        let proc = Arc::clone(&proc);
        thread::spawn(move || proc.wait())
    };
    wait_ready(&proc, &rx, &mut out);
    proc.write(b"trap '' HUP; sleep 100 & sleep 100\n").unwrap();
    let shell_pid = proc.shell_pid();
    wait_for_session_size(shell_pid, 3);

    let started = Instant::now();
    close_session(shell_pid, proc.foreground_pgid(), Duration::from_secs(3));
    let deadline = started + Duration::from_millis(3500);
    while !session_pids(shell_pid).is_empty() {
        assert!(
            Instant::now() < deadline,
            "session {shell_pid} still alive: {:?}",
            session_pids(shell_pid)
        );
        thread::sleep(Duration::from_millis(50));
    }
    let exit = waiter.join().unwrap();
    assert_eq!(exit.signal, Some(libc::SIGKILL));
    assert_reaped(shell_pid);
}

#[test]
fn close_returns_early_when_hup_honored() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let proc = Arc::new(proc);
    let rx = pump(reader);
    let mut out = Vec::new();
    let waiter = {
        let proc = Arc::clone(&proc);
        thread::spawn(move || proc.wait())
    };
    wait_ready(&proc, &rx, &mut out);
    proc.write(b"sleep 100\n").unwrap();
    let shell_pid = proc.shell_pid();
    wait_for_session_size(shell_pid, 2);

    let started = Instant::now();
    close_session(shell_pid, proc.foreground_pgid(), Duration::from_secs(3));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(1), "close took {took:?}");
    assert!(
        session_pids(shell_pid).is_empty(),
        "session {shell_pid} still alive: {:?}",
        session_pids(shell_pid)
    );
    waiter.join().unwrap();
    assert_reaped(shell_pid);
}

#[test]
fn shell_exit_zero_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let rx = pump(reader);
    let mut out = Vec::new();
    wait_ready(&proc, &rx, &mut out);
    proc.write(b"exit 0\n").unwrap();
    assert_eq!(
        proc.wait(),
        ShellExit {
            code: Some(0),
            signal: None
        }
    );
    assert_reaped(proc.shell_pid());
}

#[test]
fn shell_killed_by_signal_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let rx = pump(reader);
    let mut out = Vec::new();
    wait_ready(&proc, &rx, &mut out);
    proc.write(b"kill -9 $$\n").unwrap();
    let exit = proc.wait();
    assert_eq!(exit.signal, Some(9));
    assert_eq!(exit.code, None);
    assert_eq!(exit.display_code(), 137);
    assert_reaped(proc.shell_pid());
}

#[test]
fn spawn_fails_on_missing_cwd() {
    let tmp = tempfile::tempdir().unwrap();
    let err = PtyProcess::spawn(spec(&tmp.path().join("gone")))
        .err()
        .unwrap();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}
