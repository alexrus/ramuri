//! `Core` methods for the details queries (blocking, like the rest of the facade).

use crate::ids::RepoId;
use crate::runtime::{Core, RunError, Versioned};

use super::stats::{read_stats, RepoStats};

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
        let stats = got.value.map_err(RunError::Spawn)?;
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
}
