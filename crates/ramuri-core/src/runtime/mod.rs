//! Runtime layer: events, snapshot cache, repo actors, watcher, write runner
//! and versioned queries.

pub mod activity;
pub mod actor;
pub mod cache;
pub mod clock;
pub mod core;
pub mod debounce;
pub mod events;
pub mod limiter;
pub mod query;
pub mod runner;
pub mod tuning;
pub mod watch;
pub(crate) mod worktrees;

pub use self::core::{
    Core, CoreOptions, RepoStateError, StartError, TrashFn, WallClock, WorktreeError,
};
pub use activity::{ActivityHandle, ActivityService, ActivityTee, RepoActivityEntry};
pub use actor::{ActorCtx, RepoHandle, ScanFn, SharedRepoState};
pub use clock::{BoxFuture, Clock, FakeClock, SystemClock};
pub use debounce::Debouncer;
pub use events::{
    CommandEvent, CommandPhase, CoreEvent, ErrorKind, EventSink, GenFailKind, GenPhase,
    GeneratorJobEvent, GitJobEvent, JobId, JobKind, JobPhase, RepoSnapshot, SnapshotStatus,
};
pub use limiter::{ScanLimiter, ScanPermit};
pub use query::{QueryCtx, Versioned};
pub use runner::{GitOutput, LocalGit, RunError, RunOpts, WriteLocks};
pub use tuning::Tuning;
