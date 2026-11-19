//! Event sink that records every `CoreEvent` and lets tests wait for one.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use branchkite_core::runtime::{CoreEvent, EventSink, RepoSnapshot};
use branchkite_core::RepoId;

#[derive(Default)]
pub struct RecordingSink {
    events: Mutex<Vec<CoreEvent>>,
    changed: Condvar,
}

impl RecordingSink {
    pub fn new() -> RecordingSink {
        RecordingSink::default()
    }

    /// All events recorded so far, oldest first.
    pub fn events(&self) -> Vec<CoreEvent> {
        self.events.lock().unwrap().clone()
    }

    /// Snapshots emitted for `repo_id`, oldest first.
    pub fn snapshots(&self, repo_id: RepoId) -> Vec<RepoSnapshot> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                CoreEvent::RepoSnapshot(s) if s.repo_id == repo_id => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    /// Number of events recorded so far; pass it to [`Self::wait_for_after`].
    pub fn len(&self) -> usize {
        self.events.lock().unwrap().len()
    }

    /// Returns the first event matching `pred` in the whole history (events recorded
    /// before this call included), waiting for new ones. Panics after `timeout`.
    pub fn wait_for(&self, pred: impl Fn(&CoreEvent) -> bool, timeout: Duration) -> CoreEvent {
        self.wait_for_after(0, pred, timeout)
    }

    /// Like [`Self::wait_for`], but only matches events at index >= `start`
    /// (e.g. `start = sink.len()` taken before triggering an action).
    pub fn wait_for_after(
        &self,
        start: usize,
        pred: impl Fn(&CoreEvent) -> bool,
        timeout: Duration,
    ) -> CoreEvent {
        let deadline = Instant::now() + timeout;
        let mut events = self.events.lock().unwrap();
        loop {
            if let Some(e) = events.iter().skip(start).find(|e| pred(e)) {
                return e.clone();
            }
            let now = Instant::now();
            if now >= deadline {
                panic!(
                    "timed out after {timeout:?} waiting for event at index >= {start}; got {events:#?}"
                );
            }
            events = self.changed.wait_timeout(events, deadline - now).unwrap().0;
        }
    }
}

impl EventSink for RecordingSink {
    fn emit(&self, e: CoreEvent) {
        self.events.lock().unwrap().push(e);
        self.changed.notify_all();
    }
}
