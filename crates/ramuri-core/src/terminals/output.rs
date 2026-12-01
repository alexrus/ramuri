//! Per-terminal output path: reader thread -> ring buffer + OSC 133 parser,
//! flusher thread -> batched frames to an attached `OutputSink`.
//!
//! Back-pressure: frames go out while `sent - acked <= ring_capacity`. Once
//! the receiver falls further behind, or unsent bytes were dropped from the
//! ring (`sent < ring.start()`), sending pauses. The next `ack` unpauses:
//! `sent = acked = ring.end()` and the sink gets `resync()` (it reloads the
//! buffer), then frames continue from that offset. When nothing is in flight
//! (`sent == acked`) no ack would come, so the resync happens at once.
//!
//! Every sink call goes through `pump`, serialized by `send_lock`, so a
//! resync is never overtaken by a frame. After EOF the flusher drains what
//! is pending and exits; later `append` / `ack` pump on the caller's thread.

use std::io::{ErrorKind, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{Osc133Parser, RingBuffer, ShellMark, TerminalBuffer, TerminalsConfig};

/// Size of one read from the PTY.
const READ_CHUNK: usize = 64 * 1024;

/// Receiver of a terminal's live output.
///
/// Calls are serialized by a non-reentrant lock: `frame` / `resync` must not
/// call back into `TerminalOutput::ack` / `append` synchronously.
pub trait OutputSink: Send + Sync + 'static {
    /// `bytes` start at stream offset `offset`. `false`: receiver gone, detach.
    fn frame(&self, offset: u64, bytes: &[u8]) -> bool;
    /// Output was dropped; the receiver reloads the buffer.
    fn resync(&self);
}

struct State {
    ring: RingBuffer,
    parser: Osc133Parser,
    sink: Option<Arc<dyn OutputSink>>,
    sent: u64,
    acked: u64,
    paused: bool,
    resync_pending: bool,
    eof: bool,
    stopped: bool,
    flusher_done: bool,
}

enum Action {
    Resync(Arc<dyn OutputSink>),
    Frame(Arc<dyn OutputSink>, u64, Vec<u8>),
}

impl State {
    /// Bytes the flusher could send now.
    fn sendable(&self) -> u64 {
        if self.sink.is_none() || self.paused {
            return 0;
        }
        self.ring.end().saturating_sub(self.sent)
    }

    fn has_work(&self) -> bool {
        (self.sink.is_some() && self.resync_pending) || self.sendable() > 0
    }

    fn reset_to_end(&mut self) {
        self.sent = self.ring.end();
        self.acked = self.sent;
        self.paused = false;
    }

    /// Next sink call, with `sent` already advanced.
    fn next_action(&mut self, config: &TerminalsConfig) -> Option<Action> {
        if self.stopped {
            return None;
        }
        let sink = self.sink.clone()?;
        if self.resync_pending {
            self.resync_pending = false;
            return Some(Action::Resync(sink));
        }
        if self.sendable() == 0 {
            return None;
        }
        if self.sent < self.ring.start() || self.sent - self.acked > config.ring_capacity as u64 {
            if self.sent == self.acked {
                // Nothing in flight, so no ack would ever come: resync now.
                self.reset_to_end();
                return Some(Action::Resync(sink));
            }
            self.paused = true;
            return None;
        }
        let bytes = self.ring.slice(self.sent, config.flush_bytes.max(1))?;
        let offset = self.sent;
        self.sent += bytes.len() as u64;
        Some(Action::Frame(sink, offset, bytes))
    }
}

/// Shared output state of one terminal; see the module docs.
pub struct TerminalOutput {
    config: TerminalsConfig,
    state: Mutex<State>,
    changed: Condvar,
    send_lock: Mutex<()>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl TerminalOutput {
    /// Starts the reader and flusher threads. `on_marks` runs on the reader
    /// thread, outside the lock.
    pub fn spawn(
        reader: Box<dyn Read + Send>,
        config: TerminalsConfig,
        on_marks: Box<dyn Fn(Vec<ShellMark>) + Send>,
    ) -> Arc<TerminalOutput> {
        let output = Arc::new(TerminalOutput {
            state: Mutex::new(State {
                ring: RingBuffer::new(config.ring_capacity),
                parser: Osc133Parser::default(),
                sink: None,
                sent: 0,
                acked: 0,
                paused: false,
                resync_pending: false,
                eof: false,
                stopped: false,
                flusher_done: false,
            }),
            config,
            changed: Condvar::new(),
            send_lock: Mutex::new(()),
            threads: Mutex::new(Vec::new()),
        });
        let reading = output.clone();
        let flushing = output.clone();
        let handles = vec![
            thread::Builder::new()
                .name("terminal-reader".into())
                .spawn(move || reading.read_loop(reader, on_marks))
                .expect("spawn terminal reader"),
            thread::Builder::new()
                .name("terminal-flusher".into())
                .spawn(move || flushing.flush_loop())
                .expect("spawn terminal flusher"),
        ];
        *output.threads.lock().unwrap() = handles;
        output
    }

    /// Makes `sink` the receiver; frames start at the returned offset.
    pub fn attach(&self, sink: Arc<dyn OutputSink>) -> u64 {
        let mut s = self.lock();
        s.sink = Some(sink);
        s.resync_pending = false;
        s.reset_to_end();
        s.sent
    }

    /// The receiver has processed everything before `offset`.
    pub fn ack(&self, offset: u64) {
        let mut s = self.lock();
        // Clamped: the UI may ack bytes it loaded from `buffer()` that were
        // never sent as frames; `acked > sent` would break the in-flight math.
        s.acked = s.acked.max(offset).min(s.sent);
        if s.paused {
            s.reset_to_end();
            s.resync_pending = true;
        }
        self.wake(s);
    }

    /// True while sending waits for an `ack`.
    pub fn is_paused(&self) -> bool {
        self.lock().paused
    }

    pub fn buffer(&self) -> TerminalBuffer {
        self.lock().ring.snapshot()
    }

    /// Empties the ring; unsent bytes are dropped without a resync.
    pub fn clear(&self) {
        let mut s = self.lock();
        s.ring.clear();
        if s.sent < s.ring.end() {
            s.sent = s.ring.end();
        }
    }

    /// Core-written text (e.g. the exit line): buffered and sent like
    /// output, but not parsed for marks.
    pub fn append(&self, bytes: &[u8]) {
        let mut s = self.lock();
        if s.stopped {
            return;
        }
        s.ring.push(bytes);
        self.wake(s);
    }

    /// Ends both threads; the reader ends once its pending read returns.
    pub fn stop(&self) {
        self.lock().stopped = true;
        self.changed.notify_all();
    }

    /// Waits for both threads to end (EOF or `stop` plus a returned read).
    /// Must not be called from `on_marks` or a sink.
    pub fn join(&self) {
        let handles = std::mem::take(&mut *self.threads.lock().unwrap());
        for h in handles {
            let _ = h.join();
        }
    }

    /// Like `join`, but gives up after `limit`: finished threads are joined,
    /// the rest stay detached (a later call can still join them). Returns
    /// true when both threads ended. Same call restrictions as `join`.
    pub fn join_within(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            let mut threads = self.threads.lock().unwrap();
            let (done, pending): (Vec<_>, Vec<_>) = std::mem::take(&mut *threads)
                .into_iter()
                .partition(|h| h.is_finished());
            *threads = pending;
            let all_ended = threads.is_empty();
            drop(threads);
            for h in done {
                let _ = h.join();
            }
            if all_ended {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Notifies the flusher, or sends inline once it has exited.
    fn wake(&self, s: MutexGuard<'_, State>) {
        let inline = s.flusher_done;
        drop(s);
        if inline {
            self.pump();
        } else {
            self.changed.notify_all();
        }
    }

    fn read_loop(
        &self,
        mut reader: Box<dyn Read + Send>,
        on_marks: Box<dyn Fn(Vec<ShellMark>) + Send>,
    ) {
        let mut buf = vec![0u8; READ_CHUNK];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            let marks = {
                let mut s = self.lock();
                if s.stopped {
                    break;
                }
                s.ring.push(&buf[..n]);
                s.parser.feed(&buf[..n])
            };
            self.changed.notify_all();
            if !marks.is_empty() {
                on_marks(marks);
            }
        }
        self.lock().eof = true;
        self.changed.notify_all();
    }

    fn flush_loop(&self) {
        loop {
            let mut s = self.lock();
            loop {
                if s.stopped {
                    s.flusher_done = true;
                    return;
                }
                if s.has_work() {
                    break;
                }
                if s.eof {
                    s.flusher_done = true;
                    return;
                }
                s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            // Batch: up to `flush_interval`, unless enough bytes, a resync,
            // EOF or stop make waiting pointless.
            let deadline = Instant::now() + self.config.flush_interval;
            while !s.stopped
                && !s.eof
                && !s.resync_pending
                && s.sendable() < self.config.flush_bytes as u64
            {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                s = self
                    .changed
                    .wait_timeout(s, deadline - now)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            drop(s);
            self.pump();
        }
    }

    /// Delivers everything sendable now; the only place that calls the sink.
    fn pump(&self) {
        let _send = self.send_lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let Some(action) = self.lock().next_action(&self.config) else {
                return;
            };
            match action {
                Action::Resync(sink) => sink.resync(),
                Action::Frame(sink, offset, bytes) => {
                    if !sink.frame(offset, &bytes) {
                        let mut s = self.lock();
                        if s.sink.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &sink)) {
                            s.sink = None;
                        }
                    }
                }
            }
        }
    }
}
