//! Timing and concurrency constants of the runtime, in one place.
//!
//! [`Tuning`] carries them at run time; its `Default` is these constants, and
//! tests shorten periods by passing a custom value.

use std::time::Duration;

/// Debounce: a repo's events settle after this much quiet.
pub const DEBOUNCE_QUIET: Duration = Duration::from_millis(60);
/// Debounce: a scan never waits longer than this after the first event.
pub const DEBOUNCE_MAX: Duration = Duration::from_millis(250);
/// Global limiter: at most this many scans run at once.
pub const MAX_CONCURRENT_SCANS: usize = 2;
/// Cancel: SIGKILL follows SIGTERM after this grace period.
pub const CANCEL_GRACE: Duration = Duration::from_secs(2);
/// Watcher activity time is persisted at most this often (and on shutdown).
pub const ACTIVITY_FLUSH_INTERVAL: Duration = Duration::from_secs(60);
/// Consecutive failed scans before a repo shows `Error { Unreadable }`.
pub const MAX_TRANSIENT_FAILURES: u32 = 3;
/// Period of the wake detector / missing-folder re-check tick.
pub const WAKE_TICK: Duration = Duration::from_secs(5);
/// Wall-clock gap beyond the tick's monotonic elapsed time that counts as a wake.
pub const WAKE_GAP: Duration = Duration::from_secs(30);

/// Generator: the commit message CLI is killed after running this long.
pub const GENERATOR_TIMEOUT: Duration = Duration::from_secs(60);

/// Auto-fetch: a fetch started automatically is killed after running this long.
pub const AUTO_FETCH_TIMEOUT: Duration = Duration::from_secs(120);

/// Terminals: bytes kept per terminal for replay.
pub const TERMINAL_RING_CAPACITY: usize = 2 * 1024 * 1024;
/// Terminals: output is flushed to the UI at least this often.
pub const TERMINAL_FLUSH_INTERVAL: Duration = Duration::from_millis(16);
/// Terminals: output is flushed early once this many bytes are pending.
pub const TERMINAL_FLUSH_BYTES: usize = 64 * 1024;
/// Terminals: period of the foreground process poll.
pub const TERMINAL_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Terminals: on close, SIGKILL follows SIGHUP after this grace period.
pub const TERMINAL_CLOSE_GRACE: Duration = Duration::from_secs(3);
/// Terminals: on close, the reader threads are joined for at most this long.
pub const TERMINAL_READER_JOIN: Duration = Duration::from_secs(2);
/// Terminals: initial size (columns, rows).
pub const TERMINAL_DEFAULT_SIZE: (u16, u16) = (80, 24);

/// Docker: re-list after this much quiet following a container event.
pub const DOCKER_RELIST_DEBOUNCE: Duration = Duration::from_millis(300);
/// Docker: retry period while the daemon is unreachable.
pub const DOCKER_RETRY: Duration = Duration::from_secs(10);
/// Docker: how far back the `stop` / `kill` memory is rebuilt from history.
pub const DOCKER_REPLAY_SINCE: &str = "24h";
/// Docker: period of the `currentContext` check in `~/.docker/config.json`.
pub const DOCKER_CONTEXT_POLL: Duration = Duration::from_secs(5);
/// Docker: most `compose config` runs of project discovery at once, across all repos.
pub const DOCKER_DISCOVER_CONCURRENCY: usize = 4;
/// Docker: most work-tree walks of project discovery at once, across all repos.
pub const DOCKER_DISCOVER_WALKS: usize = 2;
/// Docker: a `compose config` run of project discovery is killed after this long.
pub const DOCKER_CONFIG_TIMEOUT: Duration = Duration::from_secs(30);

/// Run-time copy of the constants above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    pub debounce_quiet: Duration,
    pub debounce_max: Duration,
    pub max_concurrent_scans: usize,
    pub cancel_grace: Duration,
    pub activity_flush_interval: Duration,
    pub max_transient_failures: u32,
    pub wake_tick: Duration,
    pub wake_gap: Duration,
    pub generator_timeout: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            debounce_quiet: DEBOUNCE_QUIET,
            debounce_max: DEBOUNCE_MAX,
            max_concurrent_scans: MAX_CONCURRENT_SCANS,
            cancel_grace: CANCEL_GRACE,
            activity_flush_interval: ACTIVITY_FLUSH_INTERVAL,
            max_transient_failures: MAX_TRANSIENT_FAILURES,
            wake_tick: WAKE_TICK,
            wake_gap: WAKE_GAP,
            generator_timeout: GENERATOR_TIMEOUT,
        }
    }
}
