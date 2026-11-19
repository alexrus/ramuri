//! Runtime layer: events, snapshot cache, and (in later tasks) actors, watcher and runner.

pub mod cache;
pub mod events;
pub mod tuning;

pub use events::{
    CoreEvent, ErrorKind, EventSink, GitJobEvent, JobId, JobKind, JobPhase, RepoSnapshot,
    SnapshotStatus,
};
pub use tuning::Tuning;
