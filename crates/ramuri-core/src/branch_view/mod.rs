//! Branch view (spec 3): work-tree listing, diffs, history and the writes
//! behind the panel. Later tasks fill these modules in.

pub mod api;
pub mod commit;
pub mod diff_query;
pub(crate) mod git;
pub mod graph;
pub mod groups;
pub mod history;
pub mod writes;

pub use groups::FileGroupMatcher;
