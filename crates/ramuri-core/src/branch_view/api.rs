//! Wire types of the branch view; each task adds its own here.

use crate::diff::{DiffSide, FileDiff, FileDiffResult};
use crate::ids::RepoId;
use crate::runtime::{Core, GitOutput, RunError, Versioned};

use super::commit::{commit_info, CommitInfo};
use super::diff_query::{commit_file_diff, file_diff};
use super::graph::{repo_graph, GraphScope, RepoGraphPage, GRAPH_PAGE};
use super::groups::FileGroupMatcher;
use super::history::{branch_history, history_input, BranchHistory};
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

    /// Grouped history of a local branch (`"HEAD"` while detached), one page;
    /// see [`branch_history`]. No snapshot data yet gives no groups.
    pub fn get_branch_history(
        &self,
        id: RepoId,
        branch: &str,
        cursor: Option<&str>,
    ) -> Result<Versioned<BranchHistory>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let snap = h.current();
        let Some(data) = snap.data else {
            return Ok(Versioned {
                version: snap.version,
                value: BranchHistory {
                    groups: Vec::new(),
                    next_cursor: None,
                },
            });
        };
        let input = history_input(&data, branch);
        let cursor = cursor.map(str::to_owned);
        let got =
            self.block_on(h.query(move |ctx| branch_history(ctx, &input, cursor.as_deref())))?;
        Ok(Versioned {
            version: got.version,
            value: got.value.map_err(RunError::Spawn)?,
        })
    }

    /// Message, authorship and changed files of one commit.
    pub fn get_commit(&self, id: RepoId, sha: &str) -> Result<CommitInfo, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let sha = sha.to_owned();
        let groups = FileGroupMatcher::new(&self.settings_now().file_groups);
        let got = self.block_on(h.query(move |ctx| commit_info(ctx, &sha, &groups)))?;
        got.value.map_err(RunError::Spawn)
    }

    /// One page of the repository commit graph; see [`repo_graph`].
    /// `tips == None` asks for the first page.
    pub fn get_repo_graph(
        &self,
        id: RepoId,
        scope: GraphScope,
        tips: Option<Vec<String>>,
        offset: u32,
    ) -> Result<RepoGraphPage, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let got = self.block_on(
            h.query(move |ctx| repo_graph(ctx, &scope, tips.as_deref(), offset, GRAPH_PAGE)),
        )?;
        got.value.map_err(RunError::Spawn)
    }
}
