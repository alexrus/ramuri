//! Switching and creating branches through the repo's write runner (spec:
//! Selection and switching, New branch).
//!
//! Safety rules: a tree dirtied after the UI judged it clean never carries
//! over silently (`Plain` re-checks right before queuing), and a failed
//! bring-along leaves the tree unchanged (`git switch` without `-m` refuses
//! instead of merging).

use std::ffi::OsString;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::queries::branch_name::valid_branch_name;
use crate::remote::{run_op, OpError, OpKind, OpOpts};
use crate::runtime::{GitOutput, JobKind, QueryCtx, RepoHandle, RunError, RunOpts};
use crate::snapshot::Operation;

/// What to do with uncommitted changes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum SwitchMode {
    /// Only on a clean tree; a dirty one is `SwitchError::Dirty`.
    Plain,
    /// `git stash push -u`, then switch.
    Stash,
    /// Plain `git switch`; git refuses when changes would be overwritten.
    BringAlong,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum SwitchError {
    #[error("the work tree has uncommitted changes")]
    Dirty,
    #[error("a merge, rebase, cherry-pick or revert is in progress")]
    OperationInProgress,
    /// git failed. `stashed` is the stash message when the changes were
    /// stashed before the failing switch (never auto-applied).
    #[error("{stderr}")]
    Git {
        stderr: String,
        stashed: Option<String>,
    },
}

impl SwitchError {
    fn git(stderr: impl Into<String>) -> SwitchError {
        SwitchError::Git {
            stderr: stderr.into(),
            stashed: None,
        }
    }
}

impl From<RunError> for SwitchError {
    fn from(err: RunError) -> SwitchError {
        SwitchError::git(err.to_string())
    }
}

/// What one query tells before a switch.
struct Preflight {
    operation_in_progress: bool,
    dirty: bool,
    /// Branch name, unborn name or 7-char SHA.
    current: String,
}

const OPERATION_MARKERS: [&str; 5] = [
    "MERGE_HEAD",
    "rebase-merge",
    "rebase-apply",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
];

fn preflight(ctx: &QueryCtx) -> io::Result<Preflight> {
    let operation_in_progress = OPERATION_MARKERS
        .iter()
        .any(|m| ctx.git_dir.join(m).exists());
    let status = read(ctx.env, ctx.root, &["status", "--porcelain", "-uall"])?;
    let dirty = !status.stdout.is_empty();
    let branch = read(
        ctx.env,
        ctx.root,
        &["symbolic-ref", "--short", "-q", "HEAD"],
    )?;
    let current = if branch.status.success() {
        String::from_utf8_lossy(&branch.stdout).trim().to_owned()
    } else {
        let sha = read(ctx.env, ctx.root, &["rev-parse", "HEAD"])?;
        String::from_utf8_lossy(&sha.stdout)
            .trim()
            .chars()
            .take(7)
            .collect()
    };
    Ok(Preflight {
        operation_in_progress,
        dirty,
        current,
    })
}

fn read(env: &crate::env::ProcEnv, root: &Path, args: &[&str]) -> io::Result<std::process::Output> {
    env.git_read(root).args(args).output()
}

/// Switches to the existing branch `name`.
pub async fn switch_branch(
    h: &RepoHandle,
    name: &str,
    mode: SwitchMode,
) -> Result<(), SwitchError> {
    require_valid(h, vec![name.to_owned()]).await?;
    let stashed = prepare(h, mode, true).await?;
    run_switch(h, vec!["switch".into(), name.into()], stashed).await
}

/// Checks out the remote branch `<remote>/<name>` as a tracking local
/// branch. `local_name == name`: `switch --track <remote>/<name>`;
/// otherwise `switch -c <local_name> --track <remote>/<name>`.
pub async fn checkout_remote(
    h: &RepoHandle,
    remote: &str,
    name: &str,
    local_name: &str,
    mode: SwitchMode,
) -> Result<(), SwitchError> {
    // `remote` only needs to not look like an option.
    if remote.starts_with('-') {
        return Err(SwitchError::git(INVALID_BRANCH_NAME));
    }
    require_valid(h, vec![name.to_owned(), local_name.to_owned()]).await?;
    let stashed = prepare(h, mode, true).await?;
    let remote_ref = format!("{remote}/{name}");
    let mut args: Vec<OsString> = vec!["switch".into()];
    if local_name != name {
        args.extend(["-c".into(), local_name.into()]);
    }
    args.extend(["--track".into(), remote_ref.into()]);
    run_switch(h, args, stashed).await
}

/// Creates `name` and switches to it. `from = None`: from the active
/// branch, changes come along (mode ignored). `from = Some(x)`: `mode`
/// decides what happens to uncommitted changes, then `switch -c name x`.
pub async fn create_branch(
    h: &RepoHandle,
    name: &str,
    from: Option<&str>,
    mode: SwitchMode,
) -> Result<(), SwitchError> {
    // `from` may be a sha or `origin/x`; it only must not look like an option.
    if from.is_some_and(|f| f.starts_with('-')) {
        return Err(SwitchError::git(INVALID_BRANCH_NAME));
    }
    require_valid(h, vec![name.to_owned()]).await?;
    let stashed = prepare(h, mode, from.is_some()).await?;
    let mut args: Vec<OsString> = vec!["switch".into(), "-c".into(), name.into()];
    if let Some(from) = from {
        args.push(from.into());
    }
    run_switch(h, args, stashed).await
}

const INVALID_BRANCH_NAME: &str = "Invalid branch name";

/// Refuses names git would read as options or reject, before anything is
/// stashed or written.
async fn require_valid(h: &RepoHandle, names: Vec<String>) -> Result<(), SwitchError> {
    let valid = h
        .query(move |ctx| -> io::Result<bool> {
            for name in &names {
                if !valid_branch_name(ctx, name)? {
                    return Ok(false);
                }
            }
            Ok(true)
        })
        .await?
        .value
        .map_err(|e| SwitchError::git(e.to_string()))?;
    if valid {
        Ok(())
    } else {
        Err(SwitchError::git(INVALID_BRANCH_NAME))
    }
}

/// Refuses during an operation, then applies `mode` to the uncommitted
/// changes. Returns the stash message when something was stashed. With
/// `apply_mode = false` only the operation check runs.
async fn prepare(
    h: &RepoHandle,
    mode: SwitchMode,
    apply_mode: bool,
) -> Result<Option<String>, SwitchError> {
    if !matches!(
        h.current().data.map(|d| d.operation),
        None | Some(Operation::None)
    ) {
        return Err(SwitchError::OperationInProgress);
    }
    // Read right before the write is queued; the snapshot may be stale.
    let pre = h
        .query(preflight)
        .await?
        .value
        .map_err(|e| SwitchError::git(e.to_string()))?;
    if pre.operation_in_progress {
        return Err(SwitchError::OperationInProgress);
    }
    if !apply_mode {
        return Ok(None);
    }
    match mode {
        SwitchMode::BringAlong => Ok(None),
        SwitchMode::Plain if pre.dirty => Err(SwitchError::Dirty),
        SwitchMode::Plain => Ok(None),
        SwitchMode::Stash => {
            let message = format!("Ramuri: {} before switch", pre.current);
            let out = write(
                h,
                vec![
                    "stash".into(),
                    "push".into(),
                    "-u".into(),
                    "-m".into(),
                    message.clone().into(),
                ],
            )
            .await?;
            if !succeeded(&out) {
                return Err(SwitchError::git(stderr_of(&out)));
            }
            // A clean tree makes git exit 0 without creating a stash.
            let nothing = String::from_utf8_lossy(&out.stdout).contains("No local changes");
            Ok((!nothing).then_some(message))
        }
    }
}

async fn run_switch(
    h: &RepoHandle,
    args: Vec<OsString>,
    stashed: Option<String>,
) -> Result<(), SwitchError> {
    let out = match write(h, args).await {
        Ok(out) => out,
        Err(err) => {
            return Err(SwitchError::Git {
                stderr: err.to_string(),
                stashed,
            })
        }
    };
    if succeeded(&out) {
        Ok(())
    } else {
        Err(SwitchError::Git {
            stderr: stderr_of(&out),
            stashed,
        })
    }
}

async fn write(h: &RepoHandle, args: Vec<OsString>) -> Result<GitOutput, RunError> {
    let (_id, done) = h.run_git(
        args,
        RunOpts {
            kind: JobKind::Other,
            ..RunOpts::default()
        },
    );
    done.await
}

fn succeeded(out: &GitOutput) -> bool {
    out.exit_code == Some(0) && !out.cancelled && !out.timed_out
}

fn stderr_of(out: &GitOutput) -> String {
    let text = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if !text.is_empty() {
        text
    } else if out.cancelled {
        "cancelled".to_owned()
    } else if out.timed_out {
        "timed out".to_owned()
    } else {
        format!("git exited with {:?}", out.exit_code)
    }
}

/// What deleting a branch would lose.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct DeleteImpact {
    /// Commits reachable from the branch only (not from the base or any remote).
    pub lost_commits: u32,
    pub merged_into_base: bool,
    pub origin_exists: bool,
}

/// Outcome of a delete; the local delete succeeded when this is returned.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct DeleteResult {
    /// Set when `also_remote` and the remote delete failed.
    pub remote_error: Option<OpError>,
}

fn ref_exists(ctx: &QueryCtx, name: &str) -> io::Result<bool> {
    Ok(
        read(ctx.env, ctx.root, &["show-ref", "--verify", "-q", name])?
            .status
            .success(),
    )
}

/// Counts the commits only `branch` holds: not in the base (local or
/// `origin`) nor any remote-tracking ref. With `also_remote`,
/// `origin/<branch>` does not count as a safe copy, as it goes too.
pub fn delete_impact(
    ctx: &QueryCtx,
    branch: &str,
    base: Option<&str>,
    also_remote: bool,
) -> io::Result<u32> {
    let mut args: Vec<String> = vec![
        "rev-list".into(),
        "--count".into(),
        format!("refs/heads/{branch}"),
        "--not".into(),
    ];
    if let Some(base) = base {
        for r in [
            format!("refs/heads/{base}"),
            format!("refs/remotes/origin/{base}"),
        ] {
            if ref_exists(ctx, &r)? {
                args.push(r);
            }
        }
    }
    if also_remote {
        args.push(
            // Relative to `refs/remotes/`, as git requires for `--remotes`.
            format!("--exclude=origin/{branch}"),
        );
    }
    args.push("--remotes".into());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = read(ctx.env, ctx.root, &args)?;
    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .map_err(io::Error::other)
}

/// Deletes the local `branch` (`branch -D`), then `origin`'s copy when
/// `also_remote`. A failing remote delete is reported, not an error.
pub async fn delete_branch(
    h: &RepoHandle,
    branch: &str,
    also_remote: bool,
) -> Result<DeleteResult, OpError> {
    let Some(data) = h.current().data else {
        return Err(OpError::other("Repository not loaded yet"));
    };
    if matches!(&data.head, crate::snapshot::Head::Branch { name } if name == branch) {
        return Err(OpError::other("Can't delete the checked-out branch"));
    }
    if data.base.as_ref().is_some_and(|b| b.name == branch) {
        return Err(OpError::other("Can't delete the base branch"));
    }
    run_op(
        h,
        OpKind::Other,
        vec!["branch".into(), "-D".into(), branch.into()],
        OpOpts::default(),
    )
    .await?;
    let mut result = DeleteResult { remote_error: None };
    if also_remote {
        // `Push`: an unrelated unmerged index must not turn a network or
        // auth failure into `Conflicts`.
        result.remote_error = run_op(
            h,
            OpKind::Push,
            vec![
                "push".into(),
                "--progress".into(),
                "origin".into(),
                "--delete".into(),
                branch.into(),
            ],
            OpOpts {
                remote: Some("origin".into()),
                ..OpOpts::default()
            },
        )
        .await
        .err();
    }
    Ok(result)
}

/// Renames the local `branch` to `new_name` (`branch -m`, never `-M`).
/// Local only: the upstream config is kept, so the branch keeps tracking
/// its old remote branch.
pub async fn rename_branch(h: &RepoHandle, branch: &str, new_name: &str) -> Result<(), OpError> {
    let Some(data) = h.current().data else {
        return Err(OpError::other("Repository not loaded yet"));
    };
    if !matches!(data.operation, Operation::None) {
        return Err(OpError::other(
            "A merge, rebase, cherry-pick or revert is in progress",
        ));
    }
    run_op(
        h,
        OpKind::Other,
        vec!["branch".into(), "-m".into(), branch.into(), new_name.into()],
        OpOpts::default(),
    )
    .await?;
    Ok(())
}
