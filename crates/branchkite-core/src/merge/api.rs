//! `Core` methods for merge, conflict state and rebase continue / abort.

use crate::ids::RepoId;
use crate::remote::OpError;
use crate::runtime::{Core, RunError, Versioned};

use super::info::{operation_info, rebase_branch};
use super::{abort, conflict_file, continue_rebase, merge, ConflictFile, OperationInfo};

impl Core {
    /// Merges `branch` into the active branch; see [`merge::merge`].
    pub fn merge_into_active(
        &self,
        id: RepoId,
        branch: &str,
        stash_first: bool,
    ) -> Result<(), OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let Some(data) = h.current().data else {
            return Err(OpError::other("Repository not loaded yet"));
        };
        self.block_on(merge(&h, &data, branch, stash_first))
    }

    /// Continues a stopped rebase; see [`continue_rebase`].
    pub fn continue_rebase(&self, id: RepoId) -> Result<(), OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let Some(data) = h.current().data else {
            return Err(OpError::other("Repository not loaded yet"));
        };
        self.block_on(continue_rebase(&h, &data))
    }

    /// Aborts the merge or rebase in progress; see [`abort`].
    pub fn abort_operation(&self, id: RepoId) -> Result<(), OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let Some(data) = h.current().data else {
            return Err(OpError::other("Repository not loaded yet"));
        };
        self.block_on(abort(&h, &data))
    }

    /// State of the operation in the latest snapshot (kind `None` without one).
    pub fn get_operation_info(&self, id: RepoId) -> Result<Versioned<OperationInfo>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let data = h.current().data;
        let got = self.block_on(h.query(move |ctx| {
            let Some(data) = data else {
                return operation_info(ctx, &crate::snapshot::Operation::None, None);
            };
            // During a rebase HEAD is detached: use the rebased branch.
            let branch = match &data.head {
                crate::snapshot::Head::Branch { name } => Some(name.clone()),
                _ => rebase_branch(ctx.git_dir),
            };
            let upstream_tip = branch.and_then(|b| upstream_tip(&data, &b));
            operation_info(ctx, &data.operation, upstream_tip)
        }))?;
        Ok(Versioned {
            version: got.version,
            value: got.value.map_err(RunError::Spawn)?,
        })
    }

    /// Parsed conflict markers of the work-tree file `path`.
    pub fn get_conflict_file(
        &self,
        id: RepoId,
        path: &str,
    ) -> Result<Versioned<ConflictFile>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let path = path.to_owned();
        let got = self.block_on(h.query(move |ctx| conflict_file(ctx, &path)))?;
        Ok(Versioned {
            version: got.version,
            value: got.value.map_err(RunError::Spawn)?,
        })
    }
}

/// `(short upstream name, tip sha)` of local `branch`'s upstream.
fn upstream_tip(data: &crate::snapshot::RepoData, branch: &str) -> Option<(String, String)> {
    let up = data
        .local_branches
        .iter()
        .find(|b| b.name == branch)?
        .upstream
        .as_ref()?;
    let short = up.ref_name.strip_prefix("refs/remotes/")?;
    let tip = data
        .remote_branches
        .iter()
        .find(|r| format!("{}/{}", r.remote, r.name) == short)?;
    Some((short.to_owned(), tip.tip_sha.clone()))
}
