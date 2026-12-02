//! What ties the GitHub service to the running core: the event tee that feeds
//! it finished git jobs, and the [`GitHubHost`] over `Weak<Inner>`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use tokio::sync::mpsc;

use super::merged;
use super::model::BranchGitHub;
use super::remote::read_remote_urls;
use super::service::{GitHubHost, GitSignal, PollTarget};
use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::runtime::clock::BoxFuture;
use crate::runtime::core::Inner;
use crate::runtime::events::{CoreEvent, EventSink, JobPhase};

/// Sends finished git jobs and published snapshots (with data) to the
/// service, then passes every event on.
pub struct GitHubTee {
    pub inner: Arc<dyn EventSink>,
    pub tx: mpsc::UnboundedSender<GitSignal>,
}

impl EventSink for GitHubTee {
    fn emit(&self, e: CoreEvent) {
        // The service may have stopped; the event still goes on.
        match &e {
            CoreEvent::GitJob(job) if matches!(job.phase, JobPhase::Finished { .. }) => {
                let _ = self.tx.send(GitSignal::Job(job.clone()));
            }
            CoreEvent::RepoSnapshot(s) if s.data.is_some() => {
                let _ = self.tx.send(GitSignal::Snapshot(s.repo_id));
            }
            _ => {}
        }
        self.inner.emit(e);
    }
}

/// The host over the running core. Weak: the service never keeps it alive.
pub(crate) struct CoreGitHubHost(pub(crate) Weak<Inner>);

impl GitHubHost for CoreGitHubHost {
    fn targets(&self) -> Vec<PollTarget> {
        self.0
            .upgrade()
            .map(|inner| inner.github_targets())
            .unwrap_or_default()
    }

    fn poll_owner(&self, id: RepoId) -> RepoId {
        self.0.upgrade().map_or(id, |inner| inner.poll_owner(id))
    }

    fn interval_min(&self) -> u32 {
        self.0
            .upgrade()
            .map_or(0, |inner| inner.auto_fetch_interval())
    }

    fn env(&self) -> ProcEnv {
        match self.0.upgrade() {
            Some(inner) => inner.env().clone(),
            // Only reachable while the core is dropping: nothing runs then.
            None => ProcEnv {
                path: Default::default(),
                shell: PathBuf::new(),
                git: PathBuf::new(),
            },
        }
    }

    fn data_dir(&self) -> PathBuf {
        self.0
            .upgrade()
            .map(|inner| inner.data_dir().to_path_buf())
            .unwrap_or_default()
    }

    fn remote_urls(&self, id: RepoId) -> BoxFuture<Option<BTreeMap<String, String>>> {
        let handle = self.0.upgrade().and_then(|inner| inner.repo_handle(id));
        Box::pin(async move {
            let h = handle?;
            // A git failure (already logged) is "unknown", not "no remote".
            h.query(read_remote_urls).await.ok()?.value.ok()
        })
    }

    fn apply_merged(
        &self,
        id: RepoId,
        branches: BTreeMap<String, BranchGitHub>,
    ) -> BoxFuture<BTreeMap<String, BranchGitHub>> {
        let handle = self.0.upgrade().and_then(|inner| inner.repo_handle(id));
        Box::pin(async move {
            let Some(h) = handle else {
                return branches;
            };
            let Some(data) = h.current().data else {
                return branches;
            };
            let fallback = branches.clone();
            h.query(move |ctx| {
                let mut b = branches;
                merged::apply_merged(ctx, &data, &mut b);
                b
            })
            .await
            .map_or(fallback, |v| v.value)
        })
    }
}
