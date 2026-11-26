//! Auto-fetch (spec 4: Auto-fetch): a core task next to Spec 2's activity
//! service that fetches Active repos on the configured interval, driven by
//! the same injectable [`Clock`].
//!
//! A repo is due when it is Active, auto-fetch is on for it, the interval is
//! not Off and `now − last_fetch.at ≥ interval` (never fetched = due). At
//! most [`AUTO_FETCH_MAX_CONCURRENT`] fetches run at once; a repo with a
//! write running or queued is skipped and picked again on a later pass.
//!
//! The task re-evaluates every [`AUTO_FETCH_TICK`], on a poke (settings or
//! repo state changed), on an activity change (an overdue repo turning
//! Active fetches at once), on wake (timers do not fire while the machine
//! sleeps) and whenever one of its fetches finishes. The host records
//! `last_fetch` for failures too, so a failing repo waits a full interval.
//! The task also remembers its own last attempt per repo and counts from
//! the later of the two, so a repo whose `last_fetch` could not be
//! persisted does not loop.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use time::{Duration, OffsetDateTime};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, Notify};
use tokio::task::{AbortHandle, JoinSet};

use crate::activity::RepoActivity;
use crate::ids::RepoId;
use crate::runtime::activity::RepoActivityEntry;
use crate::runtime::clock::{BoxFuture, Clock};
use crate::runtime::core::Inner;

/// How often due repos are re-evaluated without any other trigger.
pub const AUTO_FETCH_TICK: Duration = Duration::seconds(30);

/// Auto-fetches running at once across repos.
pub const AUTO_FETCH_MAX_CONCURRENT: usize = 2;

/// What the scheduler knows about one repo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoFetchInput {
    pub id: RepoId,
    /// Activity is `Active`.
    pub active: bool,
    /// `RepoState.auto_fetch_enabled`.
    pub enabled: bool,
    /// `RepoState.last_fetch.at` (manual, auto, failed or not).
    pub last_at: Option<OffsetDateTime>,
    /// A write is running or queued.
    pub busy: bool,
}

/// True when the repo should be fetched now (ignores `busy`). Interval 0 = Off.
pub fn is_due(i: &AutoFetchInput, interval_min: u32, now: OffsetDateTime) -> bool {
    if interval_min == 0 || !i.active || !i.enabled {
        return false;
    }
    match i.last_at {
        None => true,
        Some(at) => now - at >= Duration::minutes(i64::from(interval_min)),
    }
}

/// Up to `free` due repos that are neither busy nor already running:
/// never-fetched first, then oldest `last_at` first.
pub fn pick(
    inputs: &[AutoFetchInput],
    interval_min: u32,
    now: OffsetDateTime,
    running: &HashSet<RepoId>,
    free: usize,
) -> Vec<RepoId> {
    let mut due: Vec<&AutoFetchInput> = inputs
        .iter()
        .filter(|i| !i.busy && !running.contains(&i.id) && is_due(i, interval_min, now))
        .collect();
    // `None < Some(_)`: never-fetched first. Stable: ties keep input order.
    due.sort_by_key(|i| i.last_at);
    due.into_iter().take(free).map(|i| i.id).collect()
}

/// What the service reads and calls. Production: [`CoreHost`].
pub trait AutoFetchHost: Send + Sync + 'static {
    fn inputs(&self) -> Vec<AutoFetchInput>;
    fn interval_min(&self) -> u32;
    /// Fetches the repo and records `last_fetch` whatever the result.
    fn fetch(&self, id: RepoId) -> BoxFuture<()>;
}

/// The host over the running core. Weak: the service never keeps it alive.
pub(crate) struct CoreHost(pub(crate) Weak<Inner>);

impl AutoFetchHost for CoreHost {
    fn inputs(&self) -> Vec<AutoFetchInput> {
        self.0
            .upgrade()
            .map(|inner| inner.auto_fetch_inputs())
            .unwrap_or_default()
    }

    fn interval_min(&self) -> u32 {
        self.0
            .upgrade()
            .map_or(0, |inner| inner.auto_fetch_interval())
    }

    fn fetch(&self, id: RepoId) -> BoxFuture<()> {
        let weak = self.0.clone();
        Box::pin(async move {
            if let Some(inner) = weak.upgrade() {
                // Failures are recorded in `last_fetch`; they never open dialogs.
                let _ = inner.fetch(id, true).await;
            }
        })
    }
}

/// True for an `Active` activity.
pub(crate) fn is_active(a: Option<&RepoActivity>) -> bool {
    matches!(a, Some(RepoActivity::Active { .. }))
}

/// Control side of the running service.
pub struct AutoFetchHandle {
    poke: Arc<Notify>,
    task: AbortHandle,
}

impl AutoFetchHandle {
    /// Re-evaluates due repos now (settings or repo state changed).
    pub fn poke(&self) {
        self.poke.notify_one();
    }

    /// Stops the service; its running fetches are dropped with it.
    pub fn stop(&self) {
        self.task.abort();
    }
}

pub struct AutoFetch;

impl AutoFetch {
    /// Spawns the service on the current tokio runtime. It runs a first
    /// pass at once.
    pub fn spawn(
        clock: Arc<dyn Clock>,
        host: Arc<dyn AutoFetchHost>,
        activity: broadcast::Receiver<RepoActivityEntry>,
        wake: broadcast::Receiver<()>,
    ) -> AutoFetchHandle {
        let poke = Arc::new(Notify::new());
        let task = tokio::spawn(run(clock, host, poke.clone(), activity, wake)).abort_handle();
        AutoFetchHandle { poke, task }
    }
}

/// Waits for the next message; `None` once the channel closed. A lagging
/// receiver only missed triggers, which is fine: the next pass re-reads all.
async fn changed<T: Clone>(rx: &mut broadcast::Receiver<T>) -> Option<()> {
    match rx.recv().await {
        Ok(_) | Err(RecvError::Lagged(_)) => Some(()),
        Err(RecvError::Closed) => None,
    }
}

async fn run(
    clock: Arc<dyn Clock>,
    host: Arc<dyn AutoFetchHost>,
    poke: Arc<Notify>,
    mut activity: broadcast::Receiver<RepoActivityEntry>,
    mut wake: broadcast::Receiver<()>,
) {
    // Dropped with this future on `stop`: aborts the running fetches. Each
    // yields the time it finished.
    let mut fetches: JoinSet<OffsetDateTime> = JoinSet::new();
    let mut running: HashMap<tokio::task::Id, RepoId> = HashMap::new();
    // Last attempt per repo (spawned or finished), whatever `last_at` says.
    let mut attempted: HashMap<RepoId, OffsetDateTime> = HashMap::new();
    let (mut activity_open, mut wake_open) = (true, true);
    let mut next_tick = clock.now() + AUTO_FETCH_TICK;
    loop {
        let free = AUTO_FETCH_MAX_CONCURRENT.saturating_sub(running.len());
        if free > 0 {
            let ids: HashSet<RepoId> = running.values().copied().collect();
            let mut inputs = host.inputs();
            for i in &mut inputs {
                i.last_at = i.last_at.max(attempted.get(&i.id).copied());
            }
            let now = clock.now();
            for id in pick(&inputs, host.interval_min(), now, &ids, free) {
                attempted.insert(id, now);
                let (fetch, clock) = (host.fetch(id), clock.clone());
                let handle = fetches.spawn(async move {
                    fetch.await;
                    clock.now()
                });
                running.insert(handle.id(), id);
            }
        }
        tokio::select! {
            _ = clock.sleep_until(next_tick) => {
                next_tick = clock.now() + AUTO_FETCH_TICK;
            }
            _ = poke.notified() => {}
            r = changed(&mut activity), if activity_open => activity_open = r.is_some(),
            r = wake.recv(), if wake_open => {
                wake_open = !matches!(r, Err(RecvError::Closed));
                // Timers did not fire while asleep: re-arm from now.
                next_tick = clock.now() + AUTO_FETCH_TICK;
            }
            Some(done) = fetches.join_next_with_id(), if !fetches.is_empty() => {
                let (task, at) = match done {
                    Ok((task, at)) => (task, at),
                    Err(err) => (err.id(), clock.now()),
                };
                if let Some(id) = running.remove(&task) {
                    attempted.insert(id, at);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    fn input(id: u64, last_at: Option<OffsetDateTime>) -> AutoFetchInput {
        AutoFetchInput {
            id: RepoId(id),
            active: true,
            enabled: true,
            last_at,
            busy: false,
        }
    }

    #[test]
    fn due_after_interval() {
        let now = t0();
        assert!(is_due(&input(1, Some(now - Duration::minutes(5))), 5, now));
        assert!(!is_due(&input(1, Some(now - Duration::minutes(4))), 5, now));
        assert!(is_due(&input(1, None), 5, now));
    }

    #[test]
    fn off_never_due() {
        assert!(!is_due(&input(1, None), 0, t0()));
        assert!(!is_due(&input(1, Some(t0() - Duration::hours(9))), 0, t0()));
    }

    #[test]
    fn disabled_or_inactive_not_due() {
        let disabled = AutoFetchInput {
            enabled: false,
            ..input(1, None)
        };
        let inactive = AutoFetchInput {
            active: false,
            ..input(1, None)
        };
        assert!(!is_due(&disabled, 5, t0()));
        assert!(!is_due(&inactive, 5, t0()));
    }

    #[test]
    fn pick_oldest_first_and_limit() {
        let now = t0();
        let busy = AutoFetchInput {
            busy: true,
            ..input(6, None)
        };
        let inputs = vec![
            input(1, Some(now - Duration::minutes(10))),
            input(2, Some(now - Duration::minutes(30))),
            input(3, None),
            input(4, Some(now - Duration::minutes(1))), // not due
            input(5, Some(now - Duration::minutes(60))),
            busy,
        ];
        let none = HashSet::new();
        assert_eq!(
            pick(&inputs, 5, now, &none, 3),
            vec![RepoId(3), RepoId(5), RepoId(2)]
        );
        assert_eq!(
            pick(&inputs, 5, now, &none, 10),
            vec![RepoId(3), RepoId(5), RepoId(2), RepoId(1)]
        );
        let running: HashSet<RepoId> = [RepoId(3)].into();
        assert_eq!(
            pick(&inputs, 5, now, &running, 2),
            vec![RepoId(5), RepoId(2)]
        );
        assert!(pick(&inputs, 5, now, &none, 0).is_empty());
    }
}
