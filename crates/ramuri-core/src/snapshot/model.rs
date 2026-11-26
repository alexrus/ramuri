//! Snapshot data model (spec: Snapshot). camelCase on the wire; enums tagged by `kind`.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Everything the UI shows about one repo, as of one scan.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoData {
    pub head: Head,
    pub operation: Operation,
    pub base: Option<BaseInfo>,
    pub local_branches: Vec<LocalBranch>,
    pub remote_branches: Vec<RemoteBranch>,
    pub worktree: WorktreeCounts,
    pub stash_count: u32,
    /// Time of the newest `HEAD` reflog entry; `None` when there is no reflog.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub last_activity: Option<OffsetDateTime>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum Head {
    /// On a branch (short name, e.g. `main`).
    Branch { name: String },
    /// Detached at a commit (full hex SHA).
    Detached { sha: String },
    /// On a branch with no commits yet (short name).
    Unborn { name: String },
}

/// An operation in progress, as left in the git dir.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum Operation {
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct BaseInfo {
    /// Local branch name used as the base.
    pub name: String,
    pub source: BaseSource,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum BaseSource {
    Auto,
    Override,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct LocalBranch {
    pub name: String,
    pub tip_sha: String,
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub tip_time: OffsetDateTime,
    pub is_head: bool,
    pub upstream: Option<Upstream>,
    pub merged_into_base: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct Upstream {
    /// Full ref name, e.g. `refs/remotes/origin/main`.
    pub ref_name: String,
    pub ahead: u32,
    pub behind: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RemoteBranch {
    pub remote: String,
    pub name: String,
    pub tip_sha: String,
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub tip_time: OffsetDateTime,
    pub has_local: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct WorktreeCounts {
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicted: u32,
    pub lines_added: u32,
    pub lines_removed: u32,
    pub changed_paths: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wire_shape_is_camel_case_and_kind_tagged() {
        let data = RepoData {
            head: Head::Branch {
                name: "main".into(),
            },
            operation: Operation::CherryPick,
            base: Some(BaseInfo {
                name: "main".into(),
                source: BaseSource::Override,
            }),
            local_branches: vec![],
            remote_branches: vec![],
            worktree: WorktreeCounts::default(),
            stash_count: 0,
            last_activity: Some(OffsetDateTime::from_unix_timestamp(0).unwrap()),
        };
        let v = serde_json::to_value(&data).unwrap();
        assert_eq!(v["head"], json!({"kind": "branch", "name": "main"}));
        assert_eq!(v["operation"], json!({"kind": "cherryPick"}));
        assert_eq!(
            v["base"],
            json!({"name": "main", "source": {"kind": "override"}})
        );
        assert_eq!(v["worktree"]["changedPaths"], json!(0));
        assert_eq!(v["stashCount"], json!(0));
        assert_eq!(v["lastActivity"], json!("1970-01-01T00:00:00Z"));
        let back: RepoData = serde_json::from_value(v).unwrap();
        assert_eq!(back, data);
    }
}
