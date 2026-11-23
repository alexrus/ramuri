//! GitHub integration: model types, remote parsing, auth.

pub mod auth;
pub mod model;
pub mod remote;
pub mod tuning;

pub use auth::{read_token, AuthProbe, Token};
pub use model::*;
pub use remote::{parse_github_remote, read_remote_urls};
