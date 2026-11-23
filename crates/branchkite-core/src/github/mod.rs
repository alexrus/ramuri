//! GitHub integration: model types, remote parsing, auth, GraphQL client.

pub mod auth;
pub mod branch_status;
pub mod cache;
pub mod client;
pub mod merged;
pub mod model;
pub mod queries;
pub mod remote;
pub mod tuning;

pub use auth::{read_token, AuthProbe, Token};
pub use model::*;
pub use remote::{parse_github_remote, read_remote_urls};
