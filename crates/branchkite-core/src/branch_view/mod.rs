//! Branch view (spec 3): work-tree listing, diffs, history and the writes
//! behind the panel. Later tasks fill these modules in.

pub mod api;
pub(crate) mod git;
pub mod groups;

pub use groups::FileGroupMatcher;
