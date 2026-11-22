//! Stashing uncommitted changes before a pull or merge.

use crate::remote::{run_op, OpError, OpKind, OpOpts};
use crate::runtime::RepoHandle;

/// `git stash push -u -m "BranchKite: <branch> before <purpose>"`
/// (`purpose`: `pull` or `merge`). Returns `true` when a stash was created:
/// `refs/stash` differs after the push (a clean tree makes git exit 0 without
/// stashing). Never pops or applies it.
pub async fn stash_push(h: &RepoHandle, branch: &str, purpose: &str) -> Result<bool, OpError> {
    let before = stash_tip(h).await?;
    let message = format!("BranchKite: {branch} before {purpose}");
    run_op(
        h,
        OpKind::Other,
        vec![
            "stash".into(),
            "push".into(),
            "-u".into(),
            "-m".into(),
            message.into(),
        ],
        OpOpts::default(),
    )
    .await?;
    let after = stash_tip(h).await?;
    Ok(after != before)
}

/// SHA of `refs/stash`, `None` without stashes.
async fn stash_tip(h: &RepoHandle) -> Result<Option<String>, OpError> {
    let tip = h
        .query(|ctx| {
            ctx.env
                .git_read(ctx.root)
                .args(["rev-parse", "-q", "--verify", "refs/stash"])
                .output()
                .map(|o| {
                    o.status
                        .success()
                        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                })
        })
        .await?
        .value
        .map_err(|e| OpError::other(e.to_string()))?;
    Ok(tip)
}
