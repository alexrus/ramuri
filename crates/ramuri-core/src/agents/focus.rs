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
        HostPlace::Other => None,
    }
}

/// AppleScript selecting the Terminal.app tab on `tty`; errors when none.
fn terminal_script(tty: &str) -> String {
    let tty = tty.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "tell application \"Terminal\"\n\
         repeat with w in windows\n\
         repeat with t in tabs of w\n\
         if tty of t is \"{tty}\" then\n\
         set selected tab of w to t\n\
         set index of w to 1\n\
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
            finish(cmd.output())
        }
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    finish(Command::new(program).args(args).output())
}

fn finish(out: std::io::Result<std::process::Output>) -> Result<(), String> {
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()),
        Err(e) => Err(e.to_string()),
    }
}
