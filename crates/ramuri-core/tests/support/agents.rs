//! Agent provider fake: tests set the active flag, which fires the callbacks.

use std::collections::BTreeSet;
use std::sync::Mutex;

use ramuri_core::agents::AgentList;
use ramuri_core::providers::AgentProvider;
use ramuri_core::RepoId;

type Callback = Box<dyn Fn(RepoId) + Send + Sync>;

#[derive(Default)]
pub struct FakeAgents {
    active: Mutex<BTreeSet<RepoId>>,
    callbacks: Mutex<Vec<Callback>>,
}

impl FakeAgents {
    pub fn new() -> FakeAgents {
        FakeAgents::default()
    }

    /// Sets the active flag of `repo` and fires every `on_active_changed` callback.
    pub fn set_active(&self, repo: RepoId, active: bool) {
        {
            let mut set = self.active.lock().unwrap();
            if active {
                set.insert(repo);
            } else {
                set.remove(&repo);
            }
        }
        for f in self.callbacks.lock().unwrap().iter() {
            f(repo);
        }
    }
}

impl AgentProvider for FakeAgents {
    fn list(&self) -> AgentList {
        AgentList::default()
    }

    fn active(&self, repo: RepoId) -> bool {
        self.active.lock().unwrap().contains(&repo)
    }

    fn on_active_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>) {
        self.callbacks.lock().unwrap().push(f);
    }
}
