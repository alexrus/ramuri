//! `Core` methods for the details queries (blocking, like the rest of the facade).

use std::collections::HashSet;

use crate::ids::RepoId;
use crate::runtime::{Core, RunError, Versioned};

use super::commits::{read_commits, BranchDetails};
use super::stats::{read_stats, RepoStats, StatsError};

/// Most SHAs one `get_branch_details` call reads.
const MAX_SHAS: usize = 500;

impl Core {
    /// Repo stats on the base branch (see [`read_stats`]). Base commit and
    /// contributor counts are cached per base tip.
    pub fn get_repo_stats(&self, id: RepoId) -> Result<Versioned<RepoStats>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let base = h.current().data.and_then(|d| {
            let name = d.base?.name;
            let tip = d
                .local_branches
                .iter()
                .find(|b| b.name == name)?
                .tip_sha
                .clone();
            Some((name, tip))
        });
        let cached = base
            .as_ref()
            .and_then(|(_, tip)| self.details_cache().stats(id, tip));
        let base_name = base.as_ref().map(|(n, _)| n.clone());
        let got =
            self.block_on(h.query(move |ctx| read_stats(ctx, base_name.as_deref(), cached)))?;
        let stats = got.value.map_err(|e| match e {
            StatsError::Spawn(e) => RunError::Spawn(e),
            StatsError::Git(m) => RunError::GitFailed(m),
        })?;
        if cached.is_none() {
            if let (Some((_, tip)), Some(c), Some(n)) =
                (base, stats.contributors, stats.base_commits)
            {
                self.details_cache().put_stats(id, tip, (n, c));
            }
        }
        Ok(Versioned {
            version: got.version,
            value: stats,
        })
    }

    /// Commit summaries for `shas`, read once per SHA and cached (commits are
    /// immutable). Unknown or non-commit SHAs are absent from the result. At
    /// most 500 SHAs are considered per call.
    pub fn get_branch_details(
        &self,
        id: RepoId,
        mut shas: Vec<String>,
    ) -> Result<Versioned<BranchDetails>, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        // First-seen order, so duplicates cannot crowd real SHAs out of the cap.
        let mut seen = HashSet::new();
        shas.retain(|s| seen.insert(s.clone()));
        shas.truncate(MAX_SHAS);
        let missing = self.details_cache().commits_missing(id, &shas);
        let version = if missing.is_empty() {
            h.current().version
        } else {
            let got = self.block_on(h.query(move |ctx| read_commits(ctx, &missing)))?;
            self.details_cache().put_commits(id, got.value, &shas);
            got.version
        };
        let commits = self.details_cache().commits(id, &shas);
        Ok(Versioned {
            version,
            value: BranchDetails { commits },
        })
    }
}
