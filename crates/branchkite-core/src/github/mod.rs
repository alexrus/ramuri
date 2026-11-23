//! GitHub integration: model types, remote parsing, auth, GraphQL client.

mod api;
pub mod auth;
pub mod branch_prs;
pub mod branch_status;
pub mod cache;
pub mod cadence;
pub mod client;
pub mod commit_checks;
pub mod host;
pub mod links;
pub mod merged;
pub mod model;
pub mod open_prs;
pub mod queries;
pub mod remote;
pub mod service;
pub mod tuning;
mod work;

pub use auth::{read_token, AuthProbe, Token};
pub use model::*;
pub use remote::{parse_github_remote, read_remote_urls};
