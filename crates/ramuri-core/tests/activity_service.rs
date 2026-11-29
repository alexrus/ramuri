mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use ramuri_core::providers::{
    ContainerChange, ContainerProvider, NoAgents, NoContainers, NoTerminals, TerminalProvider,
};
use ramuri_core::runtime::activity::{
    ActivityHandle, ActivityService, ActivityTee, RepoActivityEntry,
};
use ramuri_core::runtime::clock::{BoxFuture, Clock, FakeClock};
use ramuri_core::runtime::{CoreEvent, EventSink, RepoSnapshot, SnapshotStatus};
use ramuri_core::{
    ActivityReason, Core, CoreOptions, Head, Operation, RepoActivity, RepoData, RepoId, RepoInfo,
    RepoState, Settings, SnapshotErrorKind, Tuning, WorktreeCounts,
};
use support::agents::FakeAgents;
use support::containers::FakeContainers;
use support::sink::RecordingSink;
use support::terminals::FakeTerminals;
use support::TestRepo;
use time::{Duration, OffsetDateTime};
use tokio::sync::{broadcast, oneshot};

const WAIT: StdDuration = StdDuration::from_secs(15);
const ID: RepoId = RepoId(1);

fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn data(last_activity: Option<OffsetDateTime>) -> RepoData {
    RepoData {
        head: Head::Branch {
            name: "main".into(),
        },
        operation: Operation::None,
        base: None,
        local_branches: vec![],
        remote_branches: vec![],
        worktree: WorktreeCounts::default(),
        stash_count: 0,
        linked_worktrees: vec![],
        last_activity,
    }
}

fn snapshot(version: u64, last_activity: OffsetDateTime) -> RepoSnapshot {
    RepoSnapshot {
        repo_id: ID,
        version,
        status: SnapshotStatus::Fresh,
        scanning: false,
        data: Some(data(Some(last_activity))),
        scanned_at: Some(last_activity),
    }
}

fn error_snapshot(version: u64, last_activity: OffsetDateTime) -> RepoSnapshot {
    RepoSnapshot {
        status: SnapshotStatus::Error {
            kind: SnapshotErrorKind::Unreadable,
            message: "boom".into(),
        },
        ..snapshot(version, last_activity)
    }
}

struct Service {
    clock: Arc<FakeClock>,
    sink: Arc<RecordingSink>,
    handle: ActivityHandle,
    tee: ActivityTee,
    wake: broadcast::Sender<()>,
    events: broadcast::Receiver<RepoActivityEntry>,
}

/// One repo (`ID`) whose last activity is `last`; window 2 days; clock at `t0`.
fn service(last: OffsetDateTime, terminals: Arc<dyn TerminalProvider>) -> Service {
    service_with(last, terminals, Arc::new(NoContainers))
}

fn service_with(
    last: OffsetDateTime,
    terminals: Arc<dyn TerminalProvider>,
    containers: Arc<dyn ContainerProvider>,
) -> Service {
    let clock = FakeClock::new(t0());
    let sink = Arc::new(RecordingSink::new());
    let (wake, wake_rx) = broadcast::channel(4);
    let (handle, tee) = ActivityService::spawn(
        clock.clone(),
        sink.clone(),
        terminals,
        containers,
        Arc::new(NoAgents),
        vec![(ID, None, RepoState::default(), Some(snapshot(1, last)))],
        2,
        wake_rx,
    );
    let events = handle.subscribe();
    Service {
        clock,
        sink,
        handle,
        tee,
        wake,
        events,
    }
}

impl Service {
    async fn next(&mut self) -> RepoActivityEntry {
        tokio::time::timeout(WAIT, self.events.recv())
            .await
            .expect("activity event in time")
            .expect("activity channel open")
    }

    /// Waits until the service handled every input sent so far, then
    /// asserts that it emitted nothing new.
    async fn assert_quiet(&mut self) {
        tokio::time::timeout(WAIT, self.handle.settled())
            .await
            .expect("service settles");
        assert!(self.events.try_recv().is_err(), "unexpected activity event");
    }

    fn activity_events(&self) -> Vec<RepoActivityEntry> {
        self.sink
            .events()
            .into_iter()
            .filter_map(|e| match e {
                CoreEvent::RepoActivity(a) => Some(a),
                _ => None,
            })
            .collect()
    }
}

fn recent_until(t: OffsetDateTime) -> RepoActivity {
    RepoActivity::Active {
        reasons: vec![ActivityReason::Recent],
        until: Some(t),
    }
}

#[tokio::test]
async fn expires_on_timer() {
    let last = t0() - Duration::hours(47);
    let mut s = service(last, Arc::new(NoTerminals));
    assert_eq!(
        s.handle.get(ID),
        Some(recent_until(t0() + Duration::hours(1)))
    );

    s.clock.advance(Duration::minutes(61));
    let e = s.next().await;
    assert_eq!(e.repo_id, ID);
    assert_eq!(e.activity, RepoActivity::Inactive);
    assert_eq!(s.handle.get(ID), Some(RepoActivity::Inactive));
    assert_eq!(s.activity_events(), vec![e]);
}

#[tokio::test]
async fn deactivate_grace_then_activity() {
    let mut s = service(t0() - Duration::hours(1), Arc::new(NoTerminals));
    assert!(matches!(
        s.handle.get(ID),
        Some(RepoActivity::Active { .. })
    ));

    let d = t0();
    s.tee.emit(CoreEvent::RepoStateChanged {
        repo_id: ID,
        state: RepoState {
            manual_deactivated_at: Some(d),
            ..RepoState::default()
        },
    });
    assert_eq!(s.next().await.activity, RepoActivity::Inactive);

    // Terminal teardown file events right after Deactivate: still inactive.
    s.clock.advance(Duration::seconds(5));
    s.tee.emit(CoreEvent::RepoSnapshot(snapshot(
        2,
        d + Duration::seconds(5),
    )));
    s.assert_quiet().await;
    assert_eq!(s.handle.get(ID), Some(RepoActivity::Inactive));

    // A real edit after the grace reactivates.
    s.clock.advance(Duration::seconds(6));
    let edit = d + Duration::seconds(11);
    s.tee.emit(CoreEvent::RepoSnapshot(snapshot(3, edit)));
    assert_eq!(
        s.next().await.activity,
        recent_until(edit + Duration::days(2))
    );
}

#[tokio::test]
async fn window_change_recomputes() {
    let last = t0() - Duration::hours(30);
    let mut s = service(last, Arc::new(NoTerminals));
    assert_eq!(
        s.handle.get(ID),
        Some(recent_until(last + Duration::days(2)))
    );

    s.tee.emit(CoreEvent::SettingsChanged(Settings {
        activity_window_days: 1,
        ..Settings::default()
    }));
    assert_eq!(s.next().await.activity, RepoActivity::Inactive);
}

#[tokio::test]
async fn error_freezes_activity() {
    let last = t0() - Duration::hours(47);
    let mut s = service(last, Arc::new(NoTerminals));
    let active = recent_until(t0() + Duration::hours(1));
    assert_eq!(s.handle.get(ID), Some(active.clone()));

    s.tee.emit(CoreEvent::RepoSnapshot(error_snapshot(2, last)));
    s.assert_quiet().await;
    s.clock.advance(Duration::hours(2));
    s.assert_quiet().await;
    assert_eq!(s.handle.get(ID), Some(active));

    // A good snapshot unfreezes it.
    s.tee.emit(CoreEvent::RepoSnapshot(snapshot(3, last)));
    assert_eq!(s.next().await.activity, RepoActivity::Inactive);
}

#[tokio::test]
async fn manual_action_breaks_freeze() {
    let last = t0() - Duration::hours(1);
    let mut s = service(last, Arc::new(NoTerminals));
    assert!(matches!(
        s.handle.get(ID),
        Some(RepoActivity::Active { .. })
    ));

    s.tee.emit(CoreEvent::RepoSnapshot(error_snapshot(2, last)));
    s.assert_quiet().await;

    // User intent wins over the freeze.
    let now = s.clock.now();
    s.tee.emit(CoreEvent::RepoStateChanged {
        repo_id: ID,
        state: RepoState {
            manual_deactivated_at: Some(now),
            ..RepoState::default()
        },
    });
    assert_eq!(s.next().await.activity, RepoActivity::Inactive);

    s.tee.emit(CoreEvent::RepoStateChanged {
        repo_id: ID,
        state: RepoState {
            manual_activated_at: Some(now),
            ..RepoState::default()
        },
    });
    let RepoActivity::Active { reasons, .. } = s.next().await.activity else {
        panic!("expected Active");
    };
    assert!(reasons.contains(&ActivityReason::Manual), "{reasons:?}");

    // Still frozen otherwise: a state change without new manual times and
    // the timer leave it alone.
    s.tee.emit(CoreEvent::RepoStateChanged {
        repo_id: ID,
        state: RepoState {
            manual_activated_at: Some(now),
            card_collapsed: true,
            ..RepoState::default()
        },
    });
    s.clock.advance(Duration::days(3));
    s.assert_quiet().await;
}

#[tokio::test]
async fn container_flag_activates_repo() {
    let containers = Arc::new(FakeContainers::new());
    // Long expired: inactive until a container runs.
    let mut s = service_with(
        t0() - Duration::days(30),
        Arc::new(NoTerminals),
        containers.clone(),
    );
    assert_eq!(s.handle.get(ID), Some(RepoActivity::Inactive));

    containers.set_running(ID, true);
    containers.fire(ID, ContainerChange::Running);
    assert_eq!(
        s.next().await.activity,
        RepoActivity::Active {
            reasons: vec![ActivityReason::Container],
            until: None,
        }
    );
}

#[tokio::test]
async fn terminal_flag_keeps_active() {
    let terminals = Arc::new(FakeTerminals::new());
    let last = t0() - Duration::hours(47);
    let mut s = service(last, terminals.clone());

    terminals.set_running(ID, true);
    terminals.fire(ID);
    assert_eq!(
        s.next().await.activity,
        RepoActivity::Active {
            reasons: vec![ActivityReason::Recent, ActivityReason::Terminal],
            until: None,
        }
    );

    s.clock.advance(Duration::hours(2));
    tokio::time::timeout(WAIT, s.handle.settled())
        .await
        .unwrap();
    assert!(matches!(
        s.handle.get(ID),
        Some(RepoActivity::Active { until: None, .. })
    ));
}

#[tokio::test]
async fn expiry_closes_terminals() {
    let terminals = Arc::new(FakeTerminals::new());
    let last = t0() - Duration::hours(47);
    let mut s = service(last, terminals.clone());
    s.handle.settled().await;
    assert!(terminals.closed().is_empty());

    s.clock.advance(Duration::minutes(61));
    assert_eq!(s.next().await.activity, RepoActivity::Inactive);
    assert_eq!(terminals.closed(), vec![ID]);
}

#[tokio::test]
async fn wake_recomputes() {
    let last = t0() - Duration::hours(47);
    let mut s = service(last, Arc::new(NoTerminals));
    assert!(matches!(
        s.handle.get(ID),
        Some(RepoActivity::Active { .. })
    ));
    // The service has armed its timer (t0 + 1 h) before the machine sleeps.
    s.handle.settled().await;

    // Like a sleeping Mac: time moves, timers do not fire.
    s.clock.jump(Duration::hours(2));
    s.assert_quiet().await;

    s.wake.send(()).unwrap();
    assert_eq!(s.next().await.activity, RepoActivity::Inactive);
}

/// A pending relative wait and the sender that wakes it.
type Waiter = (Duration, oneshot::Sender<()>);

/// Like `SystemClock` on macOS: `sleep_until` turns the deadline into a
/// relative wait at arm time, and the wait only counts down on `advance`
/// (monotonic time), not on `jump` (a machine suspend moves the wall clock).
struct MonotonicClock {
    state: Mutex<(OffsetDateTime, Vec<Waiter>)>,
}

impl MonotonicClock {
    fn advance(&self, d: Duration) {
        let mut s = self.state.lock().unwrap();
        s.0 += d;
        let (due, pending): (Vec<_>, Vec<_>) = std::mem::take(&mut s.1)
            .into_iter()
            .map(|(r, tx)| (r - d, tx))
            .partition(|(r, _)| *r <= Duration::ZERO);
        s.1 = pending;
        drop(s);
        for (_, tx) in due {
            let _ = tx.send(());
        }
    }

    fn jump(&self, d: Duration) {
        self.state.lock().unwrap().0 += d;
    }
}

impl Clock for MonotonicClock {
    fn now(&self) -> OffsetDateTime {
        self.state.lock().unwrap().0
    }

    fn sleep_until(&self, t: OffsetDateTime) -> BoxFuture<()> {
        let mut s = self.state.lock().unwrap();
        let wait = t - s.0;
        if wait <= Duration::ZERO {
            return Box::pin(std::future::ready(()));
        }
        let (tx, rx) = oneshot::channel();
        s.1.push((wait, tx));
        Box::pin(async move {
            let _ = rx.await;
        })
    }
}

#[tokio::test]
async fn wake_rearms_timer() {
    let clock = Arc::new(MonotonicClock {
        state: Mutex::new((t0(), Vec::new())),
    });
    let sink = Arc::new(RecordingSink::new());
    let (wake, wake_rx) = broadcast::channel(4);
    let (handle, _tee) = ActivityService::spawn(
        clock.clone(),
        sink,
        Arc::new(NoTerminals),
        Arc::new(NoContainers),
        Arc::new(NoAgents),
        // Expires at t0 + 1 h.
        vec![(
            ID,
            None,
            RepoState::default(),
            Some(snapshot(1, t0() - Duration::hours(47))),
        )],
        2,
        wake_rx,
    );
    let mut events = handle.subscribe();
    handle.settled().await;

    // Suspend for 30 min: still before the deadline, so nothing is due, but
    // the relative sleep did not count the suspend.
    clock.jump(Duration::minutes(30));
    wake.send(()).unwrap();
    handle.settled().await;
    assert!(events.try_recv().is_err());

    // 30 min of awake time reach the deadline (t0 + 1 h on the wall clock).
    clock.advance(Duration::minutes(30));
    let e = tokio::time::timeout(WAIT, events.recv())
        .await
        .expect("timer fires on time")
        .unwrap();
    assert_eq!(e.activity, RepoActivity::Inactive);
}

// ---- Linked worktrees ----

const CHILD: RepoId = RepoId(2);

/// `ID` (last activity `parent_last`, no snapshot data for the child unless
/// `child_last`) with `CHILD` hanging under it.
fn service_with_child(
    parent_last: OffsetDateTime,
    child_state: RepoState,
    child_last: Option<OffsetDateTime>,
    terminals: Arc<dyn TerminalProvider>,
) -> Service {
    let clock = FakeClock::new(t0());
    let sink = Arc::new(RecordingSink::new());
    let (wake, wake_rx) = broadcast::channel(4);
    let child_snapshot = child_last.map(|l| RepoSnapshot {
        repo_id: CHILD,
        ..snapshot(1, l)
    });
    let (handle, tee) = ActivityService::spawn(
        clock.clone(),
        sink.clone(),
        terminals,
        Arc::new(NoContainers),
        Arc::new(NoAgents),
        vec![
            (
                ID,
                None,
                RepoState::default(),
                Some(snapshot(1, parent_last)),
            ),
            (CHILD, Some(ID), child_state, child_snapshot),
        ],
        2,
        wake_rx,
    );
    let events = handle.subscribe();
    Service {
        clock,
        sink,
        handle,
        tee,
        wake,
        events,
    }
}

#[tokio::test]
async fn child_activity_keeps_parent_active() {
    let old = t0() - Duration::days(10);
    let recent = t0() - Duration::hours(47);
    let mut s = service_with_child(
        old,
        RepoState::default(),
        Some(recent),
        Arc::new(NoTerminals),
    );
    assert_eq!(
        s.handle.get(ID),
        Some(recent_until(t0() + Duration::hours(1)))
    );

    // The timer follows the child's expiry.
    s.clock.advance(Duration::minutes(61));
    let e = s.next().await;
    assert_eq!(e.repo_id, ID);
    assert_eq!(e.activity, RepoActivity::Inactive);
}

#[tokio::test]
async fn child_terminal_keeps_parent_active() {
    let terminals = Arc::new(FakeTerminals::new());
    let old = t0() - Duration::days(10);
    let mut s = service_with_child(old, RepoState::default(), None, terminals.clone());
    assert_eq!(s.handle.get(ID), Some(RepoActivity::Inactive));

    terminals.set_running(CHILD, true);
    terminals.fire(CHILD);
    assert_eq!(
        s.next().await.activity,
        RepoActivity::Active {
            reasons: vec![ActivityReason::Terminal],
            until: None,
        }
    );
}

#[tokio::test]
async fn child_manual_activation_ignored() {
    let old = t0() - Duration::days(10);
    let state = RepoState {
        manual_activated_at: Some(t0()),
        ..RepoState::default()
    };
    let s = service_with_child(old, state, None, Arc::new(NoTerminals));
    assert_eq!(s.handle.get(ID), Some(RepoActivity::Inactive));
}

#[tokio::test]
async fn child_publishes_nothing() {
    let mut s = service_with_child(
        t0() - Duration::days(10),
        RepoState::default(),
        Some(t0()),
        Arc::new(NoTerminals),
    );
    assert_eq!(s.handle.get(CHILD), None);
    assert!(s.handle.get_all().iter().all(|e| e.repo_id != CHILD));
    // A later child input still publishes only the parent.
    s.tee.emit(CoreEvent::RepoSnapshot(RepoSnapshot {
        repo_id: CHILD,
        ..snapshot(2, t0())
    }));
    s.handle.settled().await;
    assert!(s.activity_events().iter().all(|e| e.repo_id != CHILD));
    assert_eq!(s.handle.get(CHILD), None);
}

#[tokio::test]
async fn parent_expiry_closes_child_idle_terminals() {
    let terminals = Arc::new(FakeTerminals::new());
    let mut s = service_with_child(
        t0() - Duration::hours(47),
        RepoState::default(),
        None,
        terminals.clone(),
    );
    s.handle.settled().await;
    assert!(terminals.closed().is_empty());

    s.clock.advance(Duration::minutes(61));
    assert_eq!(s.next().await.activity, RepoActivity::Inactive);
    assert_eq!(terminals.closed(), vec![ID, CHILD]);
}

fn repo_info(id: RepoId, parent: Option<RepoId>) -> RepoInfo {
    RepoInfo {
        id,
        root: format!("/tmp/ramuri-test-{}", id.0).into(),
        name: format!("r{}", id.0),
        identity: None,
        parent,
    }
}

#[tokio::test]
async fn child_input_before_repos_event_publishes_nothing() {
    let mut s = service(t0() - Duration::days(10), Arc::new(NoTerminals));
    // The child's first events beat the ReposChanged that names its parent.
    s.tee.emit(CoreEvent::RepoStateChanged {
        repo_id: CHILD,
        state: RepoState::default(),
    });
    s.tee.emit(CoreEvent::RepoSnapshot(RepoSnapshot {
        repo_id: CHILD,
        ..snapshot(1, t0())
    }));
    s.handle.settled().await;
    assert_eq!(s.handle.get(CHILD), None);
    s.tee.emit(CoreEvent::ReposChanged(vec![
        repo_info(ID, None),
        repo_info(CHILD, Some(ID)),
    ]));
    s.handle.settled().await;
    assert!(s.activity_events().iter().all(|e| e.repo_id != CHILD));
    assert_eq!(s.handle.get(CHILD), None);
    // The child's activity still counts for the parent.
    assert!(matches!(
        s.handle.get(ID),
        Some(RepoActivity::Active { .. })
    ));
}

#[tokio::test]
async fn top_level_repo_announced_once_repos_event_arrives() {
    let other = RepoId(3);
    let mut s = service(t0() - Duration::days(10), Arc::new(NoTerminals));
    s.tee.emit(CoreEvent::RepoStateChanged {
        repo_id: other,
        state: RepoState {
            manual_activated_at: Some(t0()),
            ..RepoState::default()
        },
    });
    s.handle.settled().await;
    assert_eq!(s.handle.get(other), None);
    assert!(s.activity_events().is_empty());

    s.tee.emit(CoreEvent::ReposChanged(vec![
        repo_info(ID, None),
        repo_info(other, None),
    ]));
    let e = s.next().await;
    assert_eq!(e.repo_id, other);
    assert!(matches!(e.activity, RepoActivity::Active { .. }));
    s.assert_quiet().await;
    assert_eq!(s.activity_events().len(), 1);
}

#[tokio::test]
async fn child_named_by_repos_first_counts_for_parent() {
    let mut s = service(t0() - Duration::days(10), Arc::new(NoTerminals));
    assert_eq!(s.handle.get(ID), Some(RepoActivity::Inactive));
    s.tee.emit(CoreEvent::ReposChanged(vec![
        repo_info(ID, None),
        repo_info(CHILD, Some(ID)),
    ]));
    s.handle.settled().await;
    s.tee.emit(CoreEvent::RepoSnapshot(RepoSnapshot {
        repo_id: CHILD,
        ..snapshot(1, t0())
    }));
    let e = s.next().await;
    assert_eq!(e.repo_id, ID);
    assert!(matches!(e.activity, RepoActivity::Active { .. }));
    s.assert_quiet().await;
    assert!(s.activity_events().iter().all(|e| e.repo_id != CHILD));
    assert_eq!(s.handle.get(CHILD), None);
}

#[tokio::test]
async fn top_level_named_by_repos_first_announced_on_first_input() {
    let other = RepoId(3);
    let mut s = service(t0() - Duration::days(10), Arc::new(NoTerminals));
    s.tee.emit(CoreEvent::ReposChanged(vec![
        repo_info(ID, None),
        repo_info(other, None),
    ]));
    s.handle.settled().await;
    assert!(s.activity_events().is_empty());
    s.tee.emit(CoreEvent::RepoStateChanged {
        repo_id: other,
        state: RepoState {
            manual_activated_at: Some(t0()),
            ..RepoState::default()
        },
    });
    let e = s.next().await;
    assert_eq!(e.repo_id, other);
    assert!(matches!(e.activity, RepoActivity::Active { .. }));
}

// ---- Core level ----

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

fn options(clock: Arc<FakeClock>, terminals: Arc<dyn TerminalProvider>) -> CoreOptions {
    CoreOptions {
        tuning: Tuning {
            debounce_quiet: StdDuration::from_millis(20),
            debounce_max: StdDuration::from_millis(80),
            ..Tuning::default()
        },
        clock,
        terminals,
        ..CoreOptions::default()
    }
}

fn start(data_dir: &Path, sink: &Arc<RecordingSink>, opts: CoreOptions) -> Core {
    Core::start_with(data_dir.to_path_buf(), sink.clone(), None, opts).expect("core starts")
}

fn add_one(core: &Core, root: &Path) -> RepoId {
    let result = core.add_repos(&[root.to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    result.added[0].id
}

fn wait_fresh(sink: &RecordingSink, id: RepoId) -> RepoSnapshot {
    let e = sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );
    match e {
        CoreEvent::RepoSnapshot(s) => s,
        _ => unreachable!(),
    }
}

fn wait_activity(
    sink: &RecordingSink,
    start: usize,
    id: RepoId,
    pred: impl Fn(&RepoActivity) -> bool,
) -> RepoActivity {
    match sink.wait_for_after(
        start,
        |e| matches!(e, CoreEvent::RepoActivity(a) if a.repo_id == id && pred(&a.activity)),
        WAIT,
    ) {
        CoreEvent::RepoActivity(a) => a.activity,
        _ => unreachable!(),
    }
}

#[test]
fn added_repo_is_active_manual() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let old = OffsetDateTime::now_utc() - Duration::days(30);
    repo.commit_at("initial", &format!("@{} +0000", old.unix_timestamp()));
    let data_dir = tempfile::tempdir().unwrap();
    let clock = FakeClock::new(OffsetDateTime::now_utc());
    let now = clock.now();

    let sink = Arc::new(RecordingSink::new());
    let core = start(
        data_dir.path(),
        &sink,
        options(clock.clone(), Arc::new(NoTerminals)),
    );
    let id = add_one(&core, repo.path());
    let manual = RepoActivity::Active {
        reasons: vec![ActivityReason::Manual],
        until: Some(now + Duration::days(2)),
    };
    assert_eq!(wait_activity(&sink, 0, id, |_| true), manual);
    let fresh = wait_fresh(&sink, id);
    let last = fresh.data.unwrap().last_activity.unwrap();
    assert!(last < now - Duration::days(20), "backdated reflog: {last}");

    assert_eq!(core.activity(id), Some(manual.clone()));
    assert_eq!(
        core.get_activity(),
        vec![RepoActivityEntry {
            repo_id: id,
            activity: manual
        }]
    );
    assert_eq!(
        core.get_repo_state(id).unwrap().manual_activated_at,
        Some(now)
    );
    rt.block_on(core.shutdown());
}

#[test]
fn deactivate_closes_terminals_first() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("initial");
    let data_dir = tempfile::tempdir().unwrap();
    let clock = FakeClock::new(OffsetDateTime::now_utc());
    let terminals = Arc::new(FakeTerminals::new());

    let sink = Arc::new(RecordingSink::new());
    let core = start(
        data_dir.path(),
        &sink,
        options(clock.clone(), terminals.clone()),
    );
    let id = add_one(&core, repo.path());
    wait_fresh(&sink, id);

    let closed_at = Arc::new(Mutex::new(None));
    {
        let closed_at = closed_at.clone();
        let sink = sink.clone();
        // The first call (the deactivation itself); the activity service
        // closes again when the repo turns inactive.
        terminals.set_on_close(move |_| {
            closed_at.lock().unwrap().get_or_insert(sink.len());
        });
    }
    clock.advance(Duration::minutes(1));
    let d = clock.now();
    let start_len = sink.len();
    let state = core.deactivate_repo(id).unwrap();
    assert_eq!(state.manual_deactivated_at, Some(d));
    assert_eq!(state.manual_activated_at, None);
    assert_eq!(terminals.closed().first(), Some(&id));

    let events = sink.events();
    let changed_idx = events
        .iter()
        .enumerate()
        .skip(start_len)
        .find(|(_, e)| {
            matches!(e, CoreEvent::RepoStateChanged { repo_id, state }
                if *repo_id == id && state.manual_deactivated_at == Some(d))
        })
        .map(|(i, _)| i)
        .expect("RepoStateChanged with manualDeactivatedAt");
    let closed_idx = closed_at.lock().unwrap().expect("close_terminals called");
    assert!(closed_idx <= changed_idx, "{closed_idx} > {changed_idx}");
    wait_activity(&sink, start_len, id, |a| *a == RepoActivity::Inactive);
    // Active -> Inactive closes once more (idempotent).
    assert_eq!(terminals.closed(), vec![id, id]);

    let start_len = sink.len();
    let state = core.activate_repo(id).unwrap();
    assert_eq!(state.manual_deactivated_at, None);
    assert_eq!(state.manual_activated_at, Some(d));
    wait_activity(
        &sink,
        start_len,
        id,
        |a| matches!(a, RepoActivity::Active { reasons, .. } if reasons.contains(&ActivityReason::Manual)),
    );
    rt.block_on(core.shutdown());
}

#[tokio::test]
async fn agent_on_child_worktree_activates_parent() {
    let agents = Arc::new(FakeAgents::new());
    let old = t0() - Duration::days(10);
    let clock = FakeClock::new(t0());
    let sink = Arc::new(RecordingSink::new());
    let (_wake, wake_rx) = broadcast::channel(4);
    let (handle, _tee) = ActivityService::spawn(
        clock,
        sink,
        Arc::new(NoTerminals),
        Arc::new(NoContainers),
        agents.clone(),
        vec![
            (ID, None, RepoState::default(), Some(snapshot(1, old))),
            (
                CHILD,
                Some(ID),
                RepoState::default(),
                Some(RepoSnapshot {
                    repo_id: CHILD,
                    ..snapshot(1, old)
                }),
            ),
        ],
        2,
        wake_rx,
    );
    let mut events = handle.subscribe();
    assert_eq!(handle.get(ID), Some(RepoActivity::Inactive));

    agents.set_active(CHILD, true);
    let e = tokio::time::timeout(WAIT, events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(e.repo_id, ID);
    assert_eq!(
        e.activity,
        RepoActivity::Active {
            reasons: vec![ActivityReason::Agent],
            until: None,
        }
    );

    agents.set_active(CHILD, false);
    let e = tokio::time::timeout(WAIT, events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(e.repo_id, ID);
    assert_eq!(e.activity, RepoActivity::Inactive);
}
