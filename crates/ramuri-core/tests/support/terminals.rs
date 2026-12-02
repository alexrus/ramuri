//! Terminal provider fake: tests set the running flag and fire the callback.

use std::collections::BTreeSet;
use std::sync::Mutex;

use ramuri_core::providers::{TerminalList, TerminalProvider};
use ramuri_core::RepoId;

type Callback = Box<dyn Fn(RepoId) + Send + Sync>;
type CloseHook = Box<dyn Fn(RepoId) + Send + Sync>;

#[derive(Default)]
pub struct FakeTerminals {
    running: Mutex<BTreeSet<RepoId>>,
    callbacks: Mutex<Vec<Callback>>,
    closed: Mutex<Vec<RepoId>>,
    on_close: Mutex<Option<CloseHook>>,
}

impl FakeTerminals {
    pub fn new() -> FakeTerminals {
        FakeTerminals::default()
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

    /// Fires every `on_running_changed` callback for `repo`.
    pub fn fire(&self, repo: RepoId) {
        for f in self.callbacks.lock().unwrap().iter() {
            f(repo);
        }
    }

    /// Repos passed to `close_terminals`, oldest first.
    pub fn closed(&self) -> Vec<RepoId> {
        self.closed.lock().unwrap().clone()
    }

    /// Runs `f` inside `close_terminals` (e.g. to record event order).
    pub fn set_on_close(&self, f: impl Fn(RepoId) + Send + Sync + 'static) {
        *self.on_close.lock().unwrap() = Some(Box::new(f));
    }
}

impl TerminalProvider for FakeTerminals {
    fn list(&self) -> TerminalList {
        TerminalList {
            rev: 0,
            terminals: vec![],
            last_id: 0,
        }
    }

    fn running(&self, repo: RepoId) -> bool {
        self.running.lock().unwrap().contains(&repo)
    }

    fn close_terminals(&self, repo: RepoId) {
        if let Some(f) = self.on_close.lock().unwrap().as_ref() {
            f(repo);
        }
        self.closed.lock().unwrap().push(repo);
        self.set_running(repo, false);
    }

    fn on_running_changed(&self, f: Box<dyn Fn(RepoId) + Send + Sync>) {
        self.callbacks.lock().unwrap().push(f);
    }
}
