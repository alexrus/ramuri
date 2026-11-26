//! A shell on a real PTY, and the session close sequence.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use nix::sys::signal::{kill, killpg, Signal};
use nix::unistd::Pid;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

/// How `close_session` polls for the session to empty.
const CLOSE_POLL: Duration = Duration::from_millis(50);
/// How long `close_session` keeps sending SIGKILL to the session.
const KILL_SWEEP: Duration = Duration::from_millis(500);
/// Pause between two SIGKILL sweeps.
const KILL_POLL: Duration = Duration::from_millis(10);
/// How many times `resize` sets a size that a racing reader reverted.
const RESIZE_ATTEMPTS: usize = 3;

/// What to start: `shell` with `args` in `cwd`, with exactly `env`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnSpec {
    pub shell: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub env: Vec<(OsString, OsString)>,
    pub cols: u16,
    pub rows: u16,
}

/// How the shell ended: `code` when it exited, `signal` when killed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShellExit {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

impl ShellExit {
    /// The number shown to the user: the exit code, or `128 + signo`
    /// (shell convention). An unknown status (wait failed) shows as 1.
    pub fn display_code(&self) -> i32 {
        match (self.code, self.signal) {
            (Some(code), _) => code,
            (None, Some(signo)) => 128 + signo,
            (None, None) => 1,
        }
    }
}

/// A shell leading its own session with the PTY slave as controlling
/// terminal. All methods take `&self`, so the process can be shared
/// (`Arc`) between the waiter thread, the writer and the poller.
///
/// Locking: the master and the writer each sit behind their own `Mutex`,
/// held only for one non-blocking call. `wait` uses no lock at all: it
/// calls `waitpid` on the cached pid, so a waiter thread blocked in it
/// never blocks `write`, `resize` or `foreground_pgid`. (portable-pty's
/// `Child::wait` needs `&mut` and its exit status carries the signal as a
/// name only, so the child handle is not kept.)
pub struct PtyProcess {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    pid: i32,
}

impl PtyProcess {
    /// Opens a PTY of `cols`×`rows` and starts the shell on it (portable-pty
    /// runs `setsid` and makes the slave the controlling terminal). Returns
    /// the process and the reader of the master side. A missing `cwd` is
    /// `NotFound` (portable-pty would silently fall back to `$HOME`).
    pub fn spawn(spec: SpawnSpec) -> io::Result<(PtyProcess, Box<dyn Read + Send>)> {
        if !spec.cwd.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no such directory: {}", spec.cwd.display()),
            ));
        }
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: spec.rows,
                cols: spec.cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(other)?;
        // Taken before the shell starts, so no failure after the spawn can
        // leave it running unreaped.
        let reader = pair.master.try_clone_reader().map_err(other)?;
        let writer = pair.master.take_writer().map_err(other)?;
        let mut cmd = CommandBuilder::new(&spec.shell);
        cmd.args(&spec.args);
        cmd.cwd(&spec.cwd);
        cmd.env_clear();
        for (key, value) in &spec.env {
            cmd.env(key, value);
        }
        let child = pair.slave.spawn_command(cmd).map_err(other)?;
        // The child holds its own copy of the slave; ours must close so the
        // reader sees EOF once the session's last holder exits.
        drop(pair.slave);
        let pid = match child.process_id().and_then(|p| i32::try_from(p).ok()) {
            Some(pid) => pid,
            None => {
                // Unreachable with std's `Child`; kill and reap to be safe.
                let mut child = child;
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::other("spawned shell has no pid"));
            }
        };
        // Dropping a std `Child` neither kills nor reaps it; `wait` reaps.
        drop(child);
        Ok((
            PtyProcess {
                master: Mutex::new(pair.master),
                writer: Mutex::new(writer),
                pid,
            },
            reader,
        ))
    }

    /// Writes all of `bytes` to the shell's input.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let mut writer = lock(&self.writer);
        writer.write_all(bytes)?;
        writer.flush()
    }

    /// Sets the window size; the kernel sends SIGWINCH to the foreground
    /// process group.
    ///
    /// readline (bash 3.2's `set_winsize`) reads the size and writes it back
    /// each time it prepares the terminal for a prompt; a resize landing
    /// between the two is reverted. The size is read back and set again
    /// (up to `RESIZE_ATTEMPTS` times) when it did not stick.
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let size = PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let master = lock(&self.master);
        for _ in 0..RESIZE_ATTEMPTS {
            master.resize(size).map_err(other)?;
            match master.get_size() {
                Ok(now) if now.rows == rows && now.cols == cols => break,
                Ok(_) => continue,
                // The size cannot be read back, so there is nothing to
                // compare; the set itself succeeded.
                Err(_) => break,
            }
        }
        Ok(())
    }

    /// The shell's pid, which is also its session id and process group id.
    pub fn shell_pid(&self) -> i32 {
        self.pid
    }

    /// The PTY's foreground process group (`tcgetpgrp`), if any.
    pub fn foreground_pgid(&self) -> Option<i32> {
        lock(&self.master).process_group_leader()
    }

    /// Blocks until the shell ends and reaps it. Called once, by the
    /// waiter thread; a second call finds no child and returns an unknown
    /// status (`code` and `signal` both `None`).
    pub fn wait(&self) -> ShellExit {
        let mut status: libc::c_int = 0;
        loop {
            // SAFETY: plain syscall on our own child's pid with a valid
            // out-pointer.
            let r = unsafe { libc::waitpid(self.pid, &mut status, 0) };
            if r == self.pid {
                break;
            }
            if r == -1 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return ShellExit {
                code: None,
                signal: None,
            };
        }
        if libc::WIFEXITED(status) {
            ShellExit {
                code: Some(libc::WEXITSTATUS(status)),
                signal: None,
            }
        } else if libc::WIFSIGNALED(status) {
            ShellExit {
                code: None,
                signal: Some(libc::WTERMSIG(status)),
            }
        } else {
            ShellExit {
                code: None,
                signal: None,
            }
        }
    }
}

/// Ends the shell's session. Blocking: sends SIGHUP to the shell's process
/// group, to `fg_pgid` when different, and to every other process of the
/// session (background job groups); waits up to `grace` (polling every
/// 50 ms) for the session to empty; then SIGKILLs every process still in
/// it, repeating for up to `KILL_SWEEP` so a process forked during the
/// sweep cannot survive. The caller drops the PTY master afterwards.
pub fn close_session(shell_pid: i32, fg_pgid: Option<i32>, grace: Duration) {
    let _ = killpg(Pid::from_raw(shell_pid), Signal::SIGHUP);
    if let Some(fg) = fg_pgid.filter(|&fg| fg > 0 && fg != shell_pid) {
        let _ = killpg(Pid::from_raw(fg), Signal::SIGHUP);
    }
    for pid in session_pids(shell_pid) {
        let _ = kill(Pid::from_raw(pid), Signal::SIGHUP);
    }
    let deadline = Instant::now() + grace;
    while !session_pids(shell_pid).is_empty() && Instant::now() < deadline {
        thread::sleep(CLOSE_POLL);
    }
    let deadline = Instant::now() + KILL_SWEEP;
    loop {
        let pids = session_pids(shell_pid);
        if pids.is_empty() || Instant::now() >= deadline {
            break;
        }
        for pid in pids {
            let _ = kill(Pid::from_raw(pid), Signal::SIGKILL);
        }
        thread::sleep(KILL_POLL);
    }
}

/// Every pid whose session id is `sid` (`proc_listallpids` + `getsid`).
pub(crate) fn session_pids(sid: i32) -> Vec<i32> {
    all_pids()
        .into_iter()
        .filter(|&pid| pid > 0 && unsafe { libc::getsid(pid) } == sid)
        .collect()
}

fn all_pids() -> Vec<i32> {
    // SAFETY: a null buffer asks for the current number of pids.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return Vec::new();
    }
    // Headroom for processes started between the two calls.
    let mut pids = vec![0 as libc::pid_t; count as usize + 64];
    let bytes = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: `pids` is valid for `bytes` bytes.
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(n.max(0) as usize);
    pids
}

fn lock<T: ?Sized>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn other(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
