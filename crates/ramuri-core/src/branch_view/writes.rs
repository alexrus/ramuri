//! Branch-view writes: stage, unstage, discard and commit. Each runs through
//! the repo's write queue; the panel updates from the post-write snapshot.
//!
//! Paths are literal: they go NUL-joined on stdin
//! (`--pathspec-from-file=- --pathspec-file-nul`) with
//! `GIT_LITERAL_PATHSPECS=1`, so `a*.txt`, `:x` or `-rf` name exactly that
//! file. Discard never deletes a file outright: untracked and index-only
//! files go to the Trash.

use std::ffi::OsString;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::runtime::{GitOutput, JobKind, QueryCtx, RepoHandle, RunError, RunOpts, TrashFn};

use super::git;

/// Which list a discard comes from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum DiscardSide {
    /// Work-tree changes (`restore`; untracked files go to the Trash).
    Changes,
    /// The whole file back to HEAD, index and work tree.
    Staged,
}

const CONFLICTED: &str = "Conflicted files can't be discarded";

/// Options of a write that reads its pathspecs from stdin.
fn pathspec_opts(paths: &[String]) -> RunOpts {
    let mut stdin = Vec::new();
    for p in paths {
        stdin.extend_from_slice(p.as_bytes());
        stdin.push(0);
    }
    RunOpts {
        kind: JobKind::Other,
        stdin: Some(stdin),
        env: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
        ..RunOpts::default()
    }
}

/// `git <args> --pathspec-from-file=- --pathspec-file-nul` on `paths`.
async fn with_paths(
    h: &RepoHandle,
    args: &[&str],
    paths: &[String],
) -> Result<GitOutput, RunError> {
    h.run_git(pathspec_argv(args), pathspec_opts(paths)).1.await
}

/// `git <args> --pathspec-from-file=- --pathspec-file-nul`.
fn pathspec_argv(args: &[&str]) -> Vec<OsString> {
    let mut argv: Vec<OsString> = args.iter().map(OsString::from).collect();
    argv.push("--pathspec-from-file=-".into());
    argv.push("--pathspec-file-nul".into());
    argv
}

/// Runs a read on the repo's query path; git failures become `RunError::Spawn`.
async fn query<T: Send + 'static>(
    h: &RepoHandle,
    f: impl FnOnce(&QueryCtx) -> io::Result<T> + Send + 'static,
) -> Result<T, RunError> {
    h.query(f).await?.value.map_err(RunError::Spawn)
}

/// Stages whole files (`git add`).
pub async fn stage(h: &RepoHandle, paths: Vec<String>) -> Result<GitOutput, RunError> {
    with_paths(h, &["add"], &paths).await
}

/// Unstages whole files: `restore --staged`, or `rm --cached` on an unborn
/// branch (`-f` only skips the up-to-date check; `--cached` never touches
/// the work tree). For a rename pass both the new and the original path.
pub async fn unstage(h: &RepoHandle, paths: Vec<String>) -> Result<GitOutput, RunError> {
    if query(h, git::head_exists).await? {
        with_paths(h, &["restore", "--staged"], &paths).await
    } else {
        with_paths(h, &["rm", "--cached", "-f", "-q"], &paths).await
    }
}

/// How the path shows in `git status --porcelain=v2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Untracked,
    Conflicted,
    /// Tracked change, or no entry at all (clean or unknown path).
    Other,
}

fn status_entry(ctx: &QueryCtx, path: &str) -> io::Result<Entry> {
    let out = git::read(
        ctx,
        &[
            "status".as_ref(),
            "--porcelain=v2".as_ref(),
            "-z".as_ref(),
            "--untracked-files=all".as_ref(),
            "--".as_ref(),
            path.as_ref(),
        ],
    )?;
    Ok(match out.first() {
        Some(b'?') => Entry::Untracked,
        Some(b'u') => Entry::Conflicted,
        _ => Entry::Other,
    })
}

/// Discards one file. Changes: `restore` from the index; an untracked file
/// goes to the Trash. Staged: a path in HEAD is restored from HEAD in index
/// and work tree; a path not in HEAD (index-only add, or a rename's new
/// path) is removed from the index and moved to the Trash, and a rename's
/// original path is restored from HEAD. Conflicted paths are refused.
pub async fn discard(
    h: &RepoHandle,
    path: String,
    orig_path: Option<String>,
    side: DiscardSide,
    trash: TrashFn,
) -> Result<GitOutput, RunError> {
    let entry = {
        let path = path.clone();
        query(h, move |ctx| status_entry(ctx, &path)).await?
    };
    if entry == Entry::Conflicted {
        return Err(RunError::Refused(CONFLICTED.to_owned()));
    }
    match side {
        DiscardSide::Changes if entry == Entry::Untracked => to_trash(h, path, trash).await,
        DiscardSide::Changes => with_paths(h, &["restore"], &[path]).await,
        DiscardSide::Staged => {
            let in_head = {
                let path = path.clone();
                query(h, move |ctx| git::in_head(ctx, &path)).await?
            };
            if in_head {
                return restore_from_head(h, path).await;
            }
            // One queued job for all three steps, so no other write can land
            // between them; a failing `rm --cached` leaves the file untouched.
            h.run_local_git(move |g| {
                let out = g.git(
                    pathspec_argv(&["rm", "--cached", "-f", "-q"]),
                    &pathspec_opts(std::slice::from_ref(&path)),
                )?;
                if out.exit_code != Some(0) {
                    return Ok(out);
                }
                trash_file(g.root(), &path, &trash)?;
                match orig_path {
                    Some(orig) => g.git(
                        pathspec_argv(&["restore", "--source=HEAD", "--staged", "--worktree"]),
                        &pathspec_opts(&[orig]),
                    ),
                    None => Ok(GitOutput {
                        exit_code: Some(0),
                        ..GitOutput::default()
                    }),
                }
            })
            .await
        }
    }
}

/// `restore --source=HEAD --staged --worktree` on one path.
async fn restore_from_head(h: &RepoHandle, path: String) -> Result<GitOutput, RunError> {
    with_paths(
        h,
        &["restore", "--source=HEAD", "--staged", "--worktree"],
        &[path],
    )
    .await
}

/// Moves `root/path` to the Trash; a file already gone is not an error.
fn trash_file(root: &Path, path: &str, trash: &TrashFn) -> io::Result<()> {
    let file = root.join(path);
    match file.symlink_metadata() {
        Ok(_) => trash(&file),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Moves `root/path` to the Trash as a queued local write. A file already
/// gone (e.g. added, then deleted from the work tree) is not an error; any
/// other metadata error is (`RunError::Local`).
async fn to_trash(h: &RepoHandle, path: String, trash: TrashFn) -> Result<GitOutput, RunError> {
    h.run_local(move |root| trash_file(root, &path, &trash))
        .await?;
    Ok(GitOutput {
        exit_code: Some(0),
        ..GitOutput::default()
    })
}

/// `git commit [--amend] -F -` with `message` on stdin. Hooks and signing
/// run as configured; a non-zero exit comes back with its stderr.
pub async fn commit(h: &RepoHandle, message: String, amend: bool) -> Result<GitOutput, RunError> {
    let mut args: Vec<OsString> = vec!["commit".into()];
    if amend {
        args.push("--amend".into());
    }
    args.extend(["-F".into(), "-".into()]);
    let opts = RunOpts {
        kind: JobKind::Other,
        stdin: Some(message.into_bytes()),
        ..RunOpts::default()
    };
    h.run_git(args, opts).1.await
}
