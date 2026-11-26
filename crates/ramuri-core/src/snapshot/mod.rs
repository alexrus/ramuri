//! Repo snapshot: the data model sent to the UI and the scan that produces it.

mod branches;
mod model;
mod scan;
mod worktree;

pub use model::{
    BaseInfo, BaseSource, Head, LocalBranch, Operation, RemoteBranch, RepoData, Upstream,
    WorktreeCounts,
};
pub use scan::{scan_repo, ScanError};
