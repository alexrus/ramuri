//! Repo scan: reads HEAD, the operation in progress, the base branch, local and remote
//! branches (see `branches.rs`), work-tree counts and stashes (see `worktree.rs`) and the
//! HEAD reflog.
//! All reads are lock-free (gix reads refs and files directly; no index refresh; CLI reads go
//! through `ProcEnv::git_read`, which adds `--no-optional-locks`).

use std::path::{Path, PathBuf};

use time::{OffsetDateTime, UtcOffset};

use super::branches::{scan_local_branches, scan_remote_branches};
use super::linked::list_linked_worktrees;
use super::model::{BaseInfo, BaseSource, Head, Operation, RepoData};
use super::worktree::{scan_worktree, stash_count};
use crate::env::ProcEnv;

/// Why a scan produced no data. 1b maps these to the snapshot `status`.
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// The repo root no longer exists.
    #[error("repository folder is missing")]
    Missing,
    /// The root exists but cannot be opened as a repository.
    #[error("repository cannot be opened: {0}")]
    Unreadable(String),
    /// A read failed after opening (e.g. a ref changed mid-scan); retrying may succeed.
    #[error("scan failed: {0}")]
    Transient(String),
}

/// Scan the repo whose work-tree root is `root`. `base_override` is the user's chosen base
/// branch; it is used only when that local branch exists.
pub fn scan_repo(
    env: &ProcEnv,
    root: &Path,
    base_override: Option<&str>,
) -> Result<RepoData, ScanError> {
    // `try_exists` keeps permission errors (e.g. macOS privacy prompts denied) distinct
    // from a folder that is really gone.
    match root.try_exists() {
        Ok(true) => {}
        Ok(false) => return Err(ScanError::Missing),
        Err(e) => return Err(ScanError::Unreadable(e.to_string())),
    }
    let repo = gix::open(root).map_err(|e| ScanError::Unreadable(e.to_string()))?;

    let head = read_head(&repo)?;
    let linked_worktrees = list_linked_worktrees(env, &repo, root)?;
    let base = resolve_base(&repo, base_override);
    let local_branches =
        scan_local_branches(env, &repo, root, &head, base.as_ref(), &linked_worktrees)?;
    let remote_branches = scan_remote_branches(&repo, &local_branches)?;
    // Linked worktrees nested inside this checkout would show up as untracked; leave them out.
    let exclude: Vec<PathBuf> = linked_worktrees
        .iter()
        .filter_map(|w| w.root.strip_prefix(root).ok())
        .filter(|rel| !rel.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    let worktree = scan_worktree(env, &repo, root, &head, &exclude)?;
    let stash_count = stash_count(env, &repo, root)?;

    Ok(RepoData {
        head,
        operation: detect_operation(repo.git_dir()),
        base,
        local_branches,
        remote_branches,
        worktree,
        stash_count,
        linked_worktrees,
        last_activity: last_activity(&repo),
    })
}

fn read_head(repo: &gix::Repository) -> Result<Head, ScanError> {
    let head = repo
        .head()
        .map_err(|e| ScanError::Transient(e.to_string()))?;
    // gix 0.91 made `Head::kind` private; the public accessors cover the same three cases.
    Ok(match head.referent_name() {
        Some(name) if head.is_unborn() => Head::Unborn {
            name: name.shorten().to_string(),
        },
        Some(name) => Head::Branch {
            name: name.shorten().to_string(),
        },
        None => Head::Detached {
            sha: head.id().map(|id| id.to_string()).unwrap_or_default(),
        },
    })
}

/// Operation markers in the (per-worktree) git dir. A rebase is checked first because
/// `rebase --rebase-merges` can leave `MERGE_HEAD` behind while it is stopped.
fn detect_operation(git_dir: &Path) -> Operation {
    if git_dir.join("rebase-merge").is_dir() || git_dir.join("rebase-apply").is_dir() {
        Operation::Rebase
    } else if git_dir.join("MERGE_HEAD").is_file() {
        Operation::Merge
    } else if git_dir.join("CHERRY_PICK_HEAD").is_file() {
        Operation::CherryPick
    } else if git_dir.join("REVERT_HEAD").is_file() {
        Operation::Revert
    } else {
        Operation::None
    }
}

/// Override if that local branch exists; else `main`, `master`, then the local branch named
/// like the target of `refs/remotes/origin/HEAD`.
fn resolve_base(repo: &gix::Repository, base_override: Option<&str>) -> Option<BaseInfo> {
    let base = |name: &str, source| {
        Some(BaseInfo {
            name: name.to_string(),
            source,
        })
    };
    if let Some(name) = base_override.filter(|n| local_branch_exists(repo, n)) {
        return base(name, BaseSource::Override);
    }
    if let Some(name) = ["main", "master"]
        .into_iter()
        .find(|n| local_branch_exists(repo, n))
    {
        return base(name, BaseSource::Auto);
    }
    let origin_head = repo
        .try_find_reference("refs/remotes/origin/HEAD")
        .ok()
        .flatten()?;
    let gix::refs::TargetRef::Symbolic(target) = origin_head.target() else {
        return None;
    };
    let name = target
        .as_bstr()
        .to_string()
        .strip_prefix("refs/remotes/origin/")?
        .to_string();
    if local_branch_exists(repo, &name) {
        base(&name, BaseSource::Auto)
    } else {
        None
    }
}

fn local_branch_exists(repo: &gix::Repository, name: &str) -> bool {
    matches!(
        repo.try_find_reference(format!("refs/heads/{name}").as_str()),
        Ok(Some(_))
    )
}

/// Time of the newest entry in the HEAD reflog (per-worktree `logs/HEAD`); `None` if absent.
fn last_activity(repo: &gix::Repository) -> Option<OffsetDateTime> {
    let head = repo.head().ok()?;
    let mut platform = head.log_iter();
    let newest = platform.rev().ok()??.find_map(Result::ok)?;
    to_datetime(newest.signature.time)
}

pub(super) fn to_datetime(time: gix::date::Time) -> Option<OffsetDateTime> {
    let offset = UtcOffset::from_whole_seconds(time.offset).unwrap_or(UtcOffset::UTC);
    Some(
        OffsetDateTime::from_unix_timestamp(time.seconds)
            .ok()?
            .to_offset(offset),
    )
}

pub(super) fn transient(e: impl std::fmt::Display) -> ScanError {
    ScanError::Transient(e.to_string())
}
