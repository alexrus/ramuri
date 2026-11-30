//! Process environment: the login-shell `PATH` and the `git` binary every child process uses.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MARKER: &str = "__BK__";
const SHELL_TIMEOUT: Duration = Duration::from_secs(5);
const FALLBACK_SHELL: &str = "/bin/zsh";
const GIT_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Resolved environment for spawning child processes.
#[derive(Clone, Debug)]
pub struct ProcEnv {
    /// `PATH` from the user's login shell (interactive first, then non-interactive, then the
    /// process `PATH`), plus any missing standard install dirs.
    pub path: OsString,
    /// The login shell used to resolve `path`.
    pub shell: PathBuf,
    /// Absolute path of the `git` binary found on `path`.
    pub git: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum EnvError {
    #[error("git was not found on PATH")]
    GitNotFound,
}

/// Resolve the login-shell `PATH` and locate `git` on it.
pub fn resolve_login_env() -> Result<ProcEnv, EnvError> {
    let shell = std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(FALLBACK_SHELL));
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from);
    let path = resolve_path(
        &shell,
        home.as_deref(),
        std::env::var_os("PATH"),
        SHELL_TIMEOUT,
    );
    let git = find_on_path(&path, "git")
        .filter(|git| git_probe_ok(git, &path))
        .ok_or(EnvError::GitNotFound)?;
    Ok(ProcEnv { path, shell, git })
}

impl ProcEnv {
    /// A `git` command for read-only use: never takes optional locks, parseable output,
    /// no credential prompts, login-shell `PATH`.
    pub fn git_read(&self, cwd: &Path) -> Command {
        let mut cmd = Command::new(&self.git);
        cmd.current_dir(cwd)
            .env("PATH", &self.path)
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            // Inherited repo overrides (e.g. when run from a git hook) would redirect the read.
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .arg("--no-optional-locks");
        cmd
    }

    /// First executable regular file named `name` on the login-shell `PATH`.
    pub fn find_executable(&self, name: &str) -> Option<PathBuf> {
        find_on_path(&self.path, name)
    }
}

/// The `PATH` for child processes: the interactive login shell's (so `.zshrc` additions such
/// as `~/.local/bin` count, even when the app starts from the Dock with launchd's minimal
/// `PATH`), else the non-interactive login shell's, else `process_path`; then any
/// [standard dirs](append_standard_dirs) still missing.
fn resolve_path(
    shell: &Path,
    home: Option<&Path>,
    process_path: Option<OsString>,
    timeout: Duration,
) -> OsString {
    let path = login_shell_path(shell, true, timeout)
        .or_else(|| login_shell_path(shell, false, timeout))
        .or(process_path)
        .unwrap_or_default();
    append_standard_dirs(&path, home)
}

/// Run `$SHELL -l [-i] -c` printing `PATH` between markers; `None` on any failure or timeout.
fn login_shell_path(shell: &Path, interactive: bool, timeout: Duration) -> Option<OsString> {
    let script = format!("printf \"{MARKER}%s{MARKER}\" \"$PATH\"");
    let mut cmd = Command::new(shell);
    if interactive {
        cmd.args(["-l", "-i", "-c", &script]);
    } else {
        cmd.args(["-l", "-c", &script]);
    }
    // A new session has no controlling tty: an interactive zsh would otherwise open the
    // terminal the app was started from (`cargo tauri dev`, `cargo test`), make itself the
    // foreground process group and, killed at the marker, never hand it back.
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    read_marked_output(cmd, timeout)
}

/// Install dirs of the generator CLIs (and common tools), relative to `$HOME`.
const STANDARD_DIRS_HOME: &[&str] = &[".local/bin", ".claude/local", ".npm-global/bin"];
/// Absolute install dirs, appended after the home-relative ones.
const STANDARD_DIRS_ABS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// `path` with the standard dirs that exist and are not on it yet appended at the end, so the
/// user's own order always wins. A safety net for when the shell could not be read.
fn append_standard_dirs(path: &OsStr, home: Option<&Path>) -> OsString {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
    let candidates = home
        .into_iter()
        .flat_map(|home| STANDARD_DIRS_HOME.iter().map(move |d| home.join(d)))
        .chain(STANDARD_DIRS_ABS.iter().map(PathBuf::from));
    for candidate in candidates {
        let present = dirs
            .iter()
            .any(|d| d.components().eq(candidate.components()));
        if !present && candidate.is_dir() {
            dirs.push(candidate);
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| path.to_owned())
}

/// Spawn `cmd`, collect stdout, and parse the marked value; `None` on any failure or timeout.
/// Returns as soon as the closing marker has been read, without waiting for EOF.
fn read_marked_output(cmd: Command, timeout: Duration) -> Option<OsString> {
    let (stdout, _) = run_with_timeout(cmd, timeout, true)?;
    parse_env_output(&stdout)
}

/// Spawn `cmd` and collect stdout within `timeout`. `None` when spawning fails or stdout does
/// not close in time; the exit status is `None` when the child had to be killed after stdout
/// closed. With `stop_at_marker`, collecting ends (and the child is killed) once the closing
/// marker has been read, so a daemon holding stdout open cannot delay the result.
fn run_with_timeout(
    mut cmd: Command,
    timeout: Duration,
    stop_at_marker: bool,
) -> Option<(String, Option<ExitStatus>)> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    // Drain stdout on its own thread so neither a full pipe (shell blocked on write) nor a
    // background process holding the pipe open (no EOF) can outlive the deadline.
    let mut pipe = child.stdout.take()?;
    let (tx, rx) = mpsc::channel::<std::io::Result<Vec<u8>>>();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(Ok(chunk[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    let _ = tx.send(Err(e));
                    break;
                }
            }
        }
    });

    let deadline = Instant::now() + timeout;
    let mut bytes = Vec::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(chunk)) => {
                bytes.extend_from_slice(&chunk);
                if stop_at_marker && has_closing_marker(&bytes) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Some((String::from_utf8_lossy(&bytes).into_owned(), None));
                }
            }
            // Reader finished: EOF.
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let stdout = String::from_utf8_lossy(&bytes).into_owned();

    // Stdout closed; reap the child, killing it if it lingers past the deadline.
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    Some((stdout, status))
}

/// True once two markers have been read (the value, possibly empty, is complete).
fn has_closing_marker(bytes: &[u8]) -> bool {
    let marker = MARKER.as_bytes();
    let mut found = 0;
    let mut i = 0;
    while i + marker.len() <= bytes.len() {
        if &bytes[i..i + marker.len()] == marker {
            found += 1;
            if found == 2 {
                return true;
            }
            i += marker.len();
        } else {
            i += 1;
        }
    }
    false
}

/// Extract the text between the first pair of markers, ignoring login banners around it.
pub(crate) fn parse_env_output(stdout: &str) -> Option<OsString> {
    let start = stdout.find(MARKER)? + MARKER.len();
    let len = stdout[start..].find(MARKER)?;
    let value = &stdout[start..start + len];
    if value.is_empty() {
        None
    } else {
        Some(OsString::from(value))
    }
}

/// True when `<git> --version` exits 0 and prints `git version …`. Rejects stubs such as the
/// xcrun `/usr/bin/git` shim on a Mac without Command Line Tools.
fn git_probe_ok(git: &Path, path: &OsStr) -> bool {
    let mut cmd = Command::new(git);
    cmd.arg("--version").env("PATH", path).env("LC_ALL", "C");
    matches!(
        run_with_timeout(cmd, GIT_PROBE_TIMEOUT, false),
        Some((stdout, Some(status))) if status.success() && stdout.starts_with("git version")
    )
}

/// First executable regular file named `name` on `path`.
fn find_on_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| {
            std::fs::metadata(candidate)
                .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_env_output_ignores_banner_noise() {
        let out = "Welcome to zsh!\nlast login: today\n__BK__/opt/homebrew/bin:/usr/bin:/bin__BK__\ngoodbye\n";
        assert_eq!(
            parse_env_output(out),
            Some(OsString::from("/opt/homebrew/bin:/usr/bin:/bin"))
        );
    }

    #[test]
    fn parse_env_output_rejects_missing_or_empty() {
        assert_eq!(parse_env_output("no markers here"), None);
        assert_eq!(parse_env_output("__BK__/usr/bin"), None);
        assert_eq!(parse_env_output("__BK____BK__"), None);
    }

    #[test]
    fn find_on_path_skips_missing_and_relative_dirs() {
        let path = OsString::from("relative/dir:/definitely/missing:/usr/bin");
        assert_eq!(
            find_on_path(&path, "git"),
            Some(PathBuf::from("/usr/bin/git"))
        );
    }
    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]);
        cmd
    }

    #[test]
    fn read_marked_output_times_out_when_marker_never_closes() {
        // Shell exits at once, but a background child inherits stdout and keeps the pipe open;
        // the closing marker never arrives, so the deadline applies.
        let cmd = sh("sleep 3 & printf '__BK__/stub/bin'");
        let start = Instant::now();
        let got = read_marked_output(cmd, Duration::from_millis(300));
        let elapsed = start.elapsed();
        assert_eq!(got, None);
        assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
    }

    #[test]
    fn read_marked_output_returns_at_closing_marker_while_stdout_stays_open() {
        // A profile daemon keeps stdout open after the marked value was printed.
        let cmd = sh("printf '__BK__/stub/bin__BK__'; sleep 10");
        let start = Instant::now();
        let got = read_marked_output(cmd, Duration::from_secs(5));
        let elapsed = start.elapsed();
        assert_eq!(got, Some(OsString::from("/stub/bin")));
        assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
    }

    #[test]
    fn read_marked_output_handles_output_larger_than_pipe_buffer() {
        // ~200 KB of banner: the shell blocks on write unless stdout is drained concurrently.
        let cmd = sh(
            "i=0; while [ $i -lt 2000 ]; do printf '%0100d\\n' 0; i=$((i+1)); done; \
             printf '__BK__/stub/bin__BK__'",
        );
        // A reader that does not drain concurrently deadlocks and yields None at the
        // timeout; the generous timeout only guards against slow, loaded machines.
        let got = read_marked_output(cmd, Duration::from_secs(10));
        assert_eq!(got, Some(OsString::from("/stub/bin")));
    }

    fn fake_git(dir: &Path, script: &str) -> PathBuf {
        let git = dir.join("git");
        std::fs::write(&git, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        git
    }

    #[test]
    fn git_probe_rejects_failing_shim() {
        // Like the xcrun `/usr/bin/git` shim without Command Line Tools.
        let dir = tempfile::tempdir().unwrap();
        let git = fake_git(
            dir.path(),
            "echo 'xcrun: error: invalid active developer path' >&2; exit 1",
        );
        assert!(!git_probe_ok(&git, &OsString::from("/usr/bin:/bin")));
    }

    #[test]
    fn git_probe_rejects_unexpected_output() {
        let dir = tempfile::tempdir().unwrap();
        let git = fake_git(dir.path(), "echo 'not git'");
        assert!(!git_probe_ok(&git, &OsString::from("/usr/bin:/bin")));
    }

    #[test]
    fn git_probe_accepts_real_git() {
        let path = std::env::var_os("PATH").unwrap();
        let git = find_on_path(&path, "git").expect("git on PATH");
        assert!(git_probe_ok(&git, &path));
    }

    #[test]
    fn read_marked_output_reads_quick_shell() {
        let got = read_marked_output(sh("echo banner; printf '__BK__/a:/b__BK__'"), SHELL_TIMEOUT);
        assert_eq!(got, Some(OsString::from("/a:/b")));
    }

    /// An executable `#!/bin/sh` script standing in for the user's shell; `$*` holds the args
    /// (`-l [-i] -c <script>`), so `script` can branch on `-i`.
    fn fake_shell(dir: &Path, script: &str) -> PathBuf {
        let shell = dir.join("shell");
        std::fs::write(&shell, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        shell
    }

    fn first_dir(path: &OsStr) -> Option<PathBuf> {
        std::env::split_paths(path).next()
    }

    #[test]
    fn resolve_path_prefers_interactive() {
        let dir = tempfile::tempdir().unwrap();
        let sh = fake_shell(
            dir.path(),
            r#"case " $* " in *" -i "*) printf '__BK__/inter__BK__';; *) printf '__BK__/login__BK__';; esac"#,
        );
        let got = resolve_path(&sh, None, Some("/proc".into()), Duration::from_secs(5));
        assert_eq!(first_dir(&got), Some(PathBuf::from("/inter")));
    }

    #[test]
    fn resolve_path_falls_back_to_login_when_interactive_fails() {
        let dir = tempfile::tempdir().unwrap();
        let sh = fake_shell(
            dir.path(),
            r#"case " $* " in *" -i "*) exit 1;; *) printf '__BK__/login__BK__';; esac"#,
        );
        let got = resolve_path(&sh, None, Some("/proc".into()), Duration::from_secs(5));
        assert_eq!(first_dir(&got), Some(PathBuf::from("/login")));
    }

    #[test]
    fn resolve_path_falls_back_when_interactive_hangs() {
        let dir = tempfile::tempdir().unwrap();
        let sh = fake_shell(
            dir.path(),
            r#"case " $* " in *" -i "*) sleep 10;; *) printf '__BK__/login__BK__';; esac"#,
        );
        let start = Instant::now();
        let got = resolve_path(&sh, None, Some("/proc".into()), Duration::from_millis(300));
        assert_eq!(first_dir(&got), Some(PathBuf::from("/login")));
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "took {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn resolve_path_falls_back_to_process_path() {
        let dir = tempfile::tempdir().unwrap();
        let sh = fake_shell(dir.path(), "exit 1");
        let got = resolve_path(&sh, None, Some("/proc".into()), Duration::from_secs(5));
        assert_eq!(first_dir(&got), Some(PathBuf::from("/proc")));
    }

    #[test]
    fn append_standard_dirs_adds_existing_missing_dirs_at_end() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".local/bin")).unwrap();
        // .claude/local and .npm-global/bin do not exist: skipped.
        let got = append_standard_dirs(OsStr::new("/a:/b"), Some(home.path()));
        let dirs: Vec<PathBuf> = std::env::split_paths(&got).collect();
        assert_eq!(
            &dirs[..3],
            &[
                PathBuf::from("/a"),
                PathBuf::from("/b"),
                home.path().join(".local/bin")
            ]
        );
        assert!(!dirs.contains(&home.path().join(".claude/local")));
        assert!(!dirs.contains(&home.path().join(".npm-global/bin")));
    }

    #[test]
    fn append_standard_dirs_skips_present_with_trailing_slash() {
        let home = tempfile::tempdir().unwrap();
        let local = home.path().join(".local/bin");
        std::fs::create_dir_all(&local).unwrap();
        let present = format!("{}/", local.display());
        let got = append_standard_dirs(OsStr::new(&present), Some(home.path()));
        let n = std::env::split_paths(&got)
            .filter(|p| p.components().eq(local.components()))
            .count();
        assert_eq!(n, 1);
    }

    #[test]
    fn append_standard_dirs_without_home() {
        let got = append_standard_dirs(OsStr::new("/a"), None);
        assert_eq!(first_dir(&got), Some(PathBuf::from("/a")));
        assert!(std::env::split_paths(&got).all(|p| !p.ends_with(".local/bin")));
    }

    #[test]
    fn login_shell_runs_in_own_session() {
        // An interactive zsh with a controlling tty takes over the terminal's foreground
        // group; in its own session (pgid == pid) it has no controlling tty to take.
        let dir = tempfile::tempdir().unwrap();
        let sh = fake_shell(
            dir.path(),
            r#"printf '__BK__%s:%s__BK__' "$$" "$(ps -o pgid= -p $$ | tr -d ' ')""#,
        );
        let got = login_shell_path(&sh, true, Duration::from_secs(5)).expect("marked output");
        let got = got.to_str().unwrap();
        let (pid, pgid) = got.split_once(':').unwrap();
        assert_eq!(pid, pgid, "shell shares the parent's process group: {got}");
    }

    #[test]
    fn parse_env_output_ignores_escape_sequences() {
        let out =
            "\x1b]7;file://host/x\x07\x1b[?2004h__BK__/opt/homebrew/bin:/usr/bin__BK__\x1b[?2004l";
        assert_eq!(
            parse_env_output(out),
            Some(OsString::from("/opt/homebrew/bin:/usr/bin"))
        );
    }
}
