//! The open PR list of a repo.

use std::collections::BTreeSet;

use serde_json::Value;
use time::OffsetDateTime;

use super::branch_status::map_rollup;
use super::client::{require_alias, GitHubClient, GqlError, RateInfo};
use super::model::{OpenPr, OpenPrList, PrStatus, RepoSlug};
use super::{queries, Token};
use crate::providers::ChecksState;

/// First match wins: draft, conflicts, CI failed, CI running, review state.
pub fn pr_status(
    is_draft: bool,
    mergeable: &str,
    rollup: Option<&str>,
    review: Option<&str>,
) -> PrStatus {
    if is_draft {
        return PrStatus::Draft;
    }
    if mergeable == "CONFLICTING" {
        return PrStatus::Conflicts;
    }
    match map_rollup(rollup) {
        ChecksState::Failed => return PrStatus::CiFailed,
        ChecksState::Running => return PrStatus::CiRunning,
        _ => {}
    }
    match review {
        Some("CHANGES_REQUESTED") => PrStatus::ChangesRequested,
        Some("REVIEW_REQUIRED") => PrStatus::AwaitingReview,
        _ => PrStatus::ReadyToMerge,
    }
}

fn parse_pr(n: &Value, viewer: &str, requested: &BTreeSet<u64>) -> Option<OpenPr> {
    let s = |k: &str| n.get(k).and_then(Value::as_str).map(str::to_string);
    let number = n.get("number")?.as_u64()?;
    let is_draft = n.get("isDraft").and_then(Value::as_bool).unwrap_or(false);
    let author_login = n
        .pointer("/author/login")
        .and_then(Value::as_str)
        .unwrap_or("ghost")
        .to_string();
    let created_at = OffsetDateTime::parse(
        n.get("createdAt")?.as_str()?,
        &time::format_description::well_known::Rfc3339,
    )
    .ok()?;
    let rollup = n
        .pointer("/commits/nodes/0/commit/statusCheckRollup/state")
        .and_then(Value::as_str);
    let status = pr_status(
        is_draft,
        n.get("mergeable").and_then(Value::as_str).unwrap_or(""),
        rollup,
        n.get("reviewDecision").and_then(Value::as_str),
    );
    Some(OpenPr {
        number,
        url: s("url")?,
        title: s("title").unwrap_or_default(),
        mine: author_login.eq_ignore_ascii_case(viewer),
        author_login,
        head_ref: s("headRefName").unwrap_or_default(),
        base_ref: s("baseRefName").unwrap_or_default(),
        created_at,
        is_draft,
        review_requested: requested.contains(&number),
        status,
    })
}

/// Open PRs of `target` (the parent for a fork; the caller decides). A 2xx
/// answer without the viewer or the repo is an error.
pub async fn fetch_open_prs(
    client: &GitHubClient,
    token: &Token,
    target: &RepoSlug,
    now: OffsetDateTime,
) -> Result<(OpenPrList, Option<RateInfo>), GqlError> {
    let (query, vars) = queries::open_prs(target);
    let resp = client.graphql(token, &query, vars).await?;
    require_alias(&resp, "r")?;
    let viewer = resp.data.pointer("/viewer/login").and_then(Value::as_str);
    let (Some(nodes), Some(viewer)) = (
        resp.data
            .pointer("/r/pullRequests/nodes")
            .and_then(Value::as_array),
        viewer,
    ) else {
        return Err(GqlError::Query("empty response".to_string()));
    };
    let rr_error = resp.errors.iter().find(|e| {
        e.path
            .as_ref()
            .and_then(|p| p.first())
            .and_then(Value::as_str)
            == Some("rr")
    });
    let rr_nodes = resp.data.pointer("/rr/nodes").and_then(Value::as_array);
    let review_requested_failed = rr_error.is_some() || rr_nodes.is_none();
    if review_requested_failed {
        eprintln!(
            "Ramuri: review requests of {}/{}: {}",
            target.owner,
            target.name,
            rr_error.map_or("missing", |e| e.message.as_str())
        );
    }
    let requested: BTreeSet<u64> = match (review_requested_failed, rr_nodes) {
        (false, Some(a)) => a
            .iter()
            .filter_map(|n| n.get("number").and_then(Value::as_u64))
            .collect(),
        _ => BTreeSet::new(),
    };
    let total = resp
        .data
        .pointer("/r/pullRequests/totalCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut prs = Vec::with_capacity(nodes.len());
    let mut dropped = Vec::new();
    for n in nodes {
        match parse_pr(n, viewer, &requested) {
            Some(pr) => prs.push(pr),
            None => dropped.push(n.get("number").and_then(Value::as_u64)),
        }
    }
    if !dropped.is_empty() {
        let numbers: Vec<String> = dropped.iter().flatten().map(|n| format!("#{n}")).collect();
        eprintln!(
            "Ramuri: open PRs of {}/{}: dropped {} unreadable PR(s) [{}]",
            target.owner,
            target.name,
            dropped.len(),
            numbers.join(", ")
        );
    }
    Ok((
        OpenPrList {
            fetched_at: now,
            stale: false,
            viewer_login: viewer.to_string(),
            prs,
            truncated: total > 100,
            review_requested_failed,
            parent_unreachable: false,
        },
        resp.rate,
    ))
}
