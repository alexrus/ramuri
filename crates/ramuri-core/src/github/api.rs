//! `Core` methods for GitHub (blocking, like the rest of the facade). Without
//! the service (no [`crate::CoreOptions::github`]) they return the signed-out
//! shape: `GhMissing`, empty lists, `Err(SignedOut)`.

use std::collections::BTreeMap;

use super::commit_checks::MAX_SHAS;
use super::links;
use super::model::{
    CreatePrBlocked, GitHubAuth, GitHubError, GitHubHealth, GitHubInterest, GitHubRepoStatus,
    OpenPrList, RemotePr, RemoteRef,
};
use crate::ids::RepoId;
use crate::providers::ChecksState;
use crate::runtime::Core;

impl Core {
    pub fn get_github_auth(&self) -> GitHubAuth {
        self.github().map_or(GitHubAuth::GhMissing, |gh| gh.auth())
    }

    /// Every known repo status, by repo id.
    pub fn get_github_statuses(&self) -> Vec<GitHubRepoStatus> {
        self.github().map(|gh| gh.statuses()).unwrap_or_default()
    }

    pub fn get_github_health(&self) -> GitHubHealth {
        self.github().map_or(
            GitHubHealth {
                last_success_at: None,
                last_error: None,
                paused_until: None,
            },
            |gh| gh.health(),
        )
    }

    /// Re-reads the token, then polls every polled repo.
    pub fn github_check_again(&self) {
        if let Some(gh) = self.github() {
            gh.check_again();
        }
    }

    /// Cached checks per SHA (at most 100); unknown SHAs read `None` and are
    /// fetched (a `CommitChecks` event follows).
    pub fn get_commit_checks(
        &self,
        id: RepoId,
        shas: Vec<String>,
    ) -> Result<BTreeMap<String, ChecksState>, GitHubError> {
        if shas.len() > MAX_SHAS {
            return Err(GitHubError::TooManyShas);
        }
        let gh = self.github().ok_or(GitHubError::SignedOut)?;
        gh.commit_checks(id, shas)
    }

    /// The cached open PR list; `None` before the first fetch.
    pub fn get_open_prs(&self, id: RepoId) -> Result<Option<OpenPrList>, GitHubError> {
        self.github().ok_or(GitHubError::SignedOut)?.open_prs(id)
    }

    /// PRs of remote branches, keyed `<remote>/<name>`.
    pub fn get_branch_prs(
        &self,
        id: RepoId,
        refs: Vec<RemoteRef>,
    ) -> Result<BTreeMap<String, Option<RemotePr>>, GitHubError> {
        let gh = self.github().ok_or(GitHubError::SignedOut)?.clone();
        self.block_on(async move { gh.branch_prs(id, refs).await })
    }

    pub fn set_github_interest(&self, id: RepoId, interest: GitHubInterest) {
        if let Some(gh) = self.github() {
            gh.set_interest(id, interest);
        }
    }

    pub fn clear_github_interest(&self, id: RepoId) {
        if let Some(gh) = self.github() {
            gh.clear_interest(id);
        }
    }

    /// The Create PR URL for `branch`; see [`links::create_pr_url`]. `Hidden`
    /// for an unknown repo, one without status or one not scanned yet.
    pub fn create_pr_url(&self, id: RepoId, branch: &str) -> Result<String, CreatePrBlocked> {
        let status = self
            .get_github_statuses()
            .into_iter()
            .find(|s| s.repo_id == id)
            .ok_or(CreatePrBlocked::Hidden)?;
        let data = self
            .handle(id)
            .and_then(|h| h.current().data)
            .ok_or(CreatePrBlocked::Hidden)?;
        links::create_pr_url(&status, &data, branch)
    }
}
