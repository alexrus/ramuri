//! Container provider fake: tests set the running flag and fire the callback.

use std::collections::BTreeSet;
use std::sync::Mutex;

use ramuri_core::docker::ContainerList;
use ramuri_core::providers::{ContainerChange, ContainerProvider};
use ramuri_core::RepoId;

type Callback = Box<dyn Fn(RepoId, ContainerChange) + Send + Sync>;

#[derive(Default)]
pub struct FakeContainers {
    running: Mutex<BTreeSet<RepoId>>,
    callbacks: Mutex<Vec<Callback>>,
    stopped: Mutex<Vec<RepoId>>,
}

impl FakeContainers {
    pub fn new() -> FakeContainers {
        FakeContainers::default()
    }

    /// Sets the running flag of `repo` (does not fire the callback).
    pub fn set_running(&self, repo: RepoId, running: bool) {
        let mut set = self.running.lock().unwrap();
        if running {
            set.insert(repo);
        } else {
            set.remove(&repo);
        }
    }

    /// Fires every `on_changed` callback with `(repo, change)`.
    pub fn fire(&self, repo: RepoId, change: ContainerChange) {
        for f in self.callbacks.lock().unwrap().iter() {
            f(repo, change);
        }
    }

    /// Repos passed to `stop_running`, oldest first.
    pub fn stopped(&self) -> Vec<RepoId> {
        self.stopped.lock().unwrap().clone()
    }
}

impl ContainerProvider for FakeContainers {
    fn list(&self) -> ContainerList {
        ContainerList::default()
    }

    fn running(&self, repo: RepoId) -> bool {
        self.running.lock().unwrap().contains(&repo)
    }

    fn running_labels(&self, _repo: RepoId) -> Vec<String> {
        Vec::new()
    }

    fn stop_running(&self, repo: RepoId) {
        self.stopped.lock().unwrap().push(repo);
        self.set_running(repo, false);
    }

    fn on_changed(&self, f: Box<dyn Fn(RepoId, ContainerChange) + Send + Sync>) {
        self.callbacks.lock().unwrap().push(f);
    }
}
