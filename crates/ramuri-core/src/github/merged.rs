//! Merged-PR detection: a branch counts as merged when its tip is contained in
//! the head commit of its merged PR.

use std::collections::BTreeMap;

use super::model::{BranchGitHub, BranchPr, PrState};
use crate::runtime::QueryCtx;
use crate::snapshot::RepoData;

fn git_ok(ctx: &QueryCtx, args: &[&str]) -> bool {
    ctx.env
        .git_read(ctx.root)
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// True when `tip` is contained in the merged PR's head. A tip that is a child
/// of the head (commits after the merge) is not merged. A head object absent
/// locally falls back to SHA equality.
pub fn is_merged(ctx: &QueryCtx, tip: &str, pr: Option<&BranchPr>, has_open: bool) -> bool {
    if has_open {
        return false;
    }
    let Some(pr) = pr.filter(|p| p.state == PrState::Merged) else {
        return false;
    };
    if tip == pr.head_sha {
        return true;
    }
    let head = format!("{}^{{commit}}", pr.head_sha);
    let tip = format!("{tip}^{{commit}}");
    if !git_ok(ctx, &["cat-file", "-e", &head]) {
        return false;
    }
    git_ok(ctx, &["merge-base", "--is-ancestor", &tip, &head])
}

/// Sets `merged` of every entry from the branch's current tip. A branch absent
/// from `data` is not merged.
pub fn apply_merged(
    ctx: &QueryCtx,
    data: &RepoData,
    branches: &mut BTreeMap<String, BranchGitHub>,
) {
    for (name, entry) in branches.iter_mut() {
        entry.merged = data
            .local_branches
            .iter()
            .find(|b| &b.name == name)
            .is_some_and(|b| is_merged(ctx, &b.tip_sha, entry.pr.as_ref(), false));
    }
}
