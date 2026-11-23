//! GraphQL query strings and variable builders. Every query ends with the
//! `rateLimit` selection so the client can track the budget.

use serde_json::{json, Value};

pub const RATE_LIMIT: &str = "rateLimit { limit remaining resetAt cost }";

/// The signed-in user.
pub const VIEWER: &str = "query { viewer { login } rateLimit { limit remaining resetAt cost } }";

/// Repository metadata: owner, name, default branch and fork parent.
pub const REPO_META: &str = "query($owner: String!, $name: String!) { \
repository(owner: $owner, name: $name) { owner { login } name defaultBranchRef { name } \
parent { owner { login } name defaultBranchRef { name } } } \
rateLimit { limit remaining resetAt cost } }";

pub fn repo_meta(slug: &str) -> (&'static str, Value) {
    let (owner, name) = slug.split_once('/').unwrap_or((slug, ""));
    (REPO_META, json!({ "owner": owner, "name": name }))
}
