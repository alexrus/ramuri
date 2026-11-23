//! Per-branch PR and checks status.

use std::collections::BTreeMap;

use serde_json::Value;
use time::OffsetDateTime;

use super::client::{GitHubClient, GqlError, RateInfo};
use super::model::{BranchGitHub, BranchPr, ParentRepo, PrState, RepoSlug};
use super::{queries, tuning, Token};
use crate::providers::ChecksState;
use crate::snapshot::{LocalBranch, RepoData};

/// A PR as returned by GraphQL, before head-repo filtering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrCandidate {
    pub number: u64,
    pub url: String,
    pub title: String,
    /// `OPEN`, `MERGED` or `CLOSED`.
    pub state: String,
    pub is_draft: bool,
    pub created_at: OffsetDateTime,
    pub base_ref: String,
    pub head_sha: String,
    pub head_repo: Option<RepoSlug>,
    pub rollup: Option<String>,
}

/// Branch name on the remote: the origin upstream's name, else the local name.
pub fn head_ref_for(b: &LocalBranch) -> String {
    b.upstream
        .as_ref()
        .and_then(|u| u.ref_name.strip_prefix("refs/remotes/origin/"))
        .map_or_else(|| b.name.clone(), str::to_string)
}

/// Newest OPEN PR from `head_repo`, else the newest MERGED one.
pub fn pick_pr<'a>(cands: &'a [PrCandidate], head_repo: &RepoSlug) -> Option<&'a PrCandidate> {
    let newest = |state: &str| {
        cands
            .iter()
            .filter(|c| c.state == state)
            .filter(|c| {
                c.head_repo
                    .as_ref()
                    .is_some_and(|r| r.eq_ignore_case(head_repo))
            })
            .max_by_key(|c| c.created_at)
    };
    newest("OPEN").or_else(|| newest("MERGED"))
}

pub fn map_rollup(state: Option<&str>) -> ChecksState {
    match state {
        Some("SUCCESS") => ChecksState::Passed,
        Some("FAILURE" | "ERROR") => ChecksState::Failed,
        Some("PENDING" | "EXPECTED") => ChecksState::Running,
        _ => ChecksState::None,
    }
}

fn parse_candidate(n: &Value) -> Option<PrCandidate> {
    let s = |k: &str| n.get(k).and_then(Value::as_str).map(str::to_string);
    let head_repo = n
        .get("headRepository")
        .filter(|v| !v.is_null())
        .and_then(|r| {
            Some(RepoSlug {
                owner: r.pointer("/owner/login")?.as_str()?.to_string(),
                name: r.get("name")?.as_str()?.to_string(),
            })
        });
    let created_at = OffsetDateTime::parse(
        n.get("createdAt")?.as_str()?,
        &time::format_description::well_known::Rfc3339,
    )
    .ok()?;
    Some(PrCandidate {
        number: n.get("number")?.as_u64()?,
        url: s("url")?,
        title: s("title").unwrap_or_default(),
        state: s("state")?,
        is_draft: n.get("isDraft").and_then(Value::as_bool).unwrap_or(false),
        created_at,
        base_ref: s("baseRefName").unwrap_or_default(),
        head_sha: s("headRefOid").unwrap_or_default(),
        head_repo,
        rollup: n
            .pointer("/commits/nodes/0/commit/statusCheckRollup/state")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// Candidates under `data[repo_key][b<i>].nodes`. A null repo yields none.
pub(crate) fn candidates(data: &Value, repo_key: &str, i: usize) -> Vec<PrCandidate> {
    data.pointer(&format!("/{repo_key}/b{i}/nodes"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_candidate).collect())
        .unwrap_or_default()
}

fn to_branch_github(c: Option<&PrCandidate>) -> BranchGitHub {
    let Some(c) = c else {
        return BranchGitHub {
            pr: None,
            checks: ChecksState::None,
            merged: false,
        };
    };
    let open = c.state == "OPEN";
    BranchGitHub {
        pr: Some(BranchPr {
            number: c.number,
            url: c.url.clone(),
            title: c.title.clone(),
            state: if open { PrState::Open } else { PrState::Merged },
            is_draft: c.is_draft,
            head_sha: c.head_sha.clone(),
            base_ref: c.base_ref.clone(),
        }),
        checks: if open {
            map_rollup(c.rollup.as_deref())
        } else {
            ChecksState::None
        },
        merged: false,
    }
}

/// PR and checks per local branch (except the base). Also returns the last rate info.
/// A 2xx answer without data, or without the origin repo, is an error, not "no PRs".
pub async fn fetch_branches(
    client: &GitHubClient,
    token: &Token,
    origin: &RepoSlug,
    parent: Option<&ParentRepo>,
    data: &RepoData,
) -> Result<(BTreeMap<String, BranchGitHub>, Option<RateInfo>), GqlError> {
    let base = data.base.as_ref().map(|b| b.name.as_str());
    let branches: Vec<&LocalBranch> = data
        .local_branches
        .iter()
        .filter(|b| Some(b.name.as_str()) != base)
        .collect();
    let mut out = BTreeMap::new();
    let mut rate = None;
    for chunk in branches.chunks(tuning::BRANCH_CHUNK) {
        let refs: Vec<String> = chunk.iter().map(|b| head_ref_for(b)).collect();
        let (query, vars) = queries::branch_prs(origin, parent, &refs);
        let resp = client.graphql(token, &query, vars).await?;
        if resp.data.get("o").is_none_or(Value::is_null) {
            let message = resp
                .errors
                .first()
                .map_or_else(|| "empty response".to_string(), |e| e.message.clone());
            return Err(GqlError::Query(message));
        }
        if resp.rate.is_some() {
            rate = resp.rate;
        }
        for (i, b) in chunk.iter().enumerate() {
            let mut cands = candidates(&resp.data, "o", i);
            cands.extend(candidates(&resp.data, "p", i));
            out.insert(b.name.clone(), to_branch_github(pick_pr(&cands, origin)));
        }
    }
    Ok((out, rate))
}
