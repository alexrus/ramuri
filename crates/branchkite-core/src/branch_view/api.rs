//! Wire types of the branch view; each task adds its own here.

use crate::diff::{DiffSide, FileDiff, FileDiffResult};
use crate::ids::RepoId;
use crate::runtime::{Core, GitOutput, RunError, Versioned};

use super::diff_query::{commit_file_diff, file_diff};
use super::writes::{self, DiscardSide};

impl Core {
    /// Diff of one work-tree file; git failures surface as `RunError::Spawn`.
    pub fn get_file_diff(
        &self,
        id: RepoId,
        path: &str,
        orig_path: Option<&str>,
        side: DiffSide,
        full: bool,
    ) -> Result<Versioned<FileDiffResult>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let path = path.to_owned();
        let orig = orig_path.map(str::to_owned);
        let got =
            self.block_on(h.query(move |ctx| file_diff(ctx, &path, orig.as_deref(), side, full)))?;
        let diff = got.value.map_err(RunError::Spawn)?;
        Ok(Versioned {
            version: got.version,
            value: FileDiffResult { diff },
        })
    }

    /// Diff of one file in a commit (first parent; empty tree for a root).
    pub fn get_commit_file_diff(
        &self,
        id: RepoId,
        sha: &str,
        path: &str,
        orig_path: Option<&str>,
        full: bool,
    ) -> Result<FileDiff, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let (sha, path) = (sha.to_owned(), path.to_owned());
        let orig = orig_path.map(str::to_owned);
        let got = self.block_on(
            h.query(move |ctx| commit_file_diff(ctx, &sha, &path, orig.as_deref(), full)),
        )?;
        got.value.map_err(RunError::Spawn)
    }

    /// Stages whole files (see [`writes::stage`]).
    pub fn stage(&self, id: RepoId, paths: Vec<String>) -> Result<GitOutput, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.block_on(writes::stage(&h, paths))
    }

    /// Unstages whole files (see [`writes::unstage`]).
    pub fn unstage(&self, id: RepoId, paths: Vec<String>) -> Result<GitOutput, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.block_on(writes::unstage(&h, paths))
    }

    /// Discards one file; untracked and index-only files go to the Trash
    /// (see [`writes::discard`]).
    pub fn discard(
        &self,
        id: RepoId,
        path: String,
        orig_path: Option<String>,
        side: DiscardSide,
    ) -> Result<GitOutput, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.block_on(writes::discard(&h, path, orig_path, side, self.trash()))
    }

    /// Commits the index, or amends HEAD (see [`writes::commit`]).
    pub fn commit(&self, id: RepoId, message: String, amend: bool) -> Result<GitOutput, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        self.block_on(writes::commit(&h, message, amend))
    }
}
