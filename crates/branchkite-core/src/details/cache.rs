//! In-memory per-repo caches for the details queries; never persisted.

use std::collections::HashMap;

use crate::ids::RepoId;

/// `(base_commits, contributors)` keyed by the base tip they were counted at.
#[derive(Default)]
pub(crate) struct DetailsCache {
    stats: HashMap<RepoId, (String, (u64, u64))>,
}

impl DetailsCache {
    /// The cached counts when they were taken at exactly `tip`.
    pub(crate) fn stats(&self, id: RepoId, tip: &str) -> Option<(u64, u64)> {
        match self.stats.get(&id) {
            Some((t, counts)) if t == tip => Some(*counts),
            _ => None,
        }
    }

    pub(crate) fn put_stats(&mut self, id: RepoId, tip: String, counts: (u64, u64)) {
        self.stats.insert(id, (tip, counts));
    }

    /// Drops everything cached for `id`.
    pub(crate) fn forget(&mut self, id: RepoId) {
        self.stats.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_hit_only_for_same_tip() {
        let mut c = DetailsCache::default();
        c.put_stats(RepoId(1), "aaa".into(), (3, 1));
        assert_eq!(c.stats(RepoId(1), "aaa"), Some((3, 1)));
        assert_eq!(c.stats(RepoId(1), "bbb"), None);
        c.forget(RepoId(1));
        assert_eq!(c.stats(RepoId(1), "aaa"), None);
    }
}
