//! Process environment: the login-shell `PATH` and the `git` binary every child process uses.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MARKER: &str = "__BK__";
const SHELL_TIMEOUT: Duration = Duration::from_secs(5);
const FALLBACK_SHELL: &str = "/bin/zsh";

/// Resolved environment for spawning child processes.
#[derive(Clone, Debug)]
pub struct ProcEnv {
    /// `PATH` from the user's login shell (or the process `PATH` as fallback).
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
    let path = login_shell_path(&shell)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let git = find_on_path(&path, "git").ok_or(EnvError::GitNotFound)?;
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
}

/// Run `$SHELL -l -c` printing `PATH` between markers; `None` on any failure or timeout.
fn login_shell_path(shell: &Path) -> Option<OsString> {
    let script = format!("printf \"{MARKER}%s{MARKER}\" \"$PATH\"");
    let mut child = Command::new(shell)
        .args(["-l", "-c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let deadline = Instant::now() + SHELL_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }

    let mut stdout = String::new();
    child.stdout.take()?.read_to_string(&mut stdout).ok()?;
    parse_env_output(&stdout)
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
}
