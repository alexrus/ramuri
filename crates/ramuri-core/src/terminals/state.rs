//! Per-terminal foreground / exit-marker state machine (pure, no clock).

use std::path::{Path, PathBuf};

use super::osc133::ShellMark;
use crate::providers::{ExitMarker, Foreground};

/// One event fed to [`TerminalState::apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// Result of one foreground poll: `fg` is `(pgid, label)` of the
    /// foreground group, `None` when the shell itself is in front.
    Poll {
        fg: Option<(i32, String)>,
        cwd: Option<PathBuf>,
    },
    /// An OSC 133 mark read from the output stream.
    Mark(ShellMark),
    /// Whether the terminal is shown to the user right now.
    Shown(bool),
    /// The user looked at the terminal.
    Seen,
    /// The shell ended with this display code.
    ShellExited(i32),
}

/// The command currently tracked, as last seen by the poll.
#[derive(Clone, Debug)]
struct Command {
    pgid: i32,
    label: String,
    /// The command reached the debounced `running` state.
    was_running: bool,
}

/// What the UI sees: compared before / after each input.
#[derive(Clone, PartialEq, Eq)]
struct Observable {
    foreground: Option<Foreground>,
    running: bool,
    exit_marker: Option<ExitMarker>,
    dead: Option<i32>,
    cwd: Option<PathBuf>,
}

/// Foreground / running / exit-marker state of one terminal.
///
/// A command starts when the poll first sees a foreground group (or at
/// OSC 133 command start, which does nothing while a command is running and
/// otherwise only resets the debounce streak). It ends
/// at OSC 133 command end or when the poll sees the shell in front again.
/// `running` turns on after the same group is seen on two polls in a row
/// and turns off at once.
///
/// A command terminal ([`TerminalState::command`]) runs one command instead
/// of an interactive shell: it is `running`, with its label in front, until
/// the shell exits; polls and marks do not change that.
pub struct TerminalState {
    shell_name: String,
    /// A command terminal (see above).
    command: bool,
    foreground: Option<Foreground>,
    running: bool,
    exit_marker: Option<ExitMarker>,
    dead: Option<i32>,
    cwd: Option<PathBuf>,
    shown: bool,
    /// Consecutive polls that saw the same foreground group.
    streak: u32,
    /// The command in front, as captured by the poll.
    current: Option<Command>,
    /// A command ended by the poll (no code yet): a late OSC 133 end mark
    /// gives it its code, until a new command starts.
    awaiting_code: Option<Command>,
    /// Group of a command ended by an OSC 133 mark: the first poll after
    /// the mark is ignored if it still sees it (read before the shell took
    /// the terminal back).
    ended_pgid: Option<i32>,
}

impl TerminalState {
    pub fn new(shell_name: impl Into<String>) -> Self {
        TerminalState {
            shell_name: shell_name.into(),
            command: false,
            foreground: None,
            running: false,
            exit_marker: None,
            dead: None,
            cwd: None,
            shown: false,
            streak: 0,
            current: None,
            awaiting_code: None,
            ended_pgid: None,
        }
    }

    /// A command terminal labelled `label` whose shell has pid `pid`.
    pub fn command(label: impl Into<String>, pid: u32) -> Self {
        let label = label.into();
        TerminalState {
            command: true,
            running: true,
            foreground: Some(Foreground {
                pid,
                label: label.clone(),
            }),
            ..TerminalState::new(label)
        }
    }

    /// Applies one input; true when something the UI shows changed.
    pub fn apply(&mut self, input: Input) -> bool {
        let before = self.observable();
        match input {
            Input::Poll { fg, cwd } => {
                if let Some(cwd) = cwd {
                    self.cwd = Some(cwd);
                }
                if self.dead.is_none() && !self.command {
                    self.poll(fg);
                }
            }
            Input::Mark(ShellMark::CommandStart) => {
                // A running command's own prompt-less marks must not reset it.
                if self.dead.is_none() && !self.command && !self.running {
                    self.streak = 0;
                    self.awaiting_code = None;
                }
            }
            Input::Mark(ShellMark::CommandEnd(code)) => {
                if self.dead.is_none() && !self.command {
                    self.command_end(code);
                }
            }
            Input::Shown(shown) => self.shown = shown,
            Input::Seen => self.exit_marker = None,
            Input::ShellExited(code) => self.shell_exited(code),
        }
        self.observable() != before
    }

    fn poll(&mut self, fg: Option<(i32, String)>) {
        let Some((pgid, label)) = fg else {
            // The shell is in front: the command ended, code unknown yet.
            self.ended_pgid = None;
            if let Some(cmd) = self.current.take() {
                self.awaiting_code = Some(cmd);
            }
            self.go_idle();
            return;
        };
        // Only the first poll after an end mark may still see the ended
        // group; a later one means it lives on (spurious mark): new command.
        if self.ended_pgid.take() == Some(pgid) {
            return;
        }
        let same = self.streak > 0 && self.current.as_ref().is_some_and(|c| c.pgid == pgid);
        if same {
            self.streak += 1;
        } else {
            // A new command: restart the debounce.
            self.streak = 1;
            self.running = false;
            self.awaiting_code = None;
            self.current = Some(Command {
                pgid,
                label: String::new(),
                was_running: false,
            });
        }
        let cmd = self.current.as_mut().expect("current command set above");
        cmd.label.clone_from(&label);
        if self.streak >= 2 && !self.running {
            self.running = true;
            cmd.was_running = true;
            self.exit_marker = None;
        }
        self.foreground = Some(Foreground {
            pid: pgid as u32,
            label,
        });
    }

    fn command_end(&mut self, code: Option<i32>) {
        let ended = match self.current.take() {
            Some(cmd) => {
                self.ended_pgid = Some(cmd.pgid);
                self.go_idle();
                cmd
            }
            None => match self.awaiting_code.take() {
                Some(cmd) => cmd,
                None => return,
            },
        };
        self.awaiting_code = None;
        if let Some(code) = code {
            if ended.was_running && code != 0 && !self.shown {
                self.exit_marker = Some(ExitMarker {
                    label: ended.label,
                    code,
                });
            }
        }
    }

    fn shell_exited(&mut self, code: i32) {
        let label = self
            .current
            .take()
            .map(|c| c.label)
            .unwrap_or_else(|| self.shell_name.clone());
        self.go_idle();
        self.awaiting_code = None;
        self.ended_pgid = None;
        if code != 0 {
            self.dead = Some(code);
            if !self.shown {
                self.exit_marker = Some(ExitMarker { label, code });
            }
        }
    }

    fn go_idle(&mut self) {
        self.streak = 0;
        self.running = false;
        self.foreground = None;
    }

    fn observable(&self) -> Observable {
        Observable {
            foreground: self.foreground.clone(),
            running: self.running,
            exit_marker: self.exit_marker.clone(),
            dead: self.dead,
            cwd: self.cwd.clone(),
        }
    }

    /// The non-shell group in front (leader pid and label), even before
    /// the debounce turned `running` on.
    pub fn foreground(&self) -> Option<&Foreground> {
        self.foreground.as_ref()
    }

    /// Debounced: the same group was in front on two polls in a row.
    pub fn running(&self) -> bool {
        self.running
    }

    pub fn exit_marker(&self) -> Option<&ExitMarker> {
        self.exit_marker.as_ref()
    }

    /// Exit code of the shell once it died with a non-zero code.
    pub fn dead(&self) -> Option<i32> {
        self.dead
    }

    /// The shell's last known working directory.
    pub fn cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poll(pgid: i32, label: &str) -> Input {
        Input::Poll {
            fg: Some((pgid, label.to_string())),
            cwd: None,
        }
    }

    fn idle() -> Input {
        Input::Poll {
            fg: None,
            cwd: None,
        }
    }

    fn end(code: Option<i32>) -> Input {
        Input::Mark(ShellMark::CommandEnd(code))
    }

    fn marker(label: &str, code: i32) -> Option<ExitMarker> {
        Some(ExitMarker {
            label: label.to_string(),
            code,
        })
    }

    fn st() -> TerminalState {
        TerminalState::new("zsh")
    }

    /// Two polls of the same group: the command is running.
    fn running_cmd(s: &mut TerminalState, pgid: i32, label: &str) {
        s.apply(poll(pgid, label));
        s.apply(poll(pgid, label));
        assert!(s.running());
    }

    #[test]
    fn short_command_never_running() {
        let mut s = st();
        assert!(s.apply(poll(10, "ls")));
        assert!(!s.running());
        assert_eq!(
            s.foreground(),
            Some(&Foreground {
                pid: 10,
                label: "ls".into()
            })
        );
        // Only the foreground changes here.
        assert!(s.apply(idle()));
        assert!(!s.running());
        assert_eq!(s.foreground(), None);
        assert_eq!(s.exit_marker(), None);
        assert_eq!(s.dead(), None);
    }

    #[test]
    fn running_after_two_polls() {
        let mut s = st();
        s.apply(poll(10, "sleep 5"));
        assert!(!s.running());
        assert!(s.apply(poll(10, "sleep 5")));
        assert!(s.running());
        // A third identical poll changes nothing observable.
        assert!(!s.apply(poll(10, "sleep 5")));
        assert!(s.running());
    }

    #[test]
    fn idle_is_immediate() {
        let mut s = st();
        running_cmd(&mut s, 10, "sleep 5");
        assert!(s.apply(idle()));
        assert!(!s.running());
        assert_eq!(s.foreground(), None);
    }

    #[test]
    fn new_group_restarts_debounce() {
        let mut s = st();
        s.apply(poll(10, "a"));
        s.apply(poll(11, "b"));
        assert!(!s.running());
        assert_eq!(s.foreground().unwrap().pid, 11);
        s.apply(poll(11, "b"));
        assert!(s.running());
    }

    #[test]
    fn command_start_resets_streak() {
        let mut s = st();
        s.apply(poll(10, "a"));
        s.apply(Input::Mark(ShellMark::CommandStart));
        s.apply(poll(10, "a"));
        assert!(!s.running());
        s.apply(poll(10, "a"));
        assert!(s.running());
    }

    #[test]
    fn marker_when_hidden_nonzero() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        assert!(s.apply(end(Some(1))));
        assert_eq!(s.exit_marker().cloned(), marker("npm run dev", 1));
        assert!(!s.running());
        assert_eq!(s.foreground(), None);
    }

    #[test]
    fn no_marker_when_shown() {
        let mut s = st();
        assert!(!s.apply(Input::Shown(true)));
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(end(Some(1)));
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn no_marker_on_exit_zero() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(end(Some(0)));
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn no_marker_when_never_running() {
        let mut s = st();
        s.apply(poll(10, "false"));
        s.apply(end(Some(1)));
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn no_marker_without_code() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(idle());
        s.apply(end(None));
        assert_eq!(s.exit_marker(), None);
        s.apply(idle());
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn late_code_after_poll_end_sets_marker() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(idle());
        assert_eq!(s.exit_marker(), None);
        assert!(s.apply(end(Some(3))));
        assert_eq!(s.exit_marker().cloned(), marker("npm run dev", 3));
        // A second end mark is not applied again.
        s.apply(Input::Seen);
        assert!(!s.apply(end(Some(4))));
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn late_code_not_attributed_after_new_command() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(idle());
        s.apply(Input::Mark(ShellMark::CommandStart));
        s.apply(end(Some(1)));
        assert_eq!(s.exit_marker(), None);

        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(idle());
        s.apply(poll(11, "ls"));
        s.apply(end(Some(1)));
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn command_start_while_running_keeps_running() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(Input::Mark(ShellMark::CommandStart));
        s.apply(poll(10, "npm run dev"));
        assert!(s.running());
    }

    #[test]
    fn ended_pgid_ignored_only_once() {
        let mut s = st();
        running_cmd(&mut s, 10, "ssh host");
        // A spurious end mark while the group keeps running.
        s.apply(end(Some(0)));
        assert!(!s.apply(poll(10, "ssh host")));
        assert_eq!(s.foreground(), None);
        // The next poll still sees it: a new command starts.
        assert!(s.apply(poll(10, "ssh host")));
        assert_eq!(s.foreground().unwrap().pid, 10);
        assert!(!s.running());
        s.apply(poll(10, "ssh host"));
        assert!(s.running());
    }

    #[test]
    fn poll_after_mark_end_does_not_double_apply() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(end(Some(1)));
        s.apply(Input::Seen);
        // A stale poll still sees the ended group: ignored.
        assert!(!s.apply(poll(10, "npm run dev")));
        assert!(!s.running());
        assert_eq!(s.foreground(), None);
        // The shell comes back to the front: no second end.
        assert!(!s.apply(idle()));
        assert!(!s.apply(end(Some(1))));
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn marker_cleared_by_seen() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(end(Some(1)));
        assert!(s.apply(Input::Seen));
        assert_eq!(s.exit_marker(), None);
        assert!(!s.apply(Input::Seen));
    }

    #[test]
    fn marker_cleared_by_next_running() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        s.apply(end(Some(1)));
        s.apply(poll(11, "make"));
        assert!(s.exit_marker().is_some());
        s.apply(poll(11, "make"));
        assert!(s.running());
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn dead_shell_gets_marker_when_hidden() {
        let mut s = st();
        running_cmd(&mut s, 10, "npm run dev");
        assert!(s.apply(Input::ShellExited(2)));
        assert_eq!(s.dead(), Some(2));
        assert!(!s.running());
        assert_eq!(s.foreground(), None);
        assert_eq!(s.exit_marker().cloned(), marker("npm run dev", 2));
    }

    #[test]
    fn dead_idle_shell_marker_uses_shell_name() {
        let mut s = st();
        s.apply(Input::ShellExited(1));
        assert_eq!(s.exit_marker().cloned(), marker("zsh", 1));
        // Polls and marks after death are ignored.
        assert!(!s.apply(poll(10, "x")));
        assert!(!s.apply(end(Some(5))));
    }

    #[test]
    fn dead_shell_shown_or_zero() {
        let mut s = st();
        s.apply(Input::Shown(true));
        s.apply(Input::ShellExited(2));
        assert_eq!(s.dead(), Some(2));
        assert_eq!(s.exit_marker(), None);

        let mut s = st();
        s.apply(Input::ShellExited(0));
        assert_eq!(s.dead(), None);
        assert_eq!(s.exit_marker(), None);
    }

    #[test]
    fn cwd_from_poll_kept_when_unknown() {
        let mut s = st();
        assert!(s.apply(Input::Poll {
            fg: None,
            cwd: Some("/tmp".into())
        }));
        assert_eq!(s.cwd(), Some(Path::new("/tmp")));
        assert!(!s.apply(idle()));
        assert_eq!(s.cwd(), Some(Path::new("/tmp")));
    }

    #[test]
    fn label_change_same_group_is_reported() {
        let mut s = st();
        running_cmd(&mut s, 10, "sh");
        assert!(s.apply(poll(10, "sleep 5")));
        assert!(s.running());
        assert_eq!(s.foreground().unwrap().label, "sleep 5");
    }

    #[test]
    fn command_terminal_runs_until_exit() {
        let mut s = TerminalState::command("api shell", 42);
        assert!(s.running());
        assert_eq!(
            s.foreground(),
            Some(&Foreground {
                pid: 42,
                label: "api shell".into()
            })
        );
        // Polls never see a group in front (the shell execs the command):
        // still running.
        assert!(!s.apply(idle()));
        assert!(!s.apply(poll(50, "docker exec")));
        assert!(s.running());
        assert_eq!(s.foreground().unwrap().label, "api shell");

        s.apply(Input::ShellExited(3));
        assert!(!s.running());
        assert!(s.foreground().is_none());
        assert_eq!(s.dead(), Some(3));
        assert_eq!(s.exit_marker().cloned(), marker("api shell", 3));
    }

    #[test]
    fn command_terminal_exit_zero_is_idle() {
        let mut s = TerminalState::command("api shell", 42);
        s.apply(Input::ShellExited(0));
        assert!(!s.running());
        assert_eq!(s.dead(), None);
        assert_eq!(s.exit_marker(), None);
    }
}
