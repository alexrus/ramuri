//! The selected repo's interest work, queued until a request slot is free.

use super::Service;
use crate::github::model::{GitHubError, RemoteRef};
use crate::github::work::BranchPrsReply;
use crate::ids::RepoId;

/// Work waiting for a free slot (polls are picked from the timers instead).
pub(super) enum Pending {
    /// Interest SHAs to ask, plus `extra` ones the handle asked for.
    Checks(RepoId, Vec<String>),
    OpenPrs(RepoId),
    BranchPrs(RepoId, Vec<RemoteRef>, BranchPrsReply),
}

impl Service {
    /// The interest SHAs (if selected) plus `extra`, not final yet.
    pub(super) fn checks_to_ask(&self, id: RepoId, extra: Vec<String>) -> Vec<String> {
        let mut shas: Vec<String> = self
            .repos
            .get(&id)
            .filter(|_| self.selected == Some(id))
            .and_then(|e| e.interest.as_ref())
            .and_then(|i| i.history.as_ref())
            .map(|h| h.shas.clone())
            .unwrap_or_default();
        for s in extra {
            if !shas.contains(&s) {
                shas.push(s);
            }
        }
        match self.read().checks.get(&id) {
            Some(c) => c.to_ask(&shas),
            None => shas,
        }
    }

    pub(super) fn fail_branch_prs(&mut self, e: GitHubError) {
        let pending = std::mem::take(&mut self.pending);
        for p in pending {
            match p {
                Pending::BranchPrs(_, _, reply) => {
                    let _ = reply.send(Err(e.clone()));
                }
                p => self.pending.push_back(p),
            }
        }
    }

    /// Queues the selected repo's interest work.
    pub(super) fn queue_interest(&mut self, id: RepoId) {
        if self.selected != Some(id) {
            return;
        }
        let Some(i) = self.repos.get(&id).and_then(|e| e.interest.clone()) else {
            return;
        };
        if i.history.is_some() {
            self.queue_checks(id, Vec::new());
        }
        if i.repo_details
            && !self
                .pending
                .iter()
                .any(|p| matches!(p, Pending::OpenPrs(p) if *p == id))
        {
            self.pending.push_back(Pending::OpenPrs(id));
        }
    }

    pub(super) fn queue_checks(&mut self, id: RepoId, shas: Vec<String>) {
        for p in self.pending.iter_mut() {
            if let Pending::Checks(pid, extra) = p {
                if *pid == id {
                    extra.extend(shas);
                    return;
                }
            }
        }
        self.pending.push_back(Pending::Checks(id, shas));
    }
}
