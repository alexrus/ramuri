//! Push a branch.

use crate::runtime::RepoHandle;
use crate::snapshot::RepoData;

use super::pull::branch_upstream;
use super::{run_op, OpError, OpKind, OpOpts};

/// Pushes `branch`. With an upstream it goes there (a differently named
/// upstream uses an explicit `refs/heads/<b>:<merge>` refspec); without one
/// it is pushed to `origin` with `-u`. Never forces.
pub async fn push(h: &RepoHandle, _data: &RepoData, branch: &str) -> Result<(), OpError> {
    let (remote, args): (String, Vec<std::ffi::OsString>) =
        if let Some((remote, merge)) = branch_upstream(h, branch).await? {
            let target = if merge == format!("refs/heads/{branch}") {
                branch.to_owned()
            } else {
                format!("refs/heads/{branch}:{merge}")
            };
            let args = vec![
                "push".into(),
                "--progress".into(),
                remote.clone().into(),
                target.into(),
            ];
            (remote, args)
        } else {
            if !remote_names(h).await?.iter().any(|r| r == "origin") {
                return Err(OpError::other("No origin remote"));
            }
            let args = vec![
                "push".into(),
                "--progress".into(),
                "-u".into(),
                "origin".into(),
                branch.into(),
            ];
            ("origin".to_owned(), args)
        };
    run_op(
        h,
        OpKind::Push,
        args,
        OpOpts {
            remote: Some(remote),
            ..OpOpts::default()
        },
    )
    .await?;
    Ok(())
}

/// Remote names, one per line of `git remote`.
pub(super) async fn remote_names(h: &RepoHandle) -> Result<Vec<String>, OpError> {
    let names = h
        .query(|ctx| {
            ctx.env.git_read(ctx.root).arg("remote").output().map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
        })
        .await?
        .value
        .map_err(|e| OpError::other(e.to_string()))?;
    Ok(names)
}
