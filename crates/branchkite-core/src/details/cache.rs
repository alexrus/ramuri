//! In-memory per-repo caches for the details queries; never persisted.

use std::collections::{BTreeMap, HashMap};

use crate::ids::RepoId;

use super::commits::CommitSummary;

/// `(base_commits, contributors)` keyed by the base tip they were counted at.
#[derive(Default)]
pub(crate) struct DetailsCache {
    stats: HashMap<RepoId, (String, (u64, u64))>,
    /// Commits are immutable, so entries never go stale.
    commits: HashMap<RepoId, BTreeMap<String, CommitSummary>>,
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

    /// The SHAs of `shas` not cached yet, in input order.
    pub(crate) fn commits_missing(&self, id: RepoId, shas: &[String]) -> Vec<String> {
        let have = self.commits.get(&id);
        shas.iter()
            .filter(|s| !have.is_some_and(|m| m.contains_key(*s)))
            .cloned()
            .collect()
    }

    pub(crate) fn put_commits(&mut self, id: RepoId, new: BTreeMap<String, CommitSummary>) {
        self.commits.entry(id).or_default().extend(new);
    }

    /// The cached summaries among `shas`.
    pub(crate) fn commits(&self, id: RepoId, shas: &[String]) -> BTreeMap<String, CommitSummary> {
        let Some(have) = self.commits.get(&id) else {
            return BTreeMap::new();
        };
        shas.iter()
            .filter_map(|s| have.get(s).map(|c| (s.clone(), c.clone())))
            .collect()
    }

    /// Drops everything cached for `id`.
    pub(crate) fn forget(&mut self, id: RepoId) {
        self.stats.remove(&id);
        self.commits.remove(&id);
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

    #[test]
    fn commits_missing_lists_only_uncached() {
        let mut c = DetailsCache::default();
        let cs = CommitSummary {
            author_name: "n".into(),
            author_email: "e".into(),
            subject: "s".into(),
            author_time: 1,
        };
        c.put_commits(RepoId(1), BTreeMap::from([("a".to_string(), cs)]));
        let ab = ["a".to_string(), "b".to_string()];
        assert_eq!(c.commits_missing(RepoId(1), &ab), vec!["b".to_string()]);
        assert_eq!(c.commits(RepoId(1), &ab).len(), 1);
        c.forget(RepoId(1));
        assert_eq!(c.commits_missing(RepoId(1), &ab), ab.to_vec());
    }
}
