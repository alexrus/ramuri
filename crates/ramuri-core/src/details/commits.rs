//! Commit summaries (author, subject, time) read by SHA through gix.

use std::collections::BTreeMap;

use gix::ObjectId;
use serde::{Deserialize, Serialize};

use crate::runtime::QueryCtx;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct CommitSummary {
    pub author_name: String,
    pub author_email: String,
    pub subject: String,
    /// Unix seconds.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub author_time: i64,
}

/// Wire shape `{ version, commits }`, keyed by full SHA.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct BranchDetails {
    pub commits: BTreeMap<String, CommitSummary>,
}

/// Reads the commits named by `shas`. A SHA that is malformed, unknown or not
/// a commit is omitted; a repo that does not open gives an empty map.
pub fn read_commits(ctx: &QueryCtx, shas: &[String]) -> BTreeMap<String, CommitSummary> {
    let Ok(repo) = gix::open(ctx.root) else {
        return BTreeMap::new();
    };
    shas.iter()
        .filter_map(|sha| Some((sha.clone(), read_one(&repo, sha)?)))
        .collect()
}

fn read_one(repo: &gix::Repository, sha: &str) -> Option<CommitSummary> {
    let id = ObjectId::from_hex(sha.as_bytes()).ok()?;
    let commit = repo.find_object(id).ok()?.try_into_commit().ok()?;
    let author = commit.author().ok()?;
    let subject = commit.message().ok()?.summary().to_string();
    Some(CommitSummary {
        author_name: author.name.to_string(),
        author_email: author.email.to_string(),
        subject,
        author_time: author.seconds(),
    })
}
