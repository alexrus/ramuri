//! Branch view (spec 3): work-tree listing, diffs, history and the writes
//! behind the panel. Later tasks fill these modules in.

pub mod api;
pub mod diff_query;
pub(crate) mod git;
pub mod groups;
pub mod writes;

pub use groups::FileGroupMatcher;
