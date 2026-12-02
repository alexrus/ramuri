//! On-demand repo details queries (stats now; branch details later) and
//! their in-memory caches.

mod api;
pub(crate) mod cache;
mod commits;
mod stats;

pub(crate) use cache::DetailsCache;
pub use commits::{read_commits, BranchDetails, CommitSummary};
pub use stats::{host_of, parse_count_objects, read_stats, RemoteInfo, RepoStats, StatsError};
