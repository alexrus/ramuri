//! Pull the active branch, or fast-forward a non-active one.

use crate::runtime::{QueryCtx, RepoHandle};
use crate::settings::PullMode;
use crate::snapshot::{Head, Operation, RepoData};
use crate::stash::stash_push;

use super::{refuse_unmerged, run_op, OpError, OpKind, OpOpts};

/// Pulls `branch` from its upstream.
///
/// Refused (kind `Other`) during a merge / rebase, without an upstream and,
/// for the active branch, while the index has unmerged entries.
/// The active branch runs `git pull` in `mode` (optionally after stashing
/// uncommitted changes, which are never re-applied). Any other branch is
/// fast-forwarded with `git fetch <remote> <merge>:refs/heads/<branch>`;
/// git refuses a non-fast-forward (-> `Diverged`).
pub async fn pull(
    h: &RepoHandle,
    data: &RepoData,
    branch: &str,
    mode: PullMode,
    stash_first: bool,
) -> Result<(), OpError> {
    if data.operation != Operation::None {
        return Err(OpError::other("A merge or rebase is in progress"));
    }
    let Some((remote, merge)) = branch_upstream(h, branch).await? else {
        return Err(OpError::other("No upstream"));
    };
    let active = matches!(&data.head, Head::Branch { name } if name == branch);
    if active {
        refuse_unmerged(h).await?;
        if stash_first {
            stash_push(h, branch, "pull").await?;
        }
        let flag = match mode {
            PullMode::Merge => "--no-rebase",
            PullMode::Rebase => "--rebase",
        };
        let opts = OpOpts {
            remote: Some(remote),
            ..OpOpts::default()
        };
        run_op(
            h,
            OpKind::Pull,
            vec!["pull".into(), flag.into(), "--progress".into()],
            opts,
        )
        .await?;
    } else {
        let short = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
        let opts = OpOpts {
            upstream: Some(format!("{remote}/{short}")),
            remote: Some(remote.clone()),
            ..OpOpts::default()
        };
        let refspec = format!("{merge}:refs/heads/{branch}");
        run_op(
            h,
            OpKind::PullNonActive,
            vec![
                "fetch".into(),
                "--progress".into(),
                remote.into(),
                refspec.into(),
            ],
            opts,
        )
        .await?;
    }
    Ok(())
}

/// `(branch.<b>.remote, branch.<b>.merge)`; `None` without an upstream.
pub(super) async fn branch_upstream(
    h: &RepoHandle,
    branch: &str,
) -> Result<Option<(String, String)>, OpError> {
    let branch = branch.to_owned();
    let got = h
        .query(move |ctx| {
            let remote = config_get(ctx, &format!("branch.{branch}.remote"));
            let merge = config_get(ctx, &format!("branch.{branch}.merge"));
            remote.zip(merge)
        })
        .await?;
    Ok(got.value)
}

fn config_get(ctx: &QueryCtx, key: &str) -> Option<String> {
    let out = ctx
        .env
        .git_read(ctx.root)
        .args(["config", "--get", key])
        .output()
        .ok()?;
    let value = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !value.is_empty()).then_some(value)
}
