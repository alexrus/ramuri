//! Activity service (spec 2: Activity rule): one task owns every repo's
//! activity inputs, runs the pure rule on each change and keeps a single
//! timer on the nearest moment a time-based reason expires.
//!
//! Inputs reach it through [`ActivityTee`], an [`EventSink`] that wraps the
//! app's sink: it forwards snapshots, repo state, settings and repo list
//! changes to the service and passes every event on unchanged. Terminal flag
//! changes come from [`TerminalProvider::on_running_changed`], container
//! changes from [`ContainerProvider::on_changed`], agent changes from
//! [`AgentProvider::on_active_changed`], wakes from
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
//! A linked worktree (an entry with a parent) is never published and never
//! scheduled: its last activity and running terminals count toward its
//! parent, its manual times do not. Its idle terminals close with the
//! parent's.
//! The timer is re-armed when its deadline changes and on every wake (the
//! monotonic clock does not advance while the machine sleeps).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::AbortHandle;

use crate::activity::{compute_activity, ActivityInputs, RepoActivity};
use crate::ids::RepoId;
use crate::providers::{AgentProvider, ContainerChange, ContainerProvider, TerminalProvider};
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
    Repos(Vec<(RepoId, Option<RepoId>)>),
    Terminal(RepoId),
    Container(RepoId, ContainerChange),
    Agent(RepoId),
    Sync(oneshot::Sender<()>),
}

/// Read side of the service. Cheap to clone.
#[derive(Clone)]
pub struct ActivityHandle {
    tx: mpsc::UnboundedSender<Msg>,
    published: Arc<Mutex<BTreeMap<RepoId, RepoActivity>>>,
    /// Per top-level repo: the later of its last activity (worktrees folded
    /// in) and its last container start, as of the last recompute.
    latest: Arc<Mutex<BTreeMap<RepoId, Option<OffsetDateTime>>>>,
    events: broadcast::Sender<RepoActivityEntry>,
    task: AbortHandle,
}

impl ActivityHandle {
    /// Whether a manual deactivation of `id` at `d` still holds under the
    /// activity rule (no later activity lifted it).
    pub fn deactivation_holds(&self, id: RepoId, d: OffsetDateTime) -> bool {
        let latest = lock(&self.latest).get(&id).copied().flatten();
        crate::activity::rule::deactivation_holds(d, latest)
    }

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
            CoreEvent::ReposChanged(list) => {
                Some(Msg::Repos(list.iter().map(|r| (r.id, r.parent)).collect()))
            }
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
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        clock: Arc<dyn Clock>,
        inner_sink: Arc<dyn EventSink>,
        terminals: Arc<dyn TerminalProvider>,
        containers: Arc<dyn ContainerProvider>,
        agents: Arc<dyn AgentProvider>,
        initial: Vec<(RepoId, Option<RepoId>, RepoState, Option<RepoSnapshot>)>,
        window_days: u32,
        wake: broadcast::Receiver<()>,
    ) -> (ActivityHandle, ActivityTee) {
        let (tx, rx) = mpsc::unbounded_channel();
        let events = broadcast::channel(ACTIVITY_CHANNEL_CAPACITY).0;
        let published = Arc::new(Mutex::new(BTreeMap::new()));
        let latest = Arc::new(Mutex::new(BTreeMap::new()));

        let now = clock.now();
        let mut entries = BTreeMap::new();
        let mut parent_of = BTreeMap::new();
        for (id, parent, state, snapshot) in initial {
            if let Some(parent) = parent {
                parent_of.insert(id, parent);
            }
            let mut entry = RepoEntry::new(
                &state,
                terminals.running(id),
                containers.running(id),
                agents.active(id),
            );
            if let Some(s) = &snapshot {
                entry.frozen = is_error(s);
                if let Some(data) = &s.data {
                    entry.inputs.last_activity = data.last_activity;
                    entry.has_data = true;
                }
            }
            entries.insert(id, entry);
        }
        let parents: Vec<RepoId> = entries
            .keys()
            .copied()
            .filter(|id| !parent_of.contains_key(id))
            .collect();
        for id in parents {
            let inputs = effective_inputs(&entries, &parent_of, id).expect("listed");
            let entry = entries.get_mut(&id).expect("listed");
            entry.last = compute_activity(&inputs, now, window_days);
            entry.due = next_change(&inputs, now, window_days);
            lock(&published).insert(id, entry.last.clone());
            lock(&latest).insert(id, inputs.last_activity.max(inputs.container_started_at));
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

        let weak = tx.downgrade();
        agents.on_active_changed(Box::new(move |id| {
            if let Some(tx) = weak.upgrade() {
                let _ = tx.send(Msg::Agent(id));
            }
        }));

        let service = Service {
            clock,
            sink: inner_sink.clone(),
            terminals,
            containers,
            agents,
            entries,
            parent_of,
            pending: BTreeSet::new(),
            known: BTreeSet::new(),
            window_days,
            published: published.clone(),
            latest: latest.clone(),
            events: events.clone(),
        };
        let task = tokio::spawn(service.run(rx, wake)).abort_handle();
        let handle = ActivityHandle {
            tx: tx.clone(),
            published,
            latest,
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
    fn new(
        state: &RepoState,
        terminal_running: bool,
        container_running: bool,
        agent_active: bool,
    ) -> RepoEntry {
        RepoEntry {
            inputs: ActivityInputs {
                last_activity: state.watcher_activity_at,
                manual_activated_at: state.manual_activated_at,
                manual_deactivated_at: state.manual_deactivated_at,
                terminal_running,
                container_running,
                container_started_at: None,
                agent_active,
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
    agents: Arc<dyn AgentProvider>,
    entries: BTreeMap<RepoId, RepoEntry>,
    /// Linked worktree -> its main repo.
    parent_of: BTreeMap<RepoId, RepoId>,
    /// Entries created by an input before a `Msg::Repos` named them: not
    /// yet known as top-level or child, so not computed or published.
    pending: BTreeSet<RepoId>,
    /// Ids the last `Msg::Repos` named (children included): their first
    /// input is never pending.
    known: BTreeSet<RepoId>,
    window_days: u32,
    published: Arc<Mutex<BTreeMap<RepoId, RepoActivity>>>,
    latest: Arc<Mutex<BTreeMap<RepoId, Option<OffsetDateTime>>>>,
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
            Msg::Repos(list) => {
                self.entries
                    .retain(|id, _| list.iter().any(|(i, _)| i == id));
                self.parent_of = list
                    .iter()
                    .filter_map(|(id, parent)| parent.map(|p| (*id, p)))
                    .collect();
                self.known = list.iter().map(|(id, _)| *id).collect();
                self.pending.retain(|id| self.entries.contains_key(id));
                // A child (or a removed repo) has no published activity.
                lock(&self.published).retain(|id, _| {
                    self.entries.contains_key(id) && !self.parent_of.contains_key(id)
                });
                // First value of the repos that were waiting to be named;
                // a child stays silent.
                let named: Vec<RepoId> = std::mem::take(&mut self.pending)
                    .into_iter()
                    .filter(|id| !self.parent_of.contains_key(id))
                    .collect();
                for id in named {
                    self.recompute(id, true);
                }
                // Children came or went: their parents' inputs changed.
                self.recompute_all();
            }
            Msg::Terminal(id) => {
                let running = self.terminals.running(id);
                if let Some(entry) = self.entries.get_mut(&id) {
                    entry.inputs.terminal_running = running;
                    self.recompute(id, false);
                }
            }
            Msg::Agent(id) => {
                let active = self.agents.active(id);
                if let Some(entry) = self.entries.get_mut(&id) {
                    entry.inputs.agent_active = active;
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
        let agent_active = self.agents.active(id);
        self.entries.insert(
            id,
            RepoEntry::new(
                &RepoState::default(),
                terminal_running,
                container_running,
                agent_active,
            ),
        );
        if !self.known.contains(&id) {
            self.pending.insert(id);
        }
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
        // A child's change recomputes its parent; the child's own manual
        // times and first value never count.
        if self.pending.contains(&id) {
            return;
        }
        if let Some(parent) = self.parent_of.get(&id) {
            let parent = *parent;
            return self.recompute_with(parent, false, false);
        }
        let now = self.clock.now();
        let window_days = self.window_days;
        let Some(inputs) = effective_inputs(&self.entries, &self.parent_of, id) else {
            return;
        };
        lock(&self.latest).insert(id, inputs.last_activity.max(inputs.container_started_at));
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if !entry.frozen || thaw {
            entry.due = next_change(&inputs, now, window_days);
            let next = compute_activity(&inputs, now, window_days);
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
                for (child, _) in self.parent_of.iter().filter(|(_, p)| **p == id) {
                    self.terminals.close_idle_terminals(*child);
                }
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
        let ids: Vec<RepoId> = self
            .entries
            .keys()
            .copied()
            .filter(|id| !self.parent_of.contains_key(id))
            .collect();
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
            .iter()
            .filter(|(id, e)| !e.frozen && !self.parent_of.contains_key(id))
            .filter_map(|(_, e)| e.due)
            .min()
    }
}

/// A repo's inputs as the rule sees them: its own, with the last activity
/// and running terminals of its linked worktrees folded in. `None` for an
/// unknown id.
fn effective_inputs(
    entries: &BTreeMap<RepoId, RepoEntry>,
    parent_of: &BTreeMap<RepoId, RepoId>,
    id: RepoId,
) -> Option<ActivityInputs> {
    let mut inputs = entries.get(&id)?.inputs.clone();
    for child in parent_of.iter().filter(|(_, p)| **p == id).map(|(c, _)| c) {
        if let Some(c) = entries.get(child) {
            inputs.last_activity = inputs.last_activity.max(c.inputs.last_activity);
            inputs.terminal_running |= c.inputs.terminal_running;
            inputs.agent_active |= c.inputs.agent_active;
        }
    }
    Some(inputs)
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
