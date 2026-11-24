//! Real PTY: foreground group label and shell cwd.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use branchkite_core::terminals::{fg, shell_env, PtyProcess, SpawnSpec};

const TIMEOUT: Duration = Duration::from_secs(5);
const PROMPT: &str = "fg-test$ ";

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
    let deadline = Instant::now() + TIMEOUT;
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

/// The shell ran a command and printed its next prompt. Output read so
/// far is dropped so an earlier `READY2` cannot match.
fn wait_ready(proc: &PtyProcess, rx: &Receiver<Vec<u8>>, out: &mut Vec<u8>) {
    out.clear();
    proc.write(b"echo READY$((1+1))\n").unwrap();
    read_until(rx, out, &format!("READY2\r\n{PROMPT}"));
}

/// Polls the PTY's foreground group like the service does, until a
/// non-shell group's label satisfies `want`; returns that label.
fn poll_label(proc: &PtyProcess, want: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + TIMEOUT;
    let mut last = None;
    loop {
        if let Some(pgid) = proc.foreground_pgid() {
            if pgid != proc.shell_pid() {
                let label = fg::label(pgid);
                if want(&label) {
                    return label;
                }
                last = Some(label);
            }
        }
        assert!(
            Instant::now() < deadline,
            "no foreground label matched; last: {last:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Interrupts the foreground command, exits the shell and reaps it.
fn finish(proc: &PtyProcess, rx: &Receiver<Vec<u8>>, out: &mut Vec<u8>) {
    proc.write(b"\x03").unwrap();
    wait_ready(proc, rx, out);
    proc.write(b"exit 0\n").unwrap();
    assert_eq!(proc.wait().code, Some(0));
}

#[test]
fn detects_sleep_label() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let rx = pump(reader);
    let mut out = Vec::new();
    wait_ready(&proc, &rx, &mut out);
    proc.write(b"sleep 5\n").unwrap();
    assert_eq!(poll_label(&proc, |l| l.starts_with("sleep")), "sleep 5");
    finish(&proc, &rx, &mut out);
}

#[test]
fn label_is_full_command_line() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let rx = pump(reader);
    let mut out = Vec::new();
    wait_ready(&proc, &rx, &mut out);
    // A shell comment never reaches argv, so the long tail is a real
    // argument; `; :` keeps `sh -c` from exec-ing `sleep` directly.
    let tail = "x".repeat(60);
    proc.write(format!("/bin/sh -c 'sleep 5; :' {tail}\n").as_bytes())
        .unwrap();
    let label = poll_label(&proc, |l| l.starts_with("sh -c"));
    assert_eq!(label, format!("sh -c sleep 5; : {tail}"));
    assert!(label.len() > 40, "{label:?}");
    finish(&proc, &rx, &mut out);
}

#[test]
fn cwd_follows_cd() {
    let tmp = tempfile::tempdir().unwrap();
    let (proc, reader) = PtyProcess::spawn(spec(tmp.path())).unwrap();
    let rx = pump(reader);
    let mut out = Vec::new();
    wait_ready(&proc, &rx, &mut out);
    assert_eq!(
        fg::cwd(proc.shell_pid()).map(|p| p.canonicalize().unwrap()),
        Some(tmp.path().canonicalize().unwrap())
    );
    proc.write(b"cd /tmp\n").unwrap();
    wait_ready(&proc, &rx, &mut out);
    let cwd = fg::cwd(proc.shell_pid()).expect("cwd readable");
    assert_eq!(cwd.canonicalize().unwrap(), Path::new("/private/tmp"));
    proc.write(b"exit 0\n").unwrap();
    assert_eq!(proc.wait().code, Some(0));
}

#[test]
fn inspection_of_missing_pid_fails_soft() {
    // Pid far above kern.maxproc: never exists.
    let pid = 9_999_999;
    assert_eq!(fg::command_line(pid), None);
    assert_eq!(fg::proc_name(pid), None);
    assert_eq!(fg::cwd(pid), None);
    assert_eq!(fg::label(pid), "?");
}

#[test]
fn own_process_inspected() {
    let me = std::process::id() as i32;
    let name = fg::proc_name(me).expect("own name");
    assert!(!name.is_empty());
    let line = fg::command_line(me).expect("own command line");
    // argv[0] is the basename of the test binary path.
    assert!(line.starts_with("terminals_fg"), "{line:?}");
    assert_eq!(
        fg::cwd(me).map(|p| p.canonicalize().unwrap()),
        Some(std::env::current_dir().unwrap().canonicalize().unwrap())
    );
}
