//! Checks state per commit, with an in-memory cache per repo.

use std::collections::BTreeMap;

use serde_json::Value;
use time::{Duration, OffsetDateTime};

use super::branch_status::map_rollup;
use super::client::{GitHubClient, GqlError, RateInfo};
use super::model::{ParentRepo, RepoSlug};
use super::{queries, tuning, Token};
use crate::providers::ChecksState;

/// Most SHAs per request.
pub const MAX_SHAS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitResult {
    pub state: ChecksState,
    pub committed_at: Option<OffsetDateTime>,
}

fn rank(s: ChecksState) -> u8 {
    match s {
        ChecksState::None => 0,
        ChecksState::Passed => 1,
        ChecksState::Running => 2,
        ChecksState::Failed => 3,
    }
}

/// Failed > Running > Passed > None.
pub fn worst(a: ChecksState, b: ChecksState) -> ChecksState {
    if rank(b) > rank(a) {
        b
    } else {
        a
    }
}

fn parse_object(v: Option<&Value>) -> CommitResult {
    let state = map_rollup(
        v.and_then(|c| c.pointer("/statusCheckRollup/state"))
            .and_then(Value::as_str),
    );
    let committed_at = v
        .and_then(|c| c.get("committedDate"))
        .and_then(Value::as_str)
        .and_then(|s| {
            OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()
        });
    CommitResult {
        state,
        committed_at,
    }
}

/// Checks per SHA (at most 100). A fork combines origin and parent: the worst
/// non-None state wins. A SHA missing in a repo counts as `None`.
pub async fn fetch_commit_checks(
    client: &GitHubClient,
    token: &Token,
    origin: &RepoSlug,
    parent: Option<&ParentRepo>,
    shas: &[String],
) -> Result<(BTreeMap<String, CommitResult>, Option<RateInfo>), GqlError> {
    if shas.len() > MAX_SHAS {
        return Err(GqlError::Query("too many commits".to_string()));
    }
    if shas.is_empty() {
        return Ok((BTreeMap::new(), None));
    }
    let (query, vars) = queries::commit_objects(origin, parent, shas);
    let resp = client.graphql(token, &query, vars).await?;
    if resp.data.get("o").is_none_or(Value::is_null) {
        let message = resp
            .errors
            .first()
            .map_or_else(|| "empty response".to_string(), |e| e.message.clone());
        return Err(GqlError::Query(message));
    }
    let mut out = BTreeMap::new();
    for (i, sha) in shas.iter().enumerate() {
        let key = format!("c{i}");
        let o = parse_object(
            resp.data
                .pointer(&format!("/o/{key}"))
                .filter(|v| !v.is_null()),
        );
        let p = parse_object(
            resp.data
                .pointer(&format!("/p/{key}"))
                .filter(|v| !v.is_null()),
        );
        out.insert(
            sha.clone(),
            CommitResult {
                state: worst(o.state, p.state),
                committed_at: o.committed_at.or(p.committed_at),
            },
        );
    }
    Ok((out, resp.rate))
}

/// Known checks per commit of one repo.
#[derive(Default, Debug)]
pub struct CommitChecksCache {
    entries: BTreeMap<String, CommitResult>,
}

impl CommitChecksCache {
    pub fn known(&self, sha: &str) -> Option<ChecksState> {
        self.entries.get(sha).map(|r| r.state)
    }

    /// SHAs not cached, or cached as None / Running.
    pub fn to_ask(&self, shas: &[String]) -> Vec<String> {
        shas.iter()
            .filter(|s| {
                !matches!(
                    self.known(s),
                    Some(ChecksState::Passed | ChecksState::Failed)
                )
            })
            .cloned()
            .collect()
    }

    /// Stores `results`; returns the entries whose state is new or changed.
    pub fn merge(
        &mut self,
        results: &BTreeMap<String, CommitResult>,
    ) -> BTreeMap<String, ChecksState> {
        let mut changed = BTreeMap::new();
        for (sha, r) in results {
            if self.known(sha) != Some(r.state) {
                changed.insert(sha.clone(), r.state);
            }
            self.entries.insert(sha.clone(), *r);
        }
        changed
    }

    /// Some SHA has no final state and was committed less than `YOUNG_SHA` ago.
    pub fn young_unfinished(&self, shas: &[String], now: OffsetDateTime) -> bool {
        let limit = Duration::try_from(tuning::YOUNG_SHA).unwrap_or(Duration::minutes(30));
        shas.iter().any(|s| {
            self.entries.get(s).is_some_and(|r| {
                matches!(r.state, ChecksState::None | ChecksState::Running)
                    && r.committed_at.is_some_and(|t| now - t < limit)
            })
        })
    }
}
