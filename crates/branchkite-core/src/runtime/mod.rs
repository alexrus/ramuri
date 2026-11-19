//! Runtime layer: events, snapshot cache, repo actors, watcher and write runner.

pub mod actor;
pub mod cache;
pub mod debounce;
pub mod events;
pub mod limiter;
pub mod runner;
pub mod tuning;
pub mod watch;

pub use actor::{ActorCtx, RepoHandle, ScanFn};
pub use debounce::Debouncer;
pub use events::{
    CoreEvent, ErrorKind, EventSink, GitJobEvent, JobId, JobKind, JobPhase, RepoSnapshot,
    SnapshotStatus,
};
pub use limiter::{ScanLimiter, ScanPermit};
pub use runner::{GitOutput, RunError, RunOpts, WriteLocks};
pub use tuning::Tuning;
