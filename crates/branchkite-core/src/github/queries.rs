//! GraphQL query strings and variable builders. Every query ends with the
//! `rateLimit` selection so the client can track the budget.

use serde_json::{json, Value};

use super::model::{ParentRepo, RepoSlug};

macro_rules! rate_limit {
    () => {
        "rateLimit { limit remaining resetAt cost }"
    };
}

pub const RATE_LIMIT: &str = rate_limit!();

/// The signed-in user.
pub const VIEWER: &str = concat!("query { viewer { login } ", rate_limit!(), " }");

/// Repository metadata: owner, name, default branch and fork parent.
pub const REPO_META: &str = concat!(
    "query($owner: String!, $name: String!) { \
repository(owner: $owner, name: $name) { owner { login } name defaultBranchRef { name } \
parent { owner { login } name defaultBranchRef { name } } } \
",
    rate_limit!(),
    " }"
);

pub fn repo_meta(slug: &str) -> (&'static str, Value) {
    let (owner, name) = slug.split_once('/').unwrap_or((slug, ""));
    (REPO_META, json!({ "owner": owner, "name": name }))
}

const PR_FIELDS: &str = "nodes { number url title state isDraft createdAt baseRefName headRefOid \
headRepository { owner { login } name } \
commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }";

/// One `pullRequests` alias per head ref, under `o` (origin) and, for a fork, `p` (parent).
pub fn branch_prs(
    origin: &RepoSlug,
    parent: Option<&ParentRepo>,
    head_refs: &[String],
) -> (String, Value) {
    let mut decls = String::from("$oo: String!, $on: String!");
    let mut vars = json!({ "oo": origin.owner, "on": origin.name });
    if let Some(p) = parent {
        decls.push_str(", $po: String!, $pn: String!");
        vars["po"] = json!(p.owner);
        vars["pn"] = json!(p.name);
    }
    let mut aliases = String::new();
    for (i, h) in head_refs.iter().enumerate() {
        decls.push_str(&format!(", $h{i}: String!"));
        vars[format!("h{i}")] = json!(h);
        aliases.push_str(&format!(
            "b{i}: pullRequests(headRefName: $h{i}, first: 10, states: [OPEN, MERGED], \
orderBy: {{field: CREATED_AT, direction: DESC}}) {{ {PR_FIELDS} }} "
        ));
    }
    let mut q = format!("query({decls}) {{ o: repository(owner: $oo, name: $on) {{ {aliases}}} ");
    if parent.is_some() {
        q.push_str(&format!(
            "p: repository(owner: $po, name: $pn) {{ {aliases}}} "
        ));
    }
    q.push_str(RATE_LIMIT);
    q.push_str(" }");
    (q, vars)
}
