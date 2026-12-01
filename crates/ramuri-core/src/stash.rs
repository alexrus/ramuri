//! Stashing uncommitted changes before a pull or merge.

use std::ffi::OsString;
use std::io;

use serde::{Deserialize, Serialize};

use crate::remote::{refuse_unmerged, run_op, GitErrorKind, OpError, OpKind, OpOpts};
use crate::runtime::runner::RunOpts;
use crate::runtime::{QueryCtx, RepoHandle, RunError};

/// One entry of `git stash list`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct StashEntry {
    /// `n` of `stash@{n}`; 0 is the newest.
    pub index: u32,
    pub sha: String,
    /// Stash message without the `On <branch>: ` prefix.
    pub message: String,
    /// Branch the stash was made on, when the subject says so.
    pub branch: Option<String>,
    /// Changed files, untracked ones included; `None` when git could not
    /// show this stash.
    pub file_count: Option<u32>,
    /// Commit time, unix seconds.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct StashList {
    pub stashes: Vec<StashEntry>,
}

/// Lists the stashes, newest first, with their file counts.
pub fn list_stashes(ctx: &QueryCtx) -> io::Result<StashList> {
    let out = ctx
        .env
        .git_read(ctx.root)
        .args(["stash", "list", "-z", "--format=%gd%x1f%H%x1f%ct%x1f%gs"])
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    let mut stashes = Vec::new();
    for record in String::from_utf8_lossy(&out.stdout).split('\0') {
        let mut f = record.trim_start_matches('\n').splitn(4, '\x1f');
        let (Some(gd), Some(sha), Some(ct), Some(subject)) =
            (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let Some(index) = gd
            .strip_prefix("stash@{")
            .and_then(|s| s.strip_suffix('}'))
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let (branch, message) = split_subject(subject);
        stashes.push(StashEntry {
            index,
            sha: sha.to_owned(),
            message,
            branch,
            file_count: file_count(ctx, index),
            created_at: ct.parse().unwrap_or(0),
        });
    }
    Ok(StashList { stashes })
}

/// `On <b>: <msg>` / `WIP on <b>: <rest>` -> `(Some(b), msg)`; else `(None, whole)`.
fn split_subject(subject: &str) -> (Option<String>, String) {
    let rest = subject
        .strip_prefix("On ")
        .or_else(|| subject.strip_prefix("WIP on "));
    match rest.and_then(|r| r.split_once(": ")) {
        Some(("(no branch)", message)) => (None, message.to_owned()),
        Some((branch, message)) => (Some(branch.to_owned()), message.to_owned()),
        None => (None, subject.to_owned()),
    }
}

/// `None` when `stash show` fails, so one bad entry cannot fail the list.
fn file_count(ctx: &QueryCtx, index: u32) -> Option<u32> {
    let out = ctx
        .env
        .git_read(ctx.root)
        .args([
            "stash",
            "show",
            "--name-only",
            "-z",
            "--include-untracked",
            &format!("stash@{{{index}}}"),
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        out.stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .count() as u32,
    )
}

/// `git stash apply <sha>` after checking `stash@{index}` is still `sha`. The
/// stash stays in the list. Conflicts return `Ok`: the `C` rows show them.
/// Refused (kind `Other`) while the index already has unmerged entries.
pub async fn apply(h: &RepoHandle, index: u32, sha: &str) -> Result<(), OpError> {
    check_sha(h, index, sha).await?;
    refuse_unmerged(h).await?;
    let res = run_op(
        h,
        OpKind::Other,
        vec!["stash".into(), "apply".into(), sha.into()],
        OpOpts::default(),
    )
    .await;
    match res {
        Ok(_) => Ok(()),
        Err(e) if e.kind == GitErrorKind::Conflicts => Ok(()),
        Err(mut e) if e.kind == GitErrorKind::LocalChanges => {
            e.message = "Commit or stash your changes first".into();
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// `git stash drop stash@{index}` after checking it is still `sha`. The
/// check runs again inside the write queue, so a stash pushed or dropped in
/// between cannot make the drop hit another entry.
pub async fn drop(h: &RepoHandle, index: u32, sha: &str) -> Result<(), OpError> {
    check_sha(h, index, sha).await?;
    let expected = sha.to_owned();
    let out = h
        .run_local_git(move |g| {
            let verify = g.git(
                ["rev-parse", "-q", "--verify", &spec(index)]
                    .map(OsString::from)
                    .to_vec(),
                &RunOpts::default(),
            )?;
            let found = String::from_utf8_lossy(&verify.stdout).trim().to_owned();
            if verify.exit_code != Some(0) || found != expected {
                return Err(io::Error::other("Stash list changed"));
            }
            g.git(
                ["stash", "drop", &spec(index)].map(OsString::from).to_vec(),
                &RunOpts::default(),
            )
        })
        .await
        .map_err(|e| match e {
            RunError::Local(e) => OpError::other(e.to_string()),
            e => e.into(),
        })?;
    if out.exit_code != Some(0) {
        return Err(OpError::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    Ok(())
}

fn spec(index: u32) -> String {
    format!("stash@{{{index}}}")
}

/// Fails with "Stash list changed" unless `stash@{index}` is `sha`.
async fn check_sha(h: &RepoHandle, index: u32, sha: &str) -> Result<(), OpError> {
    let found = h
        .query(move |ctx| {
            ctx.env
                .git_read(ctx.root)
                .args(["rev-parse", "-q", "--verify", &spec(index)])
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
    if found.as_deref() == Some(sha) {
        Ok(())
    } else {
        Err(OpError::other("Stash list changed"))
    }
}

/// `git stash push -u -m "Ramuri: <branch> before <purpose>"`
/// (`purpose`: `pull` or `merge`). Returns `true` when a stash was created:
/// `refs/stash` differs after the push (a clean tree makes git exit 0 without
/// stashing). Never pops or applies it.
pub async fn stash_push(h: &RepoHandle, branch: &str, purpose: &str) -> Result<bool, OpError> {
    let before = stash_tip(h).await?;
    let message = format!("Ramuri: {branch} before {purpose}");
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
