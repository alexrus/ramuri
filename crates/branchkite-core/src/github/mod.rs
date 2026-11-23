//! GitHub integration: model types, remote parsing.

pub mod model;
pub mod remote;

pub use model::*;
pub use remote::{parse_github_remote, read_remote_urls};
