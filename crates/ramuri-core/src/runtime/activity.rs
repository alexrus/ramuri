//! Activity service (spec 2: Activity rule): one task owns every repo's
//! activity inputs, runs the pure rule on each change and keeps a single
//! timer on the nearest moment a time-based reason expires.
//!
//! Inputs reach it through [`ActivityTee`], an [`EventSink`] that wraps the
//! app's sink: it forwards snapshots, repo state, settings and repo list
//! changes to the service and passes every event on unchanged. Terminal flag
//! changes come from [`TerminalProvider::on_running_changed`], container
//! changes from [`ContainerProvider::on_changed`], wakes from
//! the core's wake broadcast.
//!
//! Plan's calls: before a repo's first snapshot with data, its last activity
//! is `RepoState.watcher_activity_at` (no flash into Inactive at startup).
//! While a snapshot has `status = Error` the repo is frozen: inputs are still
//! recorded but nothing is recomputed until a non-error snapshot arrives,
//! except a RepoState change of `manual_activated_at` / `manual_deactivated_at`
//! (user intent wins). Timer, window, wake and terminal changes do not move
//! a frozen repo.
//! Every `Active -> Inactive` transition calls
//! [`TerminalProvider::close_idle_terminals`] for the repo (spec 6).
//! The timer is re-armed when its deadline changes and on every wake (the
//! monotonic clock does not advance while the machine sleeps).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::AbortHandle;

use crate::activity::{compute_activity, ActivityInputs, RepoActivity};
use crate::ids::RepoId;
use crate::providers::{ContainerChange, ContainerProvider, TerminalProvider};
use crate::repo_state::RepoState;
use crate::runtime::actor::lock;
use crate::runtime::clock::{BoxFuture, Clock};
use crate::runtime::events::{CoreEvent, EventSink, RepoSnapshot, SnapshotStatus};

/// Capacity of the activity broadcast; a lagging subscriber misses changes
/// and should re-read [`ActivityHandle::get_all`].
const ACTIVITY_CHANNEL_CAPACITY: usize = 256;

/// Activity of one repo, as sent in the `repo-activity` event.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoActivityEntry {
    pub repo_id: RepoId,
    pub activity: RepoActivity,
}

enum Msg {
    Snapshot(RepoSnapshot),
    State(RepoId, RepoState),
    Window(u32),
    Repos(Vec<RepoId>),
    Terminal(RepoId),
    Container(RepoId, ContainerChange),
    Sync(oneshot::Sender<()>),
}

/// Read side of the service. Cheap to clone.
#[derive(Clone)]
pub struct ActivityHandle {
    tx: mpsc::UnboundedSender<Msg>,
    published: Arc<Mutex<BTreeMap<RepoId, RepoActivity>>>,
    events: broadcast::Sender<RepoActivityEntry>,
    task: AbortHandle,
}

impl ActivityHandle {
    /// Every known repo's activity, by id.
    pub fn get_all(&self) -> Vec<RepoActivityEntry> {
        lock(&self.published)
            .iter()
            .map(|(id, a)| RepoActivityEntry {
                repo_id: *id,
                activity: a.clone(),
            })
            .collect()
    }

    pub fn get(&self, id: RepoId) -> Option<RepoActivity> {
        lock(&self.published).get(&id).cloned()
    }

    /// Every activity change, after it is visible through [`Self::get`].
    pub fn subscribe(&self) -> broadcast::Receiver<RepoActivityEntry> {
        self.events.subscribe()
    }

    /// Resolves once the service handled every input sent before this call
    /// (and any timer or wake already due). For tests.
    pub async fn settled(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Sync(tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// Stops the service task.
    pub(crate) fn stop(&self) {
        self.task.abort();
    }
}

/// [`EventSink`] wrapper: feeds the service, then passes every event on.
pub struct ActivityTee {
    inner: Arc<dyn EventSink>,
    tx: mpsc::UnboundedSender<Msg>,
}

impl EventSink for ActivityTee {
    fn emit(&self, e: CoreEvent) {
        let msg = match &e {
            CoreEvent::RepoSnapshot(s) => Some(Msg::Snapshot(s.clone())),
            CoreEvent::RepoStateChanged { repo_id, state } => {
                Some(Msg::State(*repo_id, state.clone()))
            }
            CoreEvent::SettingsChanged(s) => Some(Msg::Window(s.activity_window_days)),
            CoreEvent::ReposChanged(list) => Some(Msg::Repos(list.iter().map(|r| r.id).collect())),
            // Added repos get their entry from the `RepoStateChanged` that
            // `add_repos` sends first.
            _ => None,
        };
        if let Some(msg) = msg {
            // Closed only after the service stopped (shutdown).
            let _ = self.tx.send(msg);
        }
        self.inner.emit(e);
    }
}

pub struct ActivityService;

impl ActivityService {
    /// Computes every repo's initial activity (visible at once through the
    /// handle, not emitted) and spawns the service task on the current
    /// tokio runtime. `inner_sink` gets `RepoActivity` events and, through
    /// the returned tee, every other event.
    pub fn spawn(
        clock: Arc<dyn Clock>,
        inner_sink: Arc<dyn EventSink>,
        terminals: Arc<dyn TerminalProvider>,
        containers: Arc<dyn ContainerProvider>,
        initial: Vec<(RepoId, RepoState, Option<RepoSnapshot>)>,
        window_days: u32,
        wake: broadcast::Receiver<()>,
    ) -> (ActivityHandle, ActivityTee) {
        let (tx, rx) = mpsc::unbounded_channel();
        let events = broadcast::channel(ACTIVITY_CHANNEL_CAPACITY).0;
        let published = Arc::new(Mutex::new(BTreeMap::new()));

        let now = clock.now();
        let mut entries = BTreeMap::new();
        for (id, state, snapshot) in initial {
            let mut entry = RepoEntry::new(&state, terminals.running(id), containers.running(id));
            if let Some(s) = &snapshot {
                entry.frozen = is_error(s);
                if let Some(data) = &s.data {
                    entry.inputs.last_activity = data.last_activity;
                    entry.has_data = true;
                }
            }
            entry.last = compute_activity(&entry.inputs, now, window_days);
            entry.due = next_change(&entry.inputs, now, window_days);
            lock(&published).insert(id, entry.last.clone());
            entries.insert(id, entry);
        }

        // Weak: the provider outlives nothing it should keep alive.
        let weak = tx.downgrade();
        terminals.on_running_changed(Box::new(move |id| {
            if let Some(tx) = weak.upgrade() {
                let _ = tx.send(Msg::Terminal(id));
            }
        }));

        let weak = tx.downgrade();
        containers.on_changed(Box::new(move |id, change| {
            if let Some(tx) = weak.upgrade() {
                let _ = tx.send(Msg::Container(id, change));
            }
        }));

        let service = Service {
            clock,
            sink: inner_sink.clone(),
            terminals,
            containers,
            entries,
            window_days,
            published: published.clone(),
            events: events.clone(),
        };
        let task = tokio::spawn(service.run(rx, wake)).abort_handle();
        let handle = ActivityHandle {
            tx: tx.clone(),
            published,
            events,
            task,
        };
        let tee = ActivityTee {
            inner: inner_sink,
            tx,
        };
        (handle, tee)
    }
}

struct RepoEntry {
    inputs: ActivityInputs,
    /// A snapshot with data was seen: `last_activity` comes from it.
    has_data: bool,
    /// The last snapshot is an error: activity stays at `last`.
    frozen: bool,
    last: RepoActivity,
    /// When a time-based reason expires next, as of the last recompute.
    due: Option<OffsetDateTime>,
}

impl RepoEntry {
    fn new(state: &RepoState, terminal_running: bool, container_running: bool) -> RepoEntry {
        RepoEntry {
            inputs: ActivityInputs {
                last_activity: state.watcher_activity_at,
                manual_activated_at: state.manual_activated_at,
                manual_deactivated_at: state.manual_deactivated_at,
                terminal_running,
                container_running,
                container_started_at: None,
            },
            has_data: false,
            frozen: false,
            last: RepoActivity::Inactive,
            due: None,
        }
    }
}

struct Service {
    clock: Arc<dyn Clock>,
    sink: Arc<dyn EventSink>,
    terminals: Arc<dyn TerminalProvider>,
    containers: Arc<dyn ContainerProvider>,
    entries: BTreeMap<RepoId, RepoEntry>,
    window_days: u32,
    published: Arc<Mutex<BTreeMap<RepoId, RepoActivity>>>,
    events: broadcast::Sender<RepoActivityEntry>,
}

impl Service {
    async fn run(
        mut self,
        mut rx: mpsc::UnboundedReceiver<Msg>,
        mut wake: broadcast::Receiver<()>,
    ) {
        let mut wake_open = true;
        let mut armed: Option<(OffsetDateTime, BoxFuture<()>)> = None;
        loop {
            let deadline = self.next_deadline();
            if armed.as_ref().map(|(t, _)| *t) != deadline {
                armed = deadline.map(|t| (t, self.clock.sleep_until(t)));
            }
            let timer = async {
                match armed.as_mut() {
                    Some((_, f)) => f.await,
                    None => std::future::pending().await,
                }
            };
            // Biased: a due timer or wake is handled before later inputs, so
            // `settled` after `advance` / a wake sees its effect.
            tokio::select! {
                biased;
                () = timer => {
                    armed = None;
                    self.recompute_all();
                }
                w = wake.recv(), if wake_open => match w {
                    Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => {
                        // A relative (monotonic) sleep did not count the
                        // suspend: drop it so the loop re-arms from `now`.
                        armed = None;
                        self.recompute_all();
                    }
                    Err(broadcast::error::RecvError::Closed) => wake_open = false,
                },
                m = rx.recv() => match m {
                    Some(m) => self.handle(m),
                    None => break,
                },
            }
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Snapshot(s) => {
                let id = s.repo_id;
                let created = self.ensure(id);
                let entry = self.entries.get_mut(&id).expect("ensured");
                if is_error(&s) {
                    entry.frozen = true;
                } else {
                    entry.frozen = false;
                    if let Some(data) = &s.data {
                        entry.inputs.last_activity = data.last_activity;
                        entry.has_data = true;
                    }
                }
                self.recompute(id, created);
            }
            Msg::State(id, state) => {
                let created = self.ensure(id);
                let entry = self.entries.get_mut(&id).expect("ensured");
                // A manual Activate / Deactivate wins over an error freeze.
                let manual_changed = entry.inputs.manual_activated_at != state.manual_activated_at
                    || entry.inputs.manual_deactivated_at != state.manual_deactivated_at;
                entry.inputs.manual_activated_at = state.manual_activated_at;
                entry.inputs.manual_deactivated_at = state.manual_deactivated_at;
                if !entry.has_data {
                    entry.inputs.last_activity = state.watcher_activity_at;
                }
                self.recompute_with(id, created, manual_changed);
            }
            Msg::Window(days) => {
                if days != self.window_days {
                    self.window_days = days;
                    self.recompute_all();
                }
            }
            Msg::Repos(ids) => {
                self.entries.retain(|id, _| ids.contains(id));
                lock(&self.published).retain(|id, _| ids.contains(id));
            }
            Msg::Terminal(id) => {
                let running = self.terminals.running(id);
                if let Some(entry) = self.entries.get_mut(&id) {
                    entry.inputs.terminal_running = running;
                    self.recompute(id, false);
                }
            }
            Msg::Container(id, change) => {
                let now = self.clock.now();
                let running = self.containers.running(id);
                if let Some(entry) = self.entries.get_mut(&id) {
                    match change {
                        ContainerChange::Running => entry.inputs.container_running = running,
                        ContainerChange::Started => entry.inputs.container_started_at = Some(now),
                    }
                    self.recompute(id, false);
                }
            }
            Msg::Sync(tx) => {
                let _ = tx.send(());
            }
        }
    }

    /// Adds an entry for an unknown repo; true when it did.
    fn ensure(&mut self, id: RepoId) -> bool {
        if self.entries.contains_key(&id) {
            return false;
        }
        let terminal_running = self.terminals.running(id);
        let container_running = self.containers.running(id);
        self.entries.insert(
            id,
            RepoEntry::new(&RepoState::default(), terminal_running, container_running),
        );
        true
    }

    /// Recomputes one repo; emits when the value changed (or `announce`:
    /// a new repo's first value). A frozen repo keeps its value.
    fn recompute(&mut self, id: RepoId, announce: bool) {
        self.recompute_with(id, announce, false);
    }

    /// [`Self::recompute`]; `thaw` also recomputes a frozen repo (it stays
    /// frozen for every other input).
    fn recompute_with(&mut self, id: RepoId, announce: bool, thaw: bool) {
        let now = self.clock.now();
        let window_days = self.window_days;
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if !entry.frozen || thaw {
            entry.due = next_change(&entry.inputs, now, window_days);
            let next = compute_activity(&entry.inputs, now, window_days);
            if next == entry.last && !announce {
                return;
            }
            // An inactive repo has no card to show its terminals (spec 6:
            // goes inactive by expiry). A running terminal keeps the repo
            // active; one whose command started too recently to count as
            // running is kept too (only idle / dead ones close). A
            // Deactivate already closed everything, so this is a no-op then.
            let closes =
                matches!(entry.last, RepoActivity::Active { .. }) && next == RepoActivity::Inactive;
            entry.last = next;
            if closes {
                self.terminals.close_idle_terminals(id);
            }
        } else if !announce {
            return;
        }
        let activity = entry.last.clone();
        self.publish(RepoActivityEntry {
            repo_id: id,
            activity,
        });
    }

    fn recompute_all(&mut self) {
        let ids: Vec<RepoId> = self.entries.keys().copied().collect();
        for id in ids {
            self.recompute(id, false);
        }
    }

    fn publish(&self, entry: RepoActivityEntry) {
        lock(&self.published).insert(entry.repo_id, entry.activity.clone());
        self.sink.emit(CoreEvent::RepoActivity(entry.clone()));
        // No subscriber is fine.
        let _ = self.events.send(entry);
    }

    /// The nearest `due` of a non-frozen repo. It may already be past (the
    /// task ran late): the timer then fires at once.
    fn next_deadline(&self) -> Option<OffsetDateTime> {
        self.entries
            .values()
            .filter(|e| !e.frozen)
            .filter_map(|e| e.due)
            .min()
    }
}

/// The first moment after `now` a time-based reason expires, even while a
/// terminal keeps the repo active (so its reasons stay accurate).
fn next_change(
    inputs: &ActivityInputs,
    now: OffsetDateTime,
    window_days: u32,
) -> Option<OffsetDateTime> {
    let window = Duration::days(i64::from(window_days));
    [inputs.last_activity, inputs.manual_activated_at]
        .into_iter()
        .flatten()
        .map(|t| t + window)
        .filter(|end| *end > now)
        .min()
}

fn is_error(s: &RepoSnapshot) -> bool {
    matches!(s.status, SnapshotStatus::Error { .. })
}
