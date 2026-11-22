//! Merge into the active branch, conflict state and rebase continue / abort.

mod api;
pub mod conflict;
pub mod info;

pub use conflict::{conflict_file, parse_conflict, ConflictFile, ConflictLine, ConflictRegion};
pub use info::{operation_info, OperationInfo};

use crate::remote::{refuse_unmerged, run_op, OpError, OpKind, OpOpts};
use crate::runtime::RepoHandle;
use crate::snapshot::{Head, Operation, RepoData};
use crate::stash::stash_push;

/// Merges `branch` into the active branch (`git merge --no-edit`, so
/// `merge.ff` is honored), optionally stashing uncommitted changes first.
///
/// Refused (kind `Other`) during another operation, for the active branch
/// and while the index has unmerged entries.
pub async fn merge(
    h: &RepoHandle,
    data: &RepoData,
    branch: &str,
    stash_first: bool,
) -> Result<(), OpError> {
    if data.operation != Operation::None {
        return Err(OpError::other("A merge or rebase is in progress"));
    }
    let Head::Branch { name: active } = &data.head else {
        return Err(OpError::other("No active branch to merge into"));
    };
    if active == branch {
        return Err(OpError::other("Cannot merge a branch into itself"));
    }
    refuse_unmerged(h).await?;
    if stash_first {
        stash_push(h, active, "merge").await?;
    }
    run_op(
        h,
        OpKind::Merge,
        vec!["merge".into(), "--no-edit".into(), branch.into()],
        OpOpts::default(),
    )
    .await?;
    Ok(())
}

/// Continues a stopped rebase without opening an editor. Stopping again on
/// the next commit surfaces as `Conflicts`.
pub async fn continue_rebase(h: &RepoHandle, data: &RepoData) -> Result<(), OpError> {
    if data.operation != Operation::Rebase {
        return Err(OpError::other("No rebase is in progress"));
    }
    let opts = OpOpts {
        extra_env: vec![("GIT_EDITOR".into(), "true".into())],
        ..OpOpts::default()
    };
    run_op(
        h,
        OpKind::Other,
        vec![
            "-c".into(),
            "core.editor=true".into(),
            "rebase".into(),
            "--continue".into(),
        ],
        opts,
    )
    .await?;
    Ok(())
}

/// Aborts a merge or rebase; other operations are left to a terminal.
pub async fn abort(h: &RepoHandle, data: &RepoData) -> Result<(), OpError> {
    let sub = match data.operation {
        Operation::Merge => "merge",
        Operation::Rebase => "rebase",
        Operation::CherryPick | Operation::Revert | Operation::None => {
            return Err(OpError::other("Finish or abort it in a terminal"));
        }
    };
    run_op(
        h,
        OpKind::Other,
        vec![sub.into(), "--abort".into()],
        OpOpts::default(),
    )
    .await?;
    Ok(())
}
