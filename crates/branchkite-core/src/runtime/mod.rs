//! Runtime layer: events, snapshot cache, and (in later tasks) actors, watcher and runner.

pub mod cache;
pub mod debounce;
pub mod events;
pub mod limiter;
pub mod tuning;

pub use debounce::Debouncer;
pub use events::{
    CoreEvent, ErrorKind, EventSink, GitJobEvent, JobId, JobKind, JobPhase, RepoSnapshot,
    SnapshotStatus,
};
pub use limiter::{ScanLimiter, ScanPermit};
pub use tuning::Tuning;
