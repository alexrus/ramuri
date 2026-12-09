mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use ramuri_core::agents::{AgentsConfig, HooksStatus};
use ramuri_core::docker::{
    ContainerAction, ContainerKey, DockerError, GroupAction, LogRange, LogStreamId, LogTarget,
};
use ramuri_core::runtime::{CoreEvent, ErrorKind, JobId, RepoSnapshot, RunError, SnapshotStatus};
use ramuri_core::{
    load_repo_state, load_settings, repo_dir, resolve_login_env, ActivityReason, BaseInfo,
    BaseSource, Core, CoreOptions, Head, Operation, ProcEnv, Registry, RepoActivity, RepoData,
    RepoId, ScanError, Tuning, WorktreeCounts,
};
use serde_json::json;
use support::agents::FakeAgents;
use support::containers::FakeContainers;
use support::sink::RecordingSink;
use support::TestRepo;
use tokio::runtime::Runtime;

const WAIT: Duration = Duration::from_secs(15);

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

/// Short debounce; the wake tick stays long unless a test shortens it.
fn options() -> CoreOptions {
    CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        ..CoreOptions::default()
    }
}

fn start(data_dir: &Path, sink: &Arc<RecordingSink>, selected: Option<RepoId>) -> Core {
    start_opts(data_dir, sink, selected, options())
}

fn start_opts(
    data_dir: &Path,
    sink: &Arc<RecordingSink>,
    selected: Option<RepoId>,
    opts: CoreOptions,
) -> Core {
    Core::start_with(data_dir.to_path_buf(), sink.clone(), selected, opts).expect("core starts")
}

fn repo_with_commit() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("initial");
    repo
}

fn add_one(core: &Core, root: &Path) -> RepoId {
    let result = core.add_repos(&[root.to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    result.added[0].id
}

fn snap(e: &CoreEvent) -> Option<&RepoSnapshot> {
    match e {
        CoreEvent::RepoSnapshot(s) => Some(s),
        _ => None,
    }
}

fn is_fresh(s: &RepoSnapshot) -> bool {
    s.status == SnapshotStatus::Fresh && !s.scanning
}

fn is_missing(s: &RepoSnapshot) -> bool {
    matches!(
        s.status,
        SnapshotStatus::Error {
            kind: ErrorKind::FolderMissing,
            ..
        }
    )
}

/// First snapshot of `id` at event index >= `start` matching `pred`.
fn wait_snap(
    sink: &RecordingSink,
    id: RepoId,
    start: usize,
    pred: impl Fn(&RepoSnapshot) -> bool,
) -> RepoSnapshot {
    let e = sink.wait_for_after(
        start,
        |e| snap(e).is_some_and(|s| s.repo_id == id && pred(s)),
        WAIT,
    );
    snap(&e).unwrap().clone()
}

fn sample_data() -> RepoData {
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
        last_activity: None,
    }
}

#[test]
fn startup_publishes_cached_then_fresh() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();

    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    let id = add_one(&core, repo.path());
    wait_snap(&sink, id, 0, is_fresh);
    rt.block_on(core.shutdown());

    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, Some(id));
    let first = wait_snap(&sink, id, 0, |_| true);
    assert_eq!(first.status, SnapshotStatus::Cached);
    assert_eq!(first.version, 1);
    assert!(first.data.is_some());
    let fresh = wait_snap(&sink, id, 0, is_fresh);
    assert!(fresh.version > 1);
    assert_eq!(core.list_repos().len(), 1);
    assert_eq!(core.get_snapshots().len(), 1);
    rt.block_on(core.shutdown());
}

static SCANS_NOW: AtomicUsize = AtomicUsize::new(0);
static SCANS_HIGH: AtomicUsize = AtomicUsize::new(0);
static SCAN_ORDER: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Counts concurrent scans and records the order in which they start; only
/// `selected_repo_scanned_first` uses it.
fn counting_scan(_env: &ProcEnv, root: &Path, _base: Option<&str>) -> Result<RepoData, ScanError> {
    SCAN_ORDER.lock().unwrap().push(root.to_path_buf());
    let now = SCANS_NOW.fetch_add(1, Ordering::SeqCst) + 1;
    SCANS_HIGH.fetch_max(now, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));
    SCANS_NOW.fetch_sub(1, Ordering::SeqCst);
    Ok(sample_data())
}

#[test]
fn selected_repo_scanned_first() {
    let rt = runtime();
    let _guard = rt.enter();
    let repos: Vec<TestRepo> = (0..30).map(|_| TestRepo::new()).collect();
    let data = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = repos.iter().map(|r| r.path().to_path_buf()).collect();
    let added = Registry::load(data.path(), resolve_login_env().unwrap())
        .add_repos(&paths)
        .added;
    assert_eq!(added.len(), 30);
    let selected = added[29].id;

    let sink = Arc::new(RecordingSink::new());
    let mut opts = options();
    opts.scan_fn = counting_scan;
    let core = start_opts(data.path(), &sink, Some(selected), opts);
    for info in &added {
        wait_snap(&sink, info.id, 0, is_fresh);
    }
    // The limiter grants the selected repo the first slot, but the second
    // slot is granted right after it, so the two scans race to start (and to
    // publish `scanning`). The selected repo must be in that first pair.
    let order = SCAN_ORDER.lock().unwrap().clone();
    assert!(order.len() >= 30, "every repo scanned: {}", order.len());
    let selected_root = &added[29].root;
    assert!(
        order[..2].contains(selected_root),
        "selected repo not in the first two scans: {:?}",
        &order[..2]
    );
    let high = SCANS_HIGH.load(Ordering::SeqCst);
    assert!((1..=2).contains(&high), "scan high-water mark {high}");
    rt.block_on(core.shutdown());
}

#[test]
fn add_emits_events() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);

    let id = add_one(&core, repo.path());
    let added = sink.wait_for(|e| matches!(e, CoreEvent::ReposAdded(_)), WAIT);
    let CoreEvent::ReposAdded(result) = added else {
        unreachable!()
    };
    assert_eq!(result.added[0].id, id);
    let changed = sink.wait_for(|e| matches!(e, CoreEvent::ReposChanged(_)), WAIT);
    let CoreEvent::ReposChanged(list) = changed else {
        unreachable!()
    };
    assert_eq!(list.iter().map(|r| r.id).collect::<Vec<_>>(), vec![id]);
    wait_snap(&sink, id, 0, is_fresh);
    assert!(core.handle(id).is_some());
    assert_eq!(core.list_repos(), list);

    // Adding it again is skipped; no new repo.
    let again = core.add_repos(&[repo.path().to_path_buf()]);
    assert!(again.added.is_empty());
    assert_eq!(again.skipped.len(), 1);
    rt.block_on(core.shutdown());
}

#[test]
fn remove_stops_and_deletes_cache() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    let id = add_one(&core, repo.path());
    wait_snap(&sink, id, 0, is_fresh);
    assert!(repo_dir(data.path(), id).exists());

    let before = sink.len();
    core.remove_repo(id).unwrap();
    sink.wait_for_after(
        before,
        |e| matches!(e, CoreEvent::ReposChanged(list) if list.is_empty()),
        WAIT,
    );
    assert!(!repo_dir(data.path(), id).exists());
    assert!(core.handle(id).is_none());
    assert!(core.list_repos().is_empty());
    assert!(core.get_snapshots().is_empty());

    let after = sink.snapshots(id).len();
    repo.write("b.txt", "b\n");
    core.reconcile_all();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(sink.snapshots(id).len(), after);
    assert!(!repo_dir(data.path(), id).exists());
    assert!(core.remove_repo(id).is_err());
    rt.block_on(core.shutdown());
}

#[test]
fn base_override_rescans() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    repo.git(&["branch", "dev"]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    let id = add_one(&core, repo.path());
    let first = wait_snap(&sink, id, 0, is_fresh);

    let before = sink.len();
    let state = core
        .update_repo_state(id, json!({"baseOverride": "dev"}))
        .unwrap();
    assert_eq!(state.base_override.as_deref(), Some("dev"));
    sink.wait_for_after(
        before,
        |e| matches!(e, CoreEvent::RepoStateChanged { repo_id, state } if *repo_id == id && state.base_override.as_deref() == Some("dev")),
        WAIT,
    );
    let fresh = wait_snap(&sink, id, before, is_fresh);
    assert!(fresh.version > first.version);
    assert_eq!(
        fresh.data.unwrap().base,
        Some(BaseInfo {
            name: "dev".into(),
            source: BaseSource::Override,
        })
    );
    assert_eq!(
        core.get_repo_state(id).unwrap().base_override.as_deref(),
        Some("dev")
    );
    assert_eq!(
        load_repo_state(data.path(), id).base_override.as_deref(),
        Some("dev")
    );
    assert!(core
        .update_repo_state(RepoId(999), json!({"baseOverride": "x"}))
        .is_err());
    rt.block_on(core.shutdown());
}

#[test]
fn settings_patch_emits() {
    let rt = runtime();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    assert_eq!(core.get_settings().ui.sidebar_width, 350);

    let next = core
        .update_settings(json!({"ui": {"sidebarWidth": 400}}))
        .unwrap();
    assert_eq!(next.ui.sidebar_width, 400);
    sink.wait_for(
        |e| matches!(e, CoreEvent::SettingsChanged(s) if s.ui.sidebar_width == 400),
        WAIT,
    );
    assert_eq!(core.get_settings(), next);
    assert_eq!(load_settings(data.path()), next);
    rt.block_on(core.shutdown());
}

#[test]
fn missing_folder_restored_by_tick() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let mut opts = options();
    opts.tuning.wake_tick = Duration::from_millis(100);
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, repo.path());
    wait_snap(&sink, id, 0, is_fresh);

    let moved = repo.path().with_extension("moved");
    let before = sink.len();
    fs::rename(repo.path(), &moved).unwrap();
    wait_snap(&sink, id, before, is_missing);

    let before = sink.len();
    fs::rename(&moved, repo.path()).unwrap();
    wait_snap(&sink, id, before, is_fresh);
    rt.block_on(core.shutdown());
}

/// Restores a directory's permissions on drop, so a failed test still lets
/// the temp dirs be deleted.
struct RestoreMode(PathBuf);

impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[test]
fn inaccessible_root_not_reconciled_every_tick() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let outer = tempfile::tempdir().unwrap();
    let parent = outer.path().canonicalize().unwrap().join("parent");
    fs::create_dir(&parent).unwrap();
    let root = parent.join("repo");
    fs::rename(repo.path(), &root).unwrap();

    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let mut opts = options();
    opts.tuning.wake_tick = Duration::from_millis(50);
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, &root);
    wait_snap(&sink, id, 0, is_fresh);

    // The root cannot be stat'ed (EACCES), like a folder macOS privacy
    // settings deny: it is neither present nor missing.
    let before = sink.len();
    let restore = RestoreMode(parent.clone());
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o000)).unwrap();
    core.reconcile_all();
    wait_snap(&sink, id, before, |s| {
        !s.scanning
            && matches!(
                s.status,
                SnapshotStatus::Error {
                    kind: ErrorKind::Unreadable,
                    ..
                }
            )
    });
    // Let a reconcile already in flight settle.
    std::thread::sleep(Duration::from_millis(200));

    let settled = sink.snapshots(id).len();
    // Ten ticks: the root check must not reconcile the repo again.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        sink.snapshots(id).len(),
        settled,
        "an inaccessible root was reconciled on a tick"
    );

    rt.block_on(core.shutdown());
    drop(restore);
    fs::rename(&root, repo.path()).unwrap();
}

#[test]
fn wake_broadcast_fires() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let skew = Arc::new(AtomicU64::new(0));
    let mut opts = options();
    opts.tuning.wake_tick = Duration::from_millis(50);
    opts.wall_clock = {
        let skew = skew.clone();
        Arc::new(move || SystemTime::now() + Duration::from_secs(skew.load(Ordering::SeqCst)))
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, repo.path());
    wait_snap(&sink, id, 0, is_fresh);

    let mut wake = core.subscribe_wake();
    // Ticks without a clock gap are not wakes.
    std::thread::sleep(Duration::from_millis(300));
    assert!(wake.try_recv().is_err());

    let before = sink.len();
    skew.store(60, Ordering::SeqCst);
    rt.block_on(async {
        tokio::time::timeout(WAIT, wake.recv())
            .await
            .expect("wake broadcast")
            .unwrap()
    });
    // `reconcile_all` rescans the repo.
    let scanning = wait_snap(&sink, id, before, |s| s.scanning);
    wait_snap(&sink, id, before, |s| {
        is_fresh(s) && s.version > scanning.version
    });
    rt.block_on(core.shutdown());
}

#[test]
fn shutdown_flushes_activity() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    let id = add_one(&core, repo.path());
    let first = wait_snap(&sink, id, 0, is_fresh);
    assert!(load_repo_state(data.path(), id)
        .watcher_activity_at
        .is_none());

    repo.write("b.txt", "b\n");
    // The watcher saw the edit once a scan reports the new file.
    wait_snap(&sink, id, 0, |s| {
        is_fresh(s) && s.version > first.version && s.data.as_ref().unwrap().worktree.untracked == 1
    });
    // Flushes happen at most once a minute: not yet.
    assert!(load_repo_state(data.path(), id)
        .watcher_activity_at
        .is_none());
    rt.block_on(core.shutdown());
    assert!(load_repo_state(data.path(), id)
        .watcher_activity_at
        .is_some());
    // Idempotent.
    rt.block_on(core.shutdown());
}

#[test]
fn locate_restarts_actor() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    let id = add_one(&core, repo.path());
    let fresh = wait_snap(&sink, id, 0, is_fresh);

    let moved_dir = tempfile::tempdir().unwrap();
    let moved = moved_dir.path().canonicalize().unwrap().join("moved");
    fs::rename(repo.path(), &moved).unwrap();
    let info = core.locate_repo(id, &moved).unwrap();
    assert_eq!(info.root, moved);
    // Versions keep increasing across the restart.
    let next = wait_snap(&sink, id, 0, |s| is_fresh(s) && s.version > fresh.version);
    assert!(next.version > fresh.version);
    assert_eq!(core.handle(id).unwrap().current().version, next.version);
    assert_eq!(core.list_repos()[0].root, moved);
    rt.block_on(core.shutdown());
    fs::rename(&moved, repo.path()).unwrap();
}

#[test]
fn selection_and_cancel() {
    let rt = runtime();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, Some(RepoId(3)));
    let selected = core.subscribe_selected();
    assert_eq!(*selected.borrow(), Some(RepoId(3)));
    core.set_selected_repo(Some(RepoId(4)));
    assert_eq!(*selected.borrow(), Some(RepoId(4)));
    assert!(matches!(
        core.cancel_git_job(RepoId(4), JobId(1)),
        Err(RunError::RepoRemoved)
    ));
    rt.block_on(core.shutdown());
}

#[test]
fn deactivate_stops_running_containers() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let containers = Arc::new(FakeContainers::new());
    let opts = CoreOptions {
        containers: containers.clone(),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, repo.path());
    containers.set_running(id, true);

    let state = core.deactivate_repo(id).unwrap();
    assert!(state.manual_deactivated_at.is_some());
    assert_eq!(containers.stopped(), vec![id]);
    rt.block_on(core.shutdown());
    // Quit never stops containers.
    assert_eq!(containers.stopped(), vec![id]);
}

#[test]
fn container_methods_unavailable_without_docker() {
    let rt = runtime();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    let repo = RepoId(1);
    let key = ContainerKey {
        project: "shop".into(),
        service: "api".into(),
        number: 1,
    };
    let na = Err(DockerError::NotAvailable);

    assert!(core.list_containers().groups.is_empty());
    assert!(core.running_containers(repo).is_empty());
    assert_eq!(
        rt.block_on(core.container_action(repo, &key, ContainerAction::Stop, None)),
        na
    );
    assert_eq!(
        rt.block_on(core.group_action(repo, "shop", GroupAction::Stop, None)),
        na
    );
    let target = LogTarget::Container {
        repo,
        key: key.clone(),
    };
    let sink_out: Arc<dyn ramuri_core::OutputSink> = Arc::new(NullOutput);
    assert_eq!(
        core.attach_container_logs(target, LogRange::Tail, false, sink_out)
            .map(|_| ()),
        na
    );
    assert_eq!(core.detach_container_logs(LogStreamId(1)), na);
    assert_eq!(
        rt.block_on(core.container_details(repo, &key)).map(|_| ()),
        na
    );
    assert_eq!(
        rt.block_on(core.container_stats(repo, &key)).map(|_| ()),
        na
    );
    assert_eq!(
        core.open_container_shell(repo, &key),
        Err(DockerError::NotAvailable.to_string())
    );
    rt.block_on(core.shutdown());
}

struct NullOutput;

impl ramuri_core::OutputSink for NullOutput {
    fn frame(&self, _offset: u64, _bytes: &[u8]) -> bool {
        true
    }

    fn resync(&self) {}
}

/// Fake `docker` for discovery: no containers, events block, and
/// `compose config` prints the project `tools` with service `api`.
fn discovery_docker(d: &Path) {
    std::fs::write(d.join("config.json"), r#"{"currentContext":"default"}"#).unwrap();
    let script = r#"case "$1" in
  ps) ;;
  events) case "$*" in *--until*) ;; *) exec sleep 60;; esac;;
  compose) printf '%s' '{"name":"tools","services":{"api":{}}}';;
esac"#;
    support::fake_cli::fake_cli_streaming(d, "docker", script);
}

#[test]
fn discovery_toggles_apply_in_settings_order() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    repo.write("tools/compose.yaml", "services: {}\n");
    let d = tempfile::tempdir().unwrap();
    discovery_docker(d.path());
    let base = support::query_env();
    let env = ProcEnv {
        path: format!("{}:{}", d.path().display(), base.path.to_string_lossy()).into(),
        ..base
    };
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        env: Some(env),
        docker: Some(ramuri_core::docker::DockerConfig {
            relist_debounce: Duration::from_millis(20),
            retry: Duration::from_millis(50),
            context_poll: Duration::from_millis(50),
            context_file: Some(d.path().join("config.json")),
        }),
        ..options()
    };
    let core = Arc::new(start_opts(data.path(), &sink, None, opts));
    add_one(&core, repo.path());
    let shown = |core: &Core| {
        core.list_containers()
            .groups
            .iter()
            .any(|g| g.project == "tools" && g.not_created)
    };
    wait_until_core("discovered", || shown(&core));
    for round in 0..8 {
        let threads: Vec<_> = (0..4)
            .map(|t| {
                let core = core.clone();
                std::thread::spawn(move || {
                    for i in 0..25 {
                        let on = (i + t) % 2 == 0;
                        core.update_settings(json!({ "dockerShowComposeFiles": on }))
                            .unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // The service ends in the state the settings were last written with.
        if core.get_settings().docker_show_compose_files {
            wait_until_core("discovered again", || shown(&core));
        } else {
            std::thread::sleep(Duration::from_millis(200));
            assert!(!shown(&core), "round {round}: setting off, group shown");
        }
    }
    let core = Arc::into_inner(core).unwrap();
    rt.block_on(core.shutdown());
}

fn wait_until_core(what: &str, f: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + WAIT;
    while !f() {
        assert!(std::time::Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn agent_ts(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

#[test]
fn agent_on_worktree_keeps_parent_active() {
    let rt = runtime();
    let _guard = rt.enter();
    let main = repo_with_commit();
    let siblings = tempfile::tempdir().unwrap();
    let wt = siblings.path().canonicalize().unwrap().join("wt");
    main.git(&["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "feat"]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let agents = Arc::new(FakeAgents::new());
    let opts = CoreOptions {
        agents: agents.clone(),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let parent = add_one(&core, main.path());
    wait_until_core("child entry", || {
        core.list_repos().iter().any(|r| r.parent == Some(parent))
    });
    let child = core
        .list_repos()
        .into_iter()
        .find(|r| r.parent == Some(parent))
        .unwrap()
        .id;
    let has_agent = |id: RepoId| {
        matches!(
            core.activity(id),
            Some(RepoActivity::Active { reasons, .. }) if reasons.contains(&ActivityReason::Agent)
        )
    };
    assert!(!has_agent(parent));

    // `set_active` also fires the callbacks: no sleep needed, only polling.
    agents.set_active(child, true);
    wait_until_core("parent has the agent reason", || has_agent(parent));
    agents.set_active(child, false);
    wait_until_core("parent lost the agent reason", || !has_agent(parent));
    rt.block_on(core.shutdown());
}

#[test]
fn resume_agent_refuses_working() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let claude = tempfile::tempdir().unwrap();
    let events = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        agents_config: Some(AgentsConfig {
            claude_dirs: vec![claude.path().to_path_buf()],
            codex_dirs: Vec::new(),
            events_dir: events.path().to_path_buf(),
            tick: Duration::from_secs(1),
            startup_window: Duration::from_secs(24 * 3600),
            notify_cache_expiring: true,
            notify_waiting: false,
        }),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, repo.path());
    let root = core
        .list_repos()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap()
        .root;
    let folder = claude.path().join("projects").join("-repo");
    fs::create_dir_all(&folder).unwrap();
    let line = json!({
        "type": "user", "isSidechain": false, "sessionId": "s1",
        "cwd": root, "entrypoint": "cli",
        "timestamp": agent_ts(time::OffsetDateTime::now_utc()),
        "message": {"role": "user", "content": "Go"}
    });
    fs::write(folder.join("s1.jsonl"), format!("{line}\n")).unwrap();
    // Re-announce the repos so the service scans with the transcript in place.
    wait_until_core("agent listed", || {
        core.list_agents()
            .agents
            .iter()
            .any(|a| a.session_id == "s1")
    });

    assert_eq!(
        core.resume_agent("s1"),
        Err("Agent is still running".to_owned())
    );
    assert!(core.resume_agent("nope").is_err());
    assert!(core.agent_detail("s1").is_some());
    rt.block_on(core.shutdown());
}

#[test]
fn agent_hooks_status_resyncs_service_after_external_edit() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let claude = tempfile::tempdir().unwrap();
    let events = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        agents_config: Some(AgentsConfig {
            claude_dirs: vec![claude.path().to_path_buf()],
            codex_dirs: Vec::new(),
            events_dir: events.path().to_path_buf(),
            tick: Duration::from_secs(1),
            startup_window: Duration::from_secs(24 * 3600),
            notify_cache_expiring: true,
            notify_waiting: false,
        }),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, repo.path());
    let root = core
        .list_repos()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap()
        .root;
    let folder = claude.path().join("projects").join("-repo");
    fs::create_dir_all(&folder).unwrap();
    let line = json!({
        "type": "user", "isSidechain": false, "sessionId": "s1",
        "cwd": root, "entrypoint": "cli",
        "timestamp": agent_ts(time::OffsetDateTime::now_utc() - time::Duration::seconds(5)),
        "message": {"role": "user", "content": "Go"}
    });
    fs::write(folder.join("s1.jsonl"), format!("{line}\n")).unwrap();
    let hook = json!({
        "session_id": "s1", "cwd": root, "hook_event_name": "Notification",
        "notification_type": "idle_prompt", "message": "waiting"
    });
    let tmp = events.path().join(".h.tmp");
    fs::write(&tmp, hook.to_string()).unwrap();
    fs::rename(&tmp, events.path().join("1-1.json")).unwrap();
    let hooks_active = || {
        core.list_agents()
            .agents
            .iter()
            .find(|a| a.session_id == "s1")
            .map(|a| a.hooks_active)
    };
    wait_until_core("agent listed", || hooks_active() == Some(false));

    // Installed outside Ramuri: reading the status resyncs the service.
    let settings = claude.path().join("settings.json");
    ramuri_core::agents::install::install(&settings, events.path()).unwrap();
    // Hooks without the CLAUDE.md section: they work, but Install is offered.
    assert_eq!(core.agent_hooks_status()[0].status, HooksStatus::Outdated);
    wait_until_core("hooks active", || hooks_active() == Some(true));
    ramuri_core::agents::claude_md::install(&claude.path().join("CLAUDE.md")).unwrap();
    assert_eq!(core.agent_hooks_status()[0].status, HooksStatus::Installed);

    ramuri_core::agents::install::remove(&settings).unwrap();
    ramuri_core::agents::claude_md::remove(&claude.path().join("CLAUDE.md")).unwrap();
    assert_eq!(
        core.agent_hooks_status()[0].status,
        HooksStatus::NotInstalled
    );
    wait_until_core("hooks inactive", || hooks_active() == Some(false));
    rt.block_on(core.shutdown());
}

#[test]
fn agent_methods_empty_without_service() {
    let rt = runtime();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink, None);
    assert!(core.list_agents().agents.is_empty());
    assert!(core.agent_detail("x").is_none());
    assert!(core.agent_hooks_status().is_empty());
    assert!(core.agent_hooks_preview("/x").is_err());
    assert!(core.install_agent_hooks("/x").is_err());
    assert!(core.remove_agent_hooks("/x").is_err());
    assert!(core.resume_agent("x").is_err());
    rt.block_on(core.shutdown());
}

#[test]
fn agent_hooks_per_claude_dir() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let a = base.path().canonicalize().unwrap().join("claude a");
    let b = base.path().canonicalize().unwrap().join("claude b");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    let events = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        agents_config: Some(AgentsConfig {
            claude_dirs: vec![a.clone()],
            codex_dirs: Vec::new(),
            events_dir: events.path().to_path_buf(),
            tick: Duration::from_secs(1),
            startup_window: Duration::from_secs(24 * 3600),
            notify_cache_expiring: true,
            notify_waiting: false,
        }),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, repo.path());
    let root = core
        .list_repos()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap()
        .root;
    let a_str = a.to_string_lossy().into_owned();
    let b_str = b.to_string_lossy().into_owned();
    assert_eq!(core.agent_hooks_status().len(), 1);

    // Extra dir from the settings (the default listed again is dropped).
    core.update_settings(json!({"agentsClaudeDirs": [b_str, a_str]}))
        .unwrap();
    let rows = core.agent_hooks_status();
    let dirs: Vec<&str> = rows.iter().map(|r| r.dir.as_str()).collect();
    assert_eq!(dirs, [a_str.as_str(), b_str.as_str()]);
    assert_eq!(
        rows[1].config_path,
        b.join("settings.json").to_string_lossy()
    );
    assert!(rows.iter().all(|r| r.status == HooksStatus::NotInstalled));
    // No `projects` yet in the extra dir (the UI warns), nothing created.
    assert!(!rows[1].has_sessions);
    assert!(!b.join("projects").exists());

    // Sessions of the extra dir show up with their dir.
    let folder = b.join("projects").join("-repo");
    fs::create_dir_all(&folder).unwrap();
    let line = json!({
        "type": "user", "isSidechain": false, "sessionId": "s2",
        "cwd": root, "entrypoint": "cli",
        "timestamp": agent_ts(time::OffsetDateTime::now_utc()),
        "message": {"role": "user", "content": "Go"}
    });
    fs::write(folder.join("s2.jsonl"), format!("{line}\n")).unwrap();
    wait_until_core("agent of the extra dir", || {
        core.list_agents()
            .agents
            .iter()
            .any(|x| x.session_id == "s2" && x.home_dir == b)
    });

    assert!(core.agent_hooks_status()[1].has_sessions);

    // Install touches only that dir.
    let preview = core.agent_hooks_preview(&b_str).unwrap();
    assert!(preview.config.contains("UserPromptSubmit"));
    assert_eq!(preview.instructions, ramuri_core::agents::claude_md::BLOCK);
    fs::write(b.join("CLAUDE.md"), "# Mine\n").unwrap();
    core.install_agent_hooks(&b_str).unwrap();
    assert!(b.join("settings.json").exists());
    assert!(!a.join("settings.json").exists());
    assert!(!a.join("CLAUDE.md").exists());
    assert!(fs::read_to_string(b.join("CLAUDE.md"))
        .unwrap()
        .starts_with("# Mine\n\n<!-- ramuri:begin v1"));
    let rows = core.agent_hooks_status();
    assert_eq!(rows[0].status, HooksStatus::NotInstalled);
    assert_eq!(rows[1].status, HooksStatus::Installed);
    assert_eq!(
        rows[1].instructions_path,
        b.join("CLAUDE.md").to_string_lossy()
    );

    // Only listed dirs.
    let other = base.path().join("other");
    fs::create_dir_all(&other).unwrap();
    let other_str = other.to_string_lossy().into_owned();
    assert!(core.install_agent_hooks(&other_str).is_err());
    assert!(core.remove_agent_hooks(&other_str).is_err());
    assert!(core.agent_hooks_preview(&other_str).is_err());
    assert!(!other.join("settings.json").exists());

    core.remove_agent_hooks(&b_str).unwrap();
    assert_eq!(
        core.agent_hooks_status()[1].status,
        HooksStatus::NotInstalled
    );
    assert_eq!(fs::read_to_string(b.join("CLAUDE.md")).unwrap(), "# Mine\n");

    // A leftover section without hooks still offers Install (then Remove).
    ramuri_core::agents::claude_md::install(&b.join("CLAUDE.md")).unwrap();
    assert_eq!(core.agent_hooks_status()[1].status, HooksStatus::Outdated);
    // Remove cleans CLAUDE.md even when settings.json cannot be edited.
    fs::write(b.join("settings.json"), "{ // comment").unwrap();
    assert!(core.remove_agent_hooks(&b_str).is_err());
    assert_eq!(fs::read_to_string(b.join("CLAUDE.md")).unwrap(), "# Mine\n");
    fs::remove_file(b.join("settings.json")).unwrap();

    // Dropped from the settings: its row and sessions go.
    core.update_settings(json!({"agentsClaudeDirs": []}))
        .unwrap();
    assert_eq!(core.agent_hooks_status().len(), 1);
    wait_until_core("extra dir sessions dropped", || {
        !core
            .list_agents()
            .agents
            .iter()
            .any(|x| x.session_id == "s2")
    });
    rt.block_on(core.shutdown());
}

#[test]
fn focus_dead_session_errors() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = repo_with_commit();
    let data = tempfile::tempdir().unwrap();
    let claude = tempfile::tempdir().unwrap();
    let events = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        agents_config: Some(AgentsConfig {
            claude_dirs: vec![claude.path().to_path_buf()],
            codex_dirs: Vec::new(),
            events_dir: events.path().to_path_buf(),
            tick: Duration::from_secs(1),
            startup_window: Duration::from_secs(24 * 3600),
            notify_cache_expiring: true,
            notify_waiting: false,
        }),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let id = add_one(&core, repo.path());
    let root = core
        .list_repos()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap()
        .root;
    let folder = claude.path().join("projects").join("-repo");
    fs::create_dir_all(&folder).unwrap();
    let line = json!({
        "type": "user", "isSidechain": false, "sessionId": "s1",
        "cwd": root, "entrypoint": "cli",
        "timestamp": agent_ts(time::OffsetDateTime::now_utc()),
        "message": {"role": "user", "content": "Go"}
    });
    fs::write(folder.join("s1.jsonl"), format!("{line}\n")).unwrap();
    wait_until_core("agent listed", || {
        core.list_agents()
            .agents
            .iter()
            .any(|a| a.session_id == "s1")
    });

    // No sessions/*.json: the session is not running.
    assert_eq!(
        core.focus_agent("s1"),
        Err("Session is no longer running".to_owned())
    );
    rt.block_on(core.shutdown());
}

#[test]
fn focus_unknown_agent_errors() {
    let rt = runtime();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start_opts(data.path(), &sink, None, options());
    assert_eq!(core.focus_agent("nope"), Err("Unknown agent".to_owned()));
    rt.block_on(core.shutdown());
}

#[test]
fn hooks_status_lists_codex_home_after_claude() {
    let rt = runtime();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let claude = base.path().canonicalize().unwrap().join("claude");
    let codex = base.path().canonicalize().unwrap().join("codex");
    fs::create_dir_all(&claude).unwrap();
    fs::create_dir_all(&codex).unwrap();
    let events = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        agents_config: Some(AgentsConfig {
            claude_dirs: vec![claude.clone()],
            codex_dirs: vec![codex.clone()],
            events_dir: events.path().to_path_buf(),
            tick: Duration::from_secs(1),
            startup_window: Duration::from_secs(24 * 3600),
            notify_cache_expiring: true,
            notify_waiting: false,
        }),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    let rows = core.agent_hooks_status();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].tool, ramuri_core::agents::AgentTool::Claude);
    assert_eq!(rows[1].tool, ramuri_core::agents::AgentTool::Codex);
    assert!(rows[1].config_path.ends_with("config.toml"));
    assert!(rows[1].instructions_path.ends_with("AGENTS.md"));
    assert!(!rows[1].has_sessions);
    assert_eq!(rows[1].status, HooksStatus::NotInstalled);

    let dir = codex.to_string_lossy().into_owned();
    let preview = core.agent_hooks_preview(&dir).unwrap();
    assert!(preview.config.contains("ramuri-agent-hook"));
    assert_eq!(
        preview.instructions,
        ramuri_core::agents::claude_md::CODEX_BLOCK
    );
    core.install_agent_hooks(&dir).unwrap();
    assert!(!claude.join("settings.json").exists());
    assert!(fs::read_to_string(codex.join("AGENTS.md"))
        .unwrap()
        .contains("request_user_input"));
    assert_eq!(core.agent_hooks_status()[1].status, HooksStatus::Installed);
    core.remove_agent_hooks(&dir).unwrap();
    assert_eq!(
        core.agent_hooks_status()[1].status,
        HooksStatus::NotInstalled
    );
    rt.block_on(core.shutdown());
}

#[cfg(unix)]
#[test]
fn hooks_status_shared_instructions_file_installed_for_both() {
    let rt = runtime();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let claude = base.path().canonicalize().unwrap().join("claude");
    let codex = base.path().canonicalize().unwrap().join("codex");
    fs::create_dir_all(&claude).unwrap();
    fs::create_dir_all(&codex).unwrap();
    fs::write(claude.join("CLAUDE.md"), "# Mine\n").unwrap();
    std::os::unix::fs::symlink(claude.join("CLAUDE.md"), codex.join("AGENTS.md")).unwrap();
    let events = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        agents_config: Some(AgentsConfig {
            claude_dirs: vec![claude.clone()],
            codex_dirs: vec![codex.clone()],
            events_dir: events.path().to_path_buf(),
            tick: Duration::from_secs(1),
            startup_window: Duration::from_secs(24 * 3600),
            notify_cache_expiring: true,
            notify_waiting: false,
        }),
        ..options()
    };
    let core = start_opts(data.path(), &sink, None, opts);
    core.install_agent_hooks(&claude.to_string_lossy()).unwrap();
    core.install_agent_hooks(&codex.to_string_lossy()).unwrap();
    let rows = core.agent_hooks_status();
    assert_eq!(rows[0].status, HooksStatus::Installed);
    assert_eq!(rows[1].status, HooksStatus::Installed);
    let text = fs::read_to_string(claude.join("CLAUDE.md")).unwrap();
    assert_eq!(
        text,
        format!("# Mine\n\n{}\n", ramuri_core::agents::claude_md::BLOCK)
    );
    core.install_agent_hooks(&claude.to_string_lossy()).unwrap();
    assert_eq!(fs::read_to_string(claude.join("CLAUDE.md")).unwrap(), text);
    let rows = core.agent_hooks_status();
    assert_eq!(rows[0].status, HooksStatus::Installed);
    assert_eq!(rows[1].status, HooksStatus::Installed);
    rt.block_on(core.shutdown());
}
