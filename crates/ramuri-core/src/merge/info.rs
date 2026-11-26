//! What the conflict banner shows about the operation in progress.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::runtime::QueryCtx;
use crate::snapshot::Operation;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct OperationInfo {
    pub kind: Operation,
    /// Merge: the branch being merged, else a short SHA.
    pub their_name: Option<String>,
    /// Rebase: the branch being rebased.
    pub branch: Option<String>,
    /// Rebase: what it is rebased onto (a branch name, else a short SHA).
    pub onto_name: Option<String>,
    /// Merge: `MERGE_MSG` without comment lines.
    pub merge_message: Option<String>,
    /// Distinct unmerged paths.
    pub conflicted: u32,
}

/// Reads the state of `op` from the git dir. `upstream_tip` is the
/// `(short name, sha)` of the rebased branch's upstream, used to name `onto`.
pub fn operation_info(
    ctx: &QueryCtx,
    op: &Operation,
    upstream_tip: Option<(String, String)>,
) -> io::Result<OperationInfo> {
    let mut info = OperationInfo {
        kind: op.clone(),
        their_name: None,
        branch: None,
        onto_name: None,
        merge_message: None,
        conflicted: conflicted_count(ctx)?,
    };
    match op {
        Operation::Merge => {
            let msg = read_opt(&ctx.git_dir.join("MERGE_MSG"));
            let named = msg
                .as_deref()
                .and_then(|m| merge_their_name(m.lines().next()?));
            info.their_name = named
                .or_else(|| read_opt(&ctx.git_dir.join("MERGE_HEAD")).map(|s| short(s.trim())));
            info.merge_message = msg.map(|m| {
                m.lines()
                    .filter(|l| !l.starts_with('#'))
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_owned()
            });
        }
        Operation::Rebase => {
            if let Some(dir) = rebase_dir(ctx.git_dir) {
                info.branch = read_opt(&dir.join("head-name"))
                    .and_then(|s| s.trim().strip_prefix("refs/heads/").map(str::to_owned));
                if let Some(onto) = read_opt(&dir.join("onto")) {
                    info.onto_name = Some(onto_name(ctx, onto.trim(), upstream_tip));
                }
            }
        }
        _ => {}
    }
    Ok(info)
}

/// The branch a stopped rebase is rebasing (`None` when detached / unknown).
pub(super) fn rebase_branch(git_dir: &Path) -> Option<String> {
    let dir = rebase_dir(git_dir)?;
    read_opt(&dir.join("head-name"))?
        .trim()
        .strip_prefix("refs/heads/")
        .map(str::to_owned)
}

fn rebase_dir(git_dir: &Path) -> Option<std::path::PathBuf> {
    ["rebase-merge", "rebase-apply"]
        .iter()
        .map(|d| git_dir.join(d))
        .find(|d| d.is_dir())
}

fn read_opt(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}

/// `<name>` of `Merge branch '<name>'` / `Merge remote-tracking branch '<name>'`.
fn merge_their_name(first_line: &str) -> Option<String> {
    let rest = first_line.strip_prefix("Merge ")?;
    let rest = rest.strip_prefix("remote-tracking ").unwrap_or(rest);
    let rest = rest.strip_prefix("branch '")?;
    let end = rest.find('\'')?;
    Some(rest[..end].to_owned())
}

fn onto_name(ctx: &QueryCtx, onto: &str, upstream_tip: Option<(String, String)>) -> String {
    if let Some((name, sha)) = upstream_tip {
        if sha == onto {
            return name;
        }
    }
    let named = ctx
        .env
        .git_read(ctx.root)
        .args([
            "for-each-ref",
            "--points-at",
            onto,
            "--format=%(refname:short)",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_owned)
        })
        .filter(|s| !s.is_empty());
    named.unwrap_or_else(|| short(onto))
}

fn conflicted_count(ctx: &QueryCtx) -> io::Result<u32> {
    let out = ctx
        .env
        .git_read(ctx.root)
        .args(["ls-files", "-u", "-z"])
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    let mut paths: Vec<&[u8]> = out
        .stdout
        .split(|b| *b == 0)
        .filter(|e| !e.is_empty())
        // "<mode> <sha> <stage>\t<path>"
        .filter_map(|e| e.splitn(2, |b| *b == b'\t').nth(1))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    Ok(paths.len() as u32)
}
