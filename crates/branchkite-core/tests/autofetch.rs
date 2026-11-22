//! Auto-fetch scheduling with a fake clock and a fake host, plus one
//! end-to-end run through `Core`.

mod support;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use branchkite_core::remote::autofetch::{
    AutoFetch, AutoFetchHandle, AutoFetchHost, AutoFetchInput, AUTO_FETCH_MAX_CONCURRENT,
    AUTO_FETCH_TICK,
};
use branchkite_core::runtime::activity::RepoActivityEntry;
use branchkite_core::runtime::clock::{BoxFuture, Clock, FakeClock};
use branchkite_core::{
    Core, CoreEvent, CoreOptions, JobKind, RepoActivity, RepoId, SnapshotStatus,
};
use support::sink::RecordingSink;
use support::TestRepo;
use time::{Duration, OffsetDateTime};
use tokio::sync::{broadcast, oneshot};

const WAIT: StdDuration = StdDuration::from_secs(15);

fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

/// Lets every ready task run until it blocks (current-thread runtime).
async fn settle() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

#[derive(Default)]
struct HostState {
    inputs: Mutex<Vec<AutoFetchInput>>,
    calls: Mutex<Vec<RepoId>>,
    releases: Mutex<Vec<oneshot::Sender<()>>>,
    in_flight: AtomicUsize,
    high_water: AtomicUsize,
    /// Completing calls leave `last_at` alone (persisting it failed).
    no_record: AtomicBool,
}

/// Records `fetch` calls. A call completes when released (or at once with
/// `auto_release`), then sets the repo's `last_at` to `clock.now()`, like
/// `Inner::fetch` does for success and failure alike (unless `no_record`).
struct FakeHost {
    clock: Arc<FakeClock>,
    interval: AtomicU32,
    auto_release: AtomicBool,
    state: Arc<HostState>,
}

impl FakeHost {
    fn calls(&self) -> Vec<RepoId> {
        self.state.calls.lock().unwrap().clone()
    }

    fn count(&self, id: u64) -> usize {
        self.calls().iter().filter(|c| **c == RepoId(id)).count()
    }

    fn set(&self, id: u64, f: impl FnOnce(&mut AutoFetchInput)) {
        let mut inputs = self.state.inputs.lock().unwrap();
        f(inputs.iter_mut().find(|i| i.id == RepoId(id)).unwrap());
    }

    /// Releases every waiting call.
    fn release_all(&self) -> usize {
        let waiting = std::mem::take(&mut *self.state.releases.lock().unwrap());
        let n = waiting.len();
        for tx in waiting {
            let _ = tx.send(());
        }
        n
    }
}

impl AutoFetchHost for FakeHost {
    fn inputs(&self) -> Vec<AutoFetchInput> {
        self.state.inputs.lock().unwrap().clone()
    }

    fn interval_min(&self) -> u32 {
        self.interval.load(Ordering::SeqCst)
    }

    fn fetch(&self, id: RepoId) -> BoxFuture<()> {
        let state = self.state.clone();
        let clock = self.clock.clone();
        state.calls.lock().unwrap().push(id);
        let now = state.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        state.high_water.fetch_max(now, Ordering::SeqCst);
        let rx = if self.auto_release.load(Ordering::SeqCst) {
            None
        } else {
            let (tx, rx) = oneshot::channel();
            state.releases.lock().unwrap().push(tx);
            Some(rx)
        };
        Box::pin(async move {
            if let Some(rx) = rx {
                let _ = rx.await;
            }
            let at = clock.now();
            let record = !state.no_record.load(Ordering::SeqCst);
            for i in state.inputs.lock().unwrap().iter_mut() {
                if i.id == id && record {
                    i.last_at = Some(at);
                }
            }
            state.in_flight.fetch_sub(1, Ordering::SeqCst);
        })
    }
}

struct Rig {
    clock: Arc<FakeClock>,
    host: Arc<FakeHost>,
    activity: broadcast::Sender<RepoActivityEntry>,
    wake: broadcast::Sender<()>,
    handle: AutoFetchHandle,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.handle.stop();
    }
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

/// Spawns the service (clock at `t0`) and lets its first pass run.
async fn rig(inputs: Vec<AutoFetchInput>, interval: u32, auto_release: bool) -> Rig {
    let clock = FakeClock::new(t0());
    let state = HostState {
        inputs: Mutex::new(inputs),
        ..HostState::default()
    };
    let host = Arc::new(FakeHost {
        clock: clock.clone(),
        interval: AtomicU32::new(interval),
        auto_release: AtomicBool::new(auto_release),
        state: Arc::new(state),
    });
    let (activity, activity_rx) = broadcast::channel(16);
    let (wake, wake_rx) = broadcast::channel(4);
    let handle = AutoFetch::spawn(clock.clone(), host.clone(), activity_rx, wake_rx);
    settle().await;
    Rig {
        clock,
        host,
        activity,
        wake,
        handle,
    }
}

fn mins(n: i64) -> Duration {
    Duration::minutes(n)
}

#[tokio::test]
async fn due_after_interval() {
    let r = rig(vec![input(1, Some(t0()))], 5, true).await;
    assert!(r.host.calls().is_empty());
    r.clock.advance(mins(5));
    settle().await;
    assert_eq!(r.host.calls(), vec![RepoId(1)]);
}

#[tokio::test]
async fn not_due_before_interval() {
    let r = rig(vec![input(1, Some(t0()))], 5, true).await;
    for _ in 0..9 {
        r.clock.advance(AUTO_FETCH_TICK);
        settle().await;
    }
    // 4.5 minutes later.
    assert!(r.host.calls().is_empty());
}

#[tokio::test]
async fn off_never_fetches() {
    let r = rig(vec![input(1, None)], 0, true).await;
    r.clock.advance(Duration::hours(2));
    settle().await;
    r.handle.poke();
    settle().await;
    assert!(r.host.calls().is_empty());
}

#[tokio::test]
async fn repo_toggle_off_skipped() {
    let off = AutoFetchInput {
        enabled: false,
        ..input(1, None)
    };
    let r = rig(vec![off, input(2, Some(t0()))], 5, true).await;
    r.clock.advance(mins(5));
    settle().await;
    assert_eq!(r.host.calls(), vec![RepoId(2)]);
}

#[tokio::test]
async fn inactive_never_fetched() {
    let inactive = AutoFetchInput {
        active: false,
        ..input(1, None)
    };
    let r = rig(vec![inactive], 5, true).await;
    r.clock.advance(Duration::hours(1));
    settle().await;
    assert!(r.host.calls().is_empty());
}

#[tokio::test]
async fn becoming_active_overdue_fetches_now() {
    let inactive = AutoFetchInput {
        active: false,
        ..input(1, Some(t0() - mins(20)))
    };
    let r = rig(vec![inactive], 5, true).await;
    assert!(r.host.calls().is_empty());
    r.host.set(1, |i| i.active = true);
    r.activity
        .send(RepoActivityEntry {
            repo_id: RepoId(1),
            activity: RepoActivity::Active {
                reasons: vec![],
                until: None,
            },
        })
        .unwrap();
    settle().await;
    assert_eq!(r.host.calls(), vec![RepoId(1)]);
}

#[tokio::test]
async fn manual_fetch_resets_timer() {
    let r = rig(vec![input(1, Some(t0() - mins(4)))], 5, true).await;
    // A manual fetch now.
    r.host.set(1, |i| i.last_at = Some(t0()));
    r.handle.poke();
    settle().await;
    r.clock.advance(mins(1));
    settle().await;
    r.clock.advance(mins(3));
    settle().await;
    assert!(r.host.calls().is_empty(), "fetched before a full interval");
    r.clock.advance(mins(1));
    settle().await;
    assert_eq!(r.host.calls(), vec![RepoId(1)]);
}

#[tokio::test]
async fn max_two_concurrent() {
    let inputs = (1..=10).map(|id| input(id, None)).collect();
    let r = rig(inputs, 5, false).await;
    assert_eq!(r.host.calls().len(), AUTO_FETCH_MAX_CONCURRENT);
    let mut rounds = 0;
    while r.host.release_all() > 0 {
        settle().await;
        rounds += 1;
        assert!(rounds <= 10, "never drained");
    }
    assert_eq!(
        r.host.state.high_water.load(Ordering::SeqCst),
        AUTO_FETCH_MAX_CONCURRENT
    );
    for id in 1..=10 {
        assert_eq!(r.host.count(id), 1, "repo {id}");
    }
}

#[tokio::test]
async fn busy_repo_skipped_then_fetched() {
    let busy = AutoFetchInput {
        busy: true,
        ..input(1, None)
    };
    let r = rig(vec![busy, input(2, None)], 5, true).await;
    assert_eq!(r.host.calls(), vec![RepoId(2)]);
    r.host.set(1, |i| i.busy = false);
    r.clock.advance(AUTO_FETCH_TICK);
    settle().await;
    assert_eq!(r.host.calls(), vec![RepoId(2), RepoId(1)]);
}

#[tokio::test]
async fn wake_fetches_each_due_once() {
    let inputs = (1..=10).map(|id| input(id, Some(t0()))).collect();
    let r = rig(inputs, 5, true).await;
    // Busy with a write while the machine wakes.
    r.host.set(4, |i| i.busy = true);
    assert!(r.host.calls().is_empty());
    // Asleep: timers do not fire.
    r.clock.jump(Duration::hours(3));
    settle().await;
    assert!(r.host.calls().is_empty());
    r.wake.send(()).unwrap();
    settle().await;
    let mut counts: HashMap<RepoId, usize> = HashMap::new();
    for c in r.host.calls() {
        *counts.entry(c).or_default() += 1;
    }
    assert_eq!(counts.len(), 9, "{counts:?}");
    assert!(counts.values().all(|n| *n == 1), "{counts:?}");
    assert_eq!(r.host.count(4), 0);
    assert!(r.host.state.high_water.load(Ordering::SeqCst) <= AUTO_FETCH_MAX_CONCURRENT);
    // The busy repo goes on a later tick; nobody else goes twice.
    r.host.set(4, |i| i.busy = false);
    r.clock.advance(AUTO_FETCH_TICK);
    settle().await;
    assert_eq!(r.host.count(4), 1);
    assert_eq!(r.host.calls().len(), 10);
}

/// Waits a full interval after `start`: no new call for 9 ticks, one more
/// on the 10th.
async fn assert_waits_full_interval(r: &Rig) {
    let before = r.host.calls().len();
    for _ in 0..9 {
        r.clock.advance(AUTO_FETCH_TICK);
        settle().await;
    }
    assert_eq!(
        r.host.calls().len(),
        before,
        "retried before a full interval"
    );
    r.clock.advance(AUTO_FETCH_TICK);
    settle().await;
    assert_eq!(r.host.calls().len(), before + 1);
}

#[tokio::test]
async fn failure_waits_full_interval() {
    // The host records the failed attempt's time, as `Inner::fetch` does.
    let r = rig(vec![input(1, None)], 5, true).await;
    assert_eq!(r.host.calls(), vec![RepoId(1)]);
    assert_waits_full_interval(&r).await;
}

#[tokio::test]
async fn unrecorded_attempt_waits_full_interval() {
    // Persisting `lastFetch` failed: `last_at` never moves, yet the service
    // remembers its own attempt and does not loop.
    let r = rig(vec![input(1, None)], 5, false).await;
    r.host.state.no_record.store(true, Ordering::SeqCst);
    assert_eq!(r.host.calls(), vec![RepoId(1)]);
    // The attempt ends a minute later; the interval counts from its end.
    r.clock.advance(mins(1));
    assert_eq!(r.host.release_all(), 1);
    settle().await;
    assert_eq!(
        r.host.calls().len(),
        1,
        "fetched again right after finishing"
    );
    assert_waits_full_interval(&r).await;
}

#[tokio::test]
async fn interval_change_pokes() {
    let r = rig(vec![input(1, Some(t0() - mins(2)))], 30, true).await;
    assert!(r.host.calls().is_empty());
    r.host.interval.store(1, Ordering::SeqCst);
    r.handle.poke();
    settle().await;
    assert_eq!(r.host.calls(), vec![RepoId(1)]);
}

#[test]
fn core_autofetch_records_last_fetch() {
    let (_origin, local) = TestRepo::with_bare_origin();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let clock = FakeClock::new(t0());
    let options = CoreOptions {
        clock: clock.clone(),
        ..CoreOptions::default()
    };
    let core = {
        let _guard = rt.enter();
        Core::start_with(data.path().to_path_buf(), sink.clone(), None, options).unwrap()
    };
    // Added repos are manually activated, and never fetched: due at once.
    let id = core.add_repos(&[local.path().to_path_buf()]).added[0].id;
    let auto_fetched = |e: &CoreEvent, at: OffsetDateTime| {
        matches!(e, CoreEvent::RepoStateChanged { repo_id, state }
            if *repo_id == id
                && state.last_fetch.as_ref().is_some_and(|lf| lf.auto && lf.ok && lf.at == at))
    };
    sink.wait_for(|e| auto_fetched(e, t0()), WAIT);
    sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );

    let start = sink.len();
    clock.advance(mins(5));
    sink.wait_for_after(start, |e| auto_fetched(e, t0() + mins(5)), WAIT);
    let job = sink.wait_for_after(
        start,
        |e| matches!(e, CoreEvent::GitJob(j) if j.repo_id == id && j.kind == JobKind::Fetch),
        WAIT,
    );
    match job {
        CoreEvent::GitJob(j) => assert!(j.auto),
        _ => unreachable!(),
    }
    assert_eq!(
        core.get_repo_state(id).unwrap().last_fetch.unwrap().at,
        t0() + mins(5)
    );
    rt.block_on(core.shutdown());
}
