//! Bringing the app that hosts a live session to the front. The action is
//! built by a pure function; [`run_focus`] is a thin shell over
//! `/usr/bin/open` and `/usr/bin/osascript` (no shell involved).

use std::path::{Path, PathBuf};
use std::process::Command;

use super::HostPlace;

/// What to run to show a session's host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FocusAction {
    /// `open <url>`.
    OpenUrl(String),
    /// `osascript -e <script>`; when it fails, `open -a <fallback_app>`.
    Osascript {
        script: String,
        fallback_app: &'static str,
    },
    /// `open -a <app> [path]`.
    OpenApp {
        app: &'static str,
        path: Option<PathBuf>,
    },
}

/// The action that shows `place`, or `None` when nothing safe can be done.
pub fn focus_action(place: &HostPlace, repo_root: &Path) -> Option<FocusAction> {
    match place {
        HostPlace::ClaudeDesktop { local_id } => Some(FocusAction::OpenUrl(format!(
            "claude://code/continue?session={local_id}"
        ))),
        HostPlace::TerminalApp { tty } => Some(FocusAction::Osascript {
            script: terminal_script(tty),
            fallback_app: "Terminal",
        }),
        HostPlace::VsCode => Some(FocusAction::OpenApp {
            app: "Visual Studio Code",
            path: Some(repo_root.to_path_buf()),
        }),
        HostPlace::CodexDesktop => Some(FocusAction::OpenApp {
            app: "Codex",
            path: None,
        }),
        HostPlace::Other => None,
    }
}

/// AppleScript selecting the Terminal.app tab on `tty` (restoring its window
/// from the Dock when minimized); errors when none. The window is pinned by
/// id because un-minimizing can reorder `windows`, leaving `w` (a positional
/// reference) pointing at another window.
fn terminal_script(tty: &str) -> String {
    let tty = tty.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "tell application \"Terminal\"\n\
         repeat with w in windows\n\
         repeat with t in tabs of w\n\
         if tty of t is \"{tty}\" then\n\
         set tw to window id (id of w)\n\
         set selected tab of tw to t\n\
         set miniaturized of tw to false\n\
         set index of tw to 1\n\
         activate\n\
         return\n\
         end if\n\
         end repeat\n\
         end repeat\n\
         error \"no tab\"\n\
         end tell"
    )
}

/// Runs `action`. A failing script falls back to just opening the app.
pub fn run_focus(action: &FocusAction) -> Result<(), String> {
    match action {
        FocusAction::OpenUrl(url) => run("/usr/bin/open", &[url.as_str()]),
        FocusAction::Osascript {
            script,
            fallback_app,
        } => run("/usr/bin/osascript", &["-e", script.as_str()])
            .or_else(|_| run("/usr/bin/open", &["-a", fallback_app])),
        FocusAction::OpenApp { app, path } => {
            let mut cmd = Command::new("/usr/bin/open");
            cmd.arg("-a").arg(app);
            if let Some(p) = path {
                cmd.arg(p);
            }
            finish("/usr/bin/open", cmd.output())
        }
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    finish(program, Command::new(program).args(args).output())
}

fn finish(program: &str, out: std::io::Result<std::process::Output>) -> Result<(), String> {
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(failure_message(
            program,
            &o.status.to_string(),
            &String::from_utf8_lossy(&o.stderr),
        )),
        Err(e) => Err(e.to_string()),
    }
}

/// Trimmed stderr, or a generic "<program> failed (<status>)" when it is empty.
fn failure_message(program: &str, status: &str, stderr: &str) -> String {
    let stderr = stderr.trim();
    if stderr.is_empty() {
        format!("{program} failed ({status})")
    } else {
        stderr.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{failure_message, focus_action, FocusAction};
    use crate::agents::HostPlace;
    use std::path::Path;

    #[test]
    fn focus_codex_desktop_opens_app() {
        assert_eq!(
            focus_action(&HostPlace::CodexDesktop, Path::new("/w")),
            Some(FocusAction::OpenApp {
                app: "Codex",
                path: None
            })
        );
    }

    #[test]
    fn empty_stderr_gets_generic_message() {
        assert_eq!(
            failure_message("/usr/bin/open", "exit status: 1", "  \n"),
            "/usr/bin/open failed (exit status: 1)"
        );
        assert_eq!(failure_message("x", "s", " boom\n"), "boom");
    }
}
