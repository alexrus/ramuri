//! `Core` methods for remote operations (blocking, like the rest of the facade).

use crate::ids::RepoId;
use crate::runtime::{Core, RunError};

use super::{pull, push, OpError};

impl Core {
    /// Fetches all remotes of the repo and records `lastFetch` (manual).
    pub fn fetch_repo(&self, id: RepoId) -> Result<(), OpError> {
        let inner = self.inner().clone();
        self.block_on(async move { inner.fetch(id, false).await })
    }

    /// Pulls `branch` (merge or rebase per settings); see [`pull::pull`].
    pub fn pull_branch(&self, id: RepoId, branch: &str, stash_first: bool) -> Result<(), OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let mode = self.settings_now().pull_mode;
        let Some(data) = h.current().data else {
            return Err(OpError::other("Repository not loaded yet"));
        };
        self.block_on(pull::pull(&h, &data, branch, mode, stash_first))
    }

    /// Pushes `branch`; see [`push::push`].
    pub fn push_branch(&self, id: RepoId, branch: &str) -> Result<(), OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let Some(data) = h.current().data else {
            return Err(OpError::other("Repository not loaded yet"));
        };
        self.block_on(push::push(&h, &data, branch))
    }

    /// The repo's remote names (`git remote`).
    pub fn get_remote_names(&self, id: RepoId) -> Result<Vec<String>, OpError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.block_on(push::remote_names(&h))
    }
}
