//! The terminal service: owns every terminal of the app run.
//!
//! Each terminal is a [`PtyProcess`], its [`TerminalOutput`] (reader and
//! flusher threads), a pure [`TerminalState`] and a waiter thread blocked in
//! [`PtyProcess::wait`]. One poller thread feeds foreground polls to every
//! live terminal.
//!
//! Locking: all terminals sit in one `Mutex<Shared>`, held only for map
//! and state updates (never across PTY I/O, process inspection, sink calls
//! or callbacks). Every change goes through [`Terminals::mutate`], which
//! afterwards emits `CoreEvent::TerminalsChanged` (when something visible
//! changed), hands removed terminals to closer threads, then fires
//! `on_running_changed` for each repo whose running flag flipped.
//! `emit_lock` serializes emissions, so events go out in `rev` order; it
//! is taken before the state lock, never after.
//!
//! Close: the terminal leaves the map and the list is emitted at once; a
//! closer thread runs [`close_session`] (the waiter keeps running and reaps
//! the shell, so the session can empty), joins the waiter, drops the PTY
//! and only then stops and joins the output threads (their read ends once
//! the session is gone). [`Terminals::shutdown`] closes everything and
//! waits for the closers.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use time::OffsetDateTime;

use super::pty::session_pids;
use super::{
    close_session, fg, integration, shell_env, Input, OutputSink, PtyProcess, RunningProcess,
    ShellMark, SpawnSpec, TerminalBuffer, TerminalCommand, TerminalError, TerminalOutput,
    TerminalState, TerminalsConfig,
};
use crate::env::ProcEnv;
use crate::ids::{RepoId, TerminalId};
use crate::providers::{TerminalInfo, TerminalList, TerminalProvider};
use crate::runtime::events::{CoreEvent, EventSink};
use crate::runtime::tuning::{TERMINAL_DEFAULT_SIZE, TERMINAL_READER_JOIN};

/// Shell used when `ProcEnv.shell` is not a file.
const FALLBACK_SHELL: &str = "/bin/zsh";

/// `shutdown` waits this long past the close grace for the closers
/// (`close_session` itself sweeps SIGKILL for up to 0.5 s after it).
const SHUTDOWN_MARGIN: Duration = Duration::from_secs(1);

/// How often `shutdown` checks its closers.
const SHUTDOWN_POLL: Duration = Duration::from_millis(10);

type Callback = Box<dyn Fn(RepoId) + Send + Sync>;

/// See the module docs.
pub struct Terminals {
    me: Weak<Terminals>,
    config: TerminalsConfig,
    env: ProcEnv,
    shell: PathBuf,
    shell_name: String,
    integration_dir: Option<PathBuf>,
    sink: Arc<dyn EventSink>,
    shared: Mutex<Shared>,
    emit_lock: Mutex<()>,
    callbacks: Mutex<Vec<Callback>>,
    closers: Mutex<Vec<JoinHandle<()>>>,
    poller: Mutex<Option<JoinHandle<()>>>,
    /// Foreground labels, reused for `fg::LABEL_TTL`. Only the poller locks it.
    labels: Mutex<fg::LabelCache>,
    /// Set to stop the poller; shared so the poller can wait on it without
    /// keeping the service alive.
    stop: Arc<(Mutex<bool>, Condvar)>,
}

struct Shared {
    /// Set by `shutdown`: no terminal opens after it.
    closed: bool,
    next_id: u64,
    /// Last size any `resize` reported (`cols`, `rows`).
    size: (u16, u16),
    /// Ids only grow, so map order is creation order.
    terms: BTreeMap<TerminalId, Term>,
    rev: u64,
    /// The last emitted list.
    last: TerminalList,
}

struct Term {
    repo_id: RepoId,
    created_at: OffsetDateTime,
    /// Row label: the shell's name, or the command's label.
    shell_name: String,
    pty: Arc<PtyProcess>,
    output: Arc<TerminalOutput>,
    state: TerminalState,
    /// The waiter reaped the shell.
    reaped: Arc<AtomicBool>,
    waiter: Option<JoinHandle<()>>,
}

/// What a mutation did, beyond its return value.
#[derive(Default)]
struct Change {
    /// Something the list shows changed.
    changed: bool,
    /// Terminals taken out of the map, to close.
    removed: Vec<Term>,
    /// Terminals to close that were never listed (no emit).
    discarded: Vec<Term>,
}

impl Terminals {
    /// Installs the shell integration files (when `config.integration`)
    /// and starts the poller thread.
    pub fn new(
        config: TerminalsConfig,
        env: ProcEnv,
        data_dir: &Path,
        sink: Arc<dyn EventSink>,
    ) -> Arc<Terminals> {
        let integration_dir = if config.integration {
            integration::install(data_dir)
        } else {
            None
        };
        let shell = config
            .shell
            .clone()
            .or_else(|| Some(env.shell.clone()).filter(|s| s.is_file()))
            .unwrap_or_else(|| PathBuf::from(FALLBACK_SHELL));
        let shell_name = shell
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| shell.display().to_string());
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let interval = config.poll_interval;
        let terminals = Arc::new_cyclic(|me| Terminals {
            me: me.clone(),
            config,
            env,
            shell,
            shell_name,
            integration_dir,
            sink,
            shared: Mutex::new(Shared {
                closed: false,
                next_id: 0,
                size: TERMINAL_DEFAULT_SIZE,
                terms: BTreeMap::new(),
                rev: 0,
                last: TerminalList::default(),
            }),
            emit_lock: Mutex::new(()),
            callbacks: Mutex::new(Vec::new()),
            closers: Mutex::new(Vec::new()),
            poller: Mutex::new(None),
            labels: Mutex::new(fg::LabelCache::default()),
            stop: stop.clone(),
        });
        let weak = Arc::downgrade(&terminals);
        let poller = thread::Builder::new()
            .name("terminal-poller".into())
            .spawn(move || poll_loop(weak, interval, stop))
            .expect("spawn terminal poller");
        *lock(&terminals.poller) = Some(poller);
        terminals
    }

    /// Starts a shell in `root` at the last resized size.
    pub fn open(&self, repo_id: RepoId, root: &Path) -> Result<TerminalId, TerminalError> {
        self.open_with(repo_id, root, None)
    }

    /// [`Self::open`], or with `cmd`: runs `$SHELL -l -c <command>` (no
    /// shell integration) and lists the terminal as `cmd.label`.
    pub fn open_with(
        &self,
        repo_id: RepoId,
        root: &Path,
        cmd: Option<TerminalCommand>,
    ) -> Result<TerminalId, TerminalError> {
        if !root.is_dir() {
            return Err(TerminalError::RepoMissing(root.to_path_buf()));
        }
        let (cols, rows) = {
            let s = self.lock();
            if s.closed {
                return Err(TerminalError::Unavailable);
            }
            s.size
        };
        let base: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let mut env = shell_env(base, &self.env.path, &self.shell);
        if let Some(home) = &self.config.home {
            env.retain(|(k, _)| k != "HOME" && k != "ZDOTDIR");
            env.push(("HOME".into(), home.into()));
        }
        let is_command = cmd.is_some();
        let (args, label) = match cmd {
            Some(cmd) => (
                vec!["-l".into(), "-c".into(), OsString::from(cmd.command)],
                cmd.label,
            ),
            None => (
                integration::launch(&self.shell, self.integration_dir.as_deref(), &mut env),
                self.shell_name.clone(),
            ),
        };
        let (pty, reader) = PtyProcess::spawn(SpawnSpec {
            shell: self.shell.clone(),
            args,
            cwd: root.to_path_buf(),
            env,
            cols,
            rows,
        })
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound && !root.is_dir() {
                TerminalError::RepoMissing(root.to_path_buf())
            } else {
                TerminalError::Spawn(e.to_string())
            }
        })?;
        let pty = Arc::new(pty);
        let shell_pid = pty.shell_pid() as u32;
        self.mutate(|s, change| {
            s.next_id += 1;
            let id = TerminalId(s.next_id);
            // Under the lock: a mark read before the insert waits for it.
            let weak = self.me.clone();
            let output = TerminalOutput::spawn(
                reader,
                self.config.clone(),
                Box::new(move |marks| {
                    if let Some(t) = weak.upgrade() {
                        t.on_marks(id, marks);
                    }
                }),
            );
            let reaped = Arc::new(AtomicBool::new(false));
            let waiter = {
                let weak = self.me.clone();
                let pty = pty.clone();
                let reaped = reaped.clone();
                thread::Builder::new()
                    .name("terminal-waiter".into())
                    .spawn(move || wait_loop(weak, id, pty, reaped))
                    .expect("spawn terminal waiter")
            };
            let term = Term {
                repo_id,
                created_at: OffsetDateTime::now_utc(),
                shell_name: label.clone(),
                pty,
                output,
                state: if is_command {
                    TerminalState::command(label, shell_pid)
                } else {
                    TerminalState::new(label)
                },
                reaped,
                waiter: Some(waiter),
            };
            if s.closed {
                // `shutdown` ran meanwhile: end it without listing it.
                change.discarded.push(term);
                return Err(TerminalError::Unavailable);
            }
            s.terms.insert(id, term);
            change.changed = true;
            Ok(id)
        })
    }

    /// Sends `bytes` to the shell. Write errors are ignored: they only
    /// happen once the shell is gone (a dead terminal takes no input).
    pub fn write(&self, id: TerminalId, bytes: &[u8]) -> Result<(), TerminalError> {
        let pty = self.with(id, |t| t.pty.clone())?;
        let _ = pty.write(bytes);
        Ok(())
    }

    /// Sets the terminal's size; the size is also kept for new terminals.
    pub fn resize(&self, id: TerminalId, cols: u16, rows: u16) -> Result<(), TerminalError> {
        let pty = {
            let mut s = self.lock();
            s.size = (cols, rows);
            s.terms.get(&id).map(|t| t.pty.clone())
        };
        let pty = pty.ok_or(TerminalError::UnknownTerminal(id))?;
        let _ = pty.resize(cols, rows);
        Ok(())
    }

    /// Ctrl-C.
    pub fn interrupt(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.write(id, b"\x03")
    }

    pub fn clear(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.with(id, |t| t.output.clone())?.clear();
        Ok(())
    }

    pub fn buffer(&self, id: TerminalId) -> Result<TerminalBuffer, TerminalError> {
        Ok(self.with(id, |t| t.output.clone())?.buffer())
    }

    /// Makes `sink` the receiver of the terminal's output; frames start at
    /// the returned offset.
    pub fn attach(&self, id: TerminalId, sink: Arc<dyn OutputSink>) -> Result<u64, TerminalError> {
        Ok(self.with(id, |t| t.output.clone())?.attach(sink))
    }

    pub fn ack(&self, id: TerminalId, offset: u64) -> Result<(), TerminalError> {
        self.with(id, |t| t.output.clone())?.ack(offset);
        Ok(())
    }

    /// The user looked at the terminal: clears its exit marker.
    pub fn mark_seen(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.mutate(|s, change| {
            let t = s
                .terms
                .get_mut(&id)
                .ok_or(TerminalError::UnknownTerminal(id))?;
            change.changed |= t.state.apply(Input::Seen);
            Ok(())
        })
    }

    /// The terminal the user sees now (`None`: none). Every other one is
    /// not shown.
    pub fn set_shown(&self, shown: Option<TerminalId>) {
        self.mutate(|s, change| {
            for (id, t) in s.terms.iter_mut() {
                change.changed |= t.state.apply(Input::Shown(Some(*id) == shown));
            }
        });
    }

    /// Removes the terminal at once and ends its session in the background.
    pub fn close(&self, id: TerminalId) -> Result<(), TerminalError> {
        self.mutate(|s, change| {
            let t = s
                .terms
                .remove(&id)
                .ok_or(TerminalError::UnknownTerminal(id))?;
            change.removed.push(t);
            Ok(())
        })
    }

    /// [`Self::close`] for every terminal of `repo`.
    pub fn close_terminals(&self, repo: RepoId) {
        self.mutate(|s, change| {
            let ids: Vec<TerminalId> = s
                .terms
                .iter()
                .filter(|(_, t)| t.repo_id == repo)
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                change.removed.extend(s.terms.remove(&id));
            }
        });
    }

    /// [`Self::close`] for every terminal of `repo` with nothing in front
    /// right now (undebounced: the last poll saw the shell itself, or the
    /// shell is dead). A command seen in front by at least one poll (not
    /// `running` yet) keeps its terminal; a command started after the last
    /// poll is still closed.
    pub fn close_idle_terminals(&self, repo: RepoId) {
        self.mutate(|s, change| {
            let ids: Vec<TerminalId> = s
                .terms
                .iter()
                .filter(|(_, t)| {
                    t.repo_id == repo
                        && (t.state.dead().is_some() || t.state.foreground().is_none())
                })
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                change.removed.extend(s.terms.remove(&id));
            }
        });
    }

    /// The last emitted list.
    pub fn list(&self) -> TerminalList {
        self.lock().last.clone()
    }

    /// A terminal of `repo` runs a foreground process (debounced).
    pub fn running(&self, repo: RepoId) -> bool {
        self.lock()
            .terms
            .values()
            .any(|t| t.repo_id == repo && t.state.running())
    }

    /// Running terminals grouped by repo (repos by id), each repo's in
    /// creation order.
    pub fn running_processes(&self) -> Vec<RunningProcess> {
        let mut procs: Vec<RunningProcess> = self
            .lock()
            .terms
            .iter()
            .filter(|(_, t)| t.state.running())
            .map(|(id, t)| RunningProcess {
                repo_id: t.repo_id,
                terminal_id: *id,
                label: t
                    .state
                    .foreground()
                    .map(|f| f.label.clone())
                    .unwrap_or_default(),
            })
            .collect();
        procs.sort_by_key(|p| p.repo_id);
        procs
    }

    /// Closes every terminal and blocks until their sessions ended (at
    /// most `close_grace` + [`SHUTDOWN_MARGIN`]). No terminal opens after
    /// it. Idempotent.
    pub fn shutdown(&self) {
        self.stop_poller();
        if let Some(poller) = lock(&self.poller).take() {
            let _ = poller.join();
        }
        self.mutate(|s, change| {
            s.closed = true;
            change
                .removed
                .extend(std::mem::take(&mut s.terms).into_values());
        });
        let deadline = Instant::now() + self.config.close_grace + SHUTDOWN_MARGIN;
        loop {
            let pending = std::mem::take(&mut *lock(&self.closers));
            if pending.is_empty() {
                break;
            }
            let mut left = Vec::new();
            for h in pending {
                if h.is_finished() {
                    let _ = h.join();
                } else {
                    left.push(h);
                }
            }
            if left.is_empty() {
                // A closer may have been added meanwhile: look again.
                continue;
            }
            if Instant::now() >= deadline {
                eprintln!("Ramuri: {} terminal(s) did not close in time", left.len());
                break;
            }
            lock(&self.closers).extend(left);
            thread::sleep(SHUTDOWN_POLL);
        }
    }

    fn stop_poller(&self) {
        let (flag, cvar) = &*self.stop;
        *lock(flag) = true;
        cvar.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        lock(&self.shared)
    }

    /// Runs `f` on terminal `id` under the lock.
    fn with<R>(&self, id: TerminalId, f: impl FnOnce(&Term) -> R) -> Result<R, TerminalError> {
        self.lock()
            .terms
            .get(&id)
            .map(f)
            .ok_or(TerminalError::UnknownTerminal(id))
    }

    /// Runs `f` under the lock, then (lock released) emits the list when
    /// something changed or a terminal was removed, starts the closers of
    /// removed terminals and fires `on_running_changed` for each repo whose
    /// running flag flipped.
    fn mutate<R>(&self, f: impl FnOnce(&mut Shared, &mut Change) -> R) -> R {
        let mut change = Change::default();
        let (result, before, after) = {
            let mut s = self.lock();
            let before = running_repos(&s);
            let result = f(&mut s, &mut change);
            (result, before, running_repos(&s))
        };
        if change.changed || !change.removed.is_empty() {
            self.publish();
        }
        for term in change.removed.into_iter().chain(change.discarded) {
            self.spawn_closer(term);
        }
        let flipped: Vec<RepoId> = before.symmetric_difference(&after).copied().collect();
        if !flipped.is_empty() {
            let callbacks = lock(&self.callbacks);
            for repo in flipped {
                for f in callbacks.iter() {
                    f(repo);
                }
            }
        }
        result
    }

    /// Emits the current list with the next `rev`.
    fn publish(&self) {
        let _order = lock(&self.emit_lock);
        let list = {
            let mut s = self.lock();
            s.rev += 1;
            let list = TerminalList {
                rev: s.rev,
                terminals: s.terms.iter().map(|(id, t)| self.info(*id, t)).collect(),
                last_id: s.next_id,
            };
            s.last = list.clone();
            list
        };
        self.sink.emit(CoreEvent::TerminalsChanged(list));
    }

    fn info(&self, id: TerminalId, t: &Term) -> TerminalInfo {
        TerminalInfo {
            id,
            repo_id: t.repo_id,
            shell_name: t.shell_name.clone(),
            foreground: t.state.foreground().cloned(),
            running: t.state.running(),
            exit_marker: t.state.exit_marker().cloned(),
            created_at: t.created_at,
            dead: t.state.dead(),
            cwd: t.state.cwd().map(Path::to_path_buf),
            shell_pid: t.pty.shell_pid(),
        }
    }

    fn spawn_closer(&self, term: Term) {
        let grace = self.config.close_grace;
        let handle = thread::Builder::new()
            .name("terminal-closer".into())
            .spawn(move || close_term(term, grace))
            .expect("spawn terminal closer");
        let mut closers = lock(&self.closers);
        closers.retain(|h| !h.is_finished());
        closers.push(handle);
    }

    /// OSC 133 marks read from terminal `id` (reader thread).
    fn on_marks(&self, id: TerminalId, marks: Vec<ShellMark>) {
        self.mutate(|s, change| {
            if let Some(t) = s.terms.get_mut(&id) {
                for mark in marks {
                    change.changed |= t.state.apply(Input::Mark(mark));
                }
            }
        });
    }

    /// The shell of terminal `id` ended (waiter thread). Exit 0 closes the
    /// terminal; any other code leaves it dead with an exit line.
    fn shell_exited(&self, id: TerminalId, code: i32) {
        let output = self.mutate(|s, change| {
            if code == 0 {
                change.removed.extend(s.terms.remove(&id));
                return None;
            }
            let t = s.terms.get_mut(&id)?;
            change.changed |= t.state.apply(Input::ShellExited(code));
            Some(t.output.clone())
        });
        // Outside the lock: after EOF, `append` calls the sink on this thread.
        if let Some(output) = output {
            output.append(format!("\r\n[Process exited with {code}]\r\n").as_bytes());
        }
    }

    /// One foreground poll of every live terminal. Process inspection runs
    /// outside the lock.
    fn poll_once(&self) {
        let targets: Vec<(TerminalId, Arc<PtyProcess>)> = self
            .lock()
            .terms
            .iter()
            .filter(|(_, t)| t.state.dead().is_none())
            .map(|(id, t)| (*id, t.pty.clone()))
            .collect();
        if targets.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut seen = HashSet::new();
        let polls: Vec<(TerminalId, Input)> = targets
            .into_iter()
            .map(|(id, pty)| {
                let shell = pty.shell_pid();
                let fg = pty
                    .foreground_pgid()
                    .filter(|&g| g > 0 && g != shell)
                    .map(|g| {
                        seen.insert(g);
                        let label = self
                            .labels
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .get(g, now, || fg::label(g));
                        (g, label)
                    });
                (
                    id,
                    Input::Poll {
                        fg,
                        cwd: fg::cwd(shell),
                    },
                )
            })
            .collect();
        self.labels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(&seen);
        self.mutate(|s, change| {
            for (id, input) in polls {
                if let Some(t) = s.terms.get_mut(&id) {
                    change.changed |= t.state.apply(input);
                }
            }
        });
    }
}

impl TerminalProvider for Terminals {
    fn list(&self) -> TerminalList {
        Terminals::list(self)
    }

    fn running(&self, repo: RepoId) -> bool {
        Terminals::running(self, repo)
    }

    fn close_terminals(&self, repo: RepoId) {
        Terminals::close_terminals(self, repo);
    }

    fn close_idle_terminals(&self, repo: RepoId) {
        Terminals::close_idle_terminals(self, repo);
    }

    fn on_running_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>) {
        lock(&self.callbacks).push(f);
    }
}

impl Drop for Terminals {
    /// Without `shutdown` (e.g. a dropped core): end every session in the
    /// background. Nothing is joined: this may run on the poller thread.
    fn drop(&mut self) {
        self.stop_poller();
        let s = self.shared.get_mut().unwrap_or_else(|e| e.into_inner());
        let grace = self.config.close_grace;
        for (_, term) in std::mem::take(&mut s.terms) {
            let _ = thread::Builder::new()
                .name("terminal-closer".into())
                .spawn(move || close_term(term, grace));
        }
    }
}

fn running_repos(s: &Shared) -> BTreeSet<RepoId> {
    s.terms
        .values()
        .filter(|t| t.state.running())
        .map(|t| t.repo_id)
        .collect()
}

/// Ends a removed terminal's session, then its threads.
fn close_term(mut term: Term, grace: Duration) {
    let pid = term.pty.shell_pid();
    let reaped = term.reaped.load(Ordering::SeqCst);
    // A reaped shell's pid may only be signalled while its session still
    // has members (a pid stays reserved while it is a session id).
    if !reaped || !session_pids(pid).is_empty() {
        let fg = if reaped {
            None
        } else {
            term.pty.foreground_pgid()
        };
        close_session(pid, fg, grace);
    }
    // The waiter returns once the shell is reaped.
    if let Some(waiter) = term.waiter.take() {
        let _ = waiter.join();
    }
    let output = term.output.clone();
    // Drops the PTY master; the reader then ends.
    drop(term);
    output.stop();
    // A reader blocked on a pipe held open by a detached process must not
    // hang the closer (or app quit); it is left detached after the limit.
    output.join_within(TERMINAL_READER_JOIN);
}

/// Waiter thread: reaps the shell, then reports its exit.
fn wait_loop(weak: Weak<Terminals>, id: TerminalId, pty: Arc<PtyProcess>, reaped: Arc<AtomicBool>) {
    let exit = pty.wait();
    reaped.store(true, Ordering::SeqCst);
    drop(pty);
    if let Some(t) = weak.upgrade() {
        t.shell_exited(id, exit.display_code());
    }
}

/// Poller thread: one [`Terminals::poll_once`] every `interval` until
/// stopped or the service is gone.
fn poll_loop(weak: Weak<Terminals>, interval: Duration, stop: Arc<(Mutex<bool>, Condvar)>) {
    loop {
        {
            let (flag, cvar) = &*stop;
            let guard = lock(flag);
            let (guard, _) = cvar
                .wait_timeout_while(guard, interval, |stopped| !*stopped)
                .unwrap_or_else(|e| e.into_inner());
            if *guard {
                return;
            }
        }
        let Some(terminals) = weak.upgrade() else {
            return;
        };
        terminals.poll_once();
    }
}

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
