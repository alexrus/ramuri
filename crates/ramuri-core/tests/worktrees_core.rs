//! Linked worktrees become auto-managed child entries: the parent's scan lists
//! them and `Core` adds, adopts and removes the children.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ramuri_core::docker::DockerConfig;
use ramuri_core::runtime::{CoreEvent, RepoSnapshot, RunError, SnapshotStatus};
use ramuri_core::snapshot::Head;
use ramuri_core::worktree_add::NewWorktree;
use ramuri_core::{repo_dir, Core, CoreOptions, ProcEnv, RepoId, RepoInfo, Tuning, WorktreeError};
use support::fake_cli::fake_cli_streaming;
use support::sink::RecordingSink;
use support::terminals::FakeTerminals;
use support::trash::{no_trash, TestTrash};
use support::{query_env, TestRepo};
use tempfile::TempDir;
use tokio::runtime::Runtime;

const WAIT: Duration = Duration::from_secs(15);

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

fn options() -> CoreOptions {
    CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        trash: no_trash(),
        ..CoreOptions::default()
    }
}

fn start_opts(data_dir: &Path, sink: &Arc<RecordingSink>, opts: CoreOptions) -> Core {
    Core::start_with(data_dir.to_path_buf(), sink.clone(), None, opts).expect("core starts")
}

fn start(data_dir: &Path, sink: &Arc<RecordingSink>) -> Core {
    start_opts(data_dir, sink, options())
}

/// A main checkout with one commit, plus a temp dir for sibling worktrees.
struct Fx {
    main: TestRepo,
    /// Holds sibling worktree folders; deleted with the fixture.
    siblings: TempDir,
    /// Receives removed worktree folders.
    trash: TestTrash,
}

impl Fx {
    fn new() -> Fx {
        let main = TestRepo::new();
        main.write("a.txt", "a\n");
        main.commit("initial");
        let siblings = tempfile::tempdir().unwrap();
        Fx {
            main,
            siblings,
            trash: TestTrash::new(),
        }
    }

    /// Canonical path of sibling worktree `name` (not created).
    fn sibling(&self, name: &str) -> PathBuf {
        self.siblings.path().canonicalize().unwrap().join(name)
    }

    /// `git worktree add <path> -b <branch>`.
    fn add_worktree(&self, path: &Path, branch: &str) {
        self.main.git(&[
            "worktree",
            "add",
            "-q",
            path.to_str().unwrap(),
            "-b",
            branch,
        ]);
    }
}

fn add_one(core: &Core, root: &Path) -> RepoId {
    let result = core.add_repos(&[root.to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    result.added[0].id
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Waits for the child of `parent` at `root` and returns it.
fn wait_child(core: &Core, parent: RepoId, root: &Path) -> RepoInfo {
    wait_until("child entry", || child_at(core, root).is_some());
    let child = child_at(core, root).unwrap();
    assert_eq!(child.parent, Some(parent));
    child
}

fn child_at(core: &Core, root: &Path) -> Option<RepoInfo> {
    core.list_repos()
        .into_iter()
        .find(|r| r.root == root && r.parent.is_some())
}

fn is_fresh(e: &CoreEvent, id: RepoId) -> bool {
    matches!(e, CoreEvent::RepoSnapshot(RepoSnapshot { repo_id, status: SnapshotStatus::Fresh, scanning: false, .. }) if *repo_id == id)
}

#[test]
fn existing_worktree_becomes_child() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("wt");
    fx.add_worktree(&wt, "feat");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);

    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);
    assert_eq!(core.list_repos().len(), 2);
    assert_eq!(child.name, "wt");
    sink.wait_for(
        |e| matches!(e, CoreEvent::ReposChanged(l) if l.iter().any(|r| r.id == child.id)),
        WAIT,
    );
    // The child has its own actor.
    sink.wait_for(|e| is_fresh(e, child.id), WAIT);
    rt.block_on(core.shutdown());
}

#[test]
fn worktree_added_later_appears() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());
    sink.wait_for(|e| is_fresh(e, main), WAIT);
    assert_eq!(core.list_repos().len(), 1);

    let wt = fx.sibling("later");
    fx.add_worktree(&wt, "later");
    wait_child(&core, main, &wt);
    rt.block_on(core.shutdown());
}

#[test]
fn worktree_removed_drops_child() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("gone");
    fx.add_worktree(&wt, "gone");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);
    sink.wait_for(|e| is_fresh(e, child.id), WAIT);
    let dir = repo_dir(data.path(), child.id);
    wait_until("child cache dir", || dir.exists());

    fx.main.git(&["worktree", "remove", wt.to_str().unwrap()]);
    wait_until("child removed", || core.list_repos().len() == 1);
    assert_eq!(core.list_repos()[0].id, main);
    assert!(core.handle(child.id).is_none());
    assert!(!dir.exists(), "repos/<id>/ of the child is deleted");
    rt.block_on(core.shutdown());
}

/// The cached snapshot at startup still lists a worktree removed while the
/// app was closed; only the first fresh scan reconciles, dropping it.
#[test]
fn worktree_removed_while_closed_drops_child_at_startup() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("offline");
    fx.add_worktree(&wt, "offline");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);
    sink.wait_for(|e| is_fresh(e, child.id), WAIT);
    let dir = repo_dir(data.path(), child.id);
    wait_until("child cache dir", || dir.exists());
    rt.block_on(core.shutdown());
    drop(core);

    fx.main.git(&["worktree", "remove", wt.to_str().unwrap()]);
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    // Persisted children load with the registry.
    assert_eq!(core.list_repos().len(), 2);
    wait_until("child removed", || core.list_repos().len() == 1);
    assert_eq!(core.list_repos()[0].id, main);
    assert!(core.handle(child.id).is_none());
    assert!(!dir.exists(), "repos/<id>/ of the child is deleted");
    rt.block_on(core.shutdown());
}

#[test]
fn hand_added_worktree_is_adopted() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("hand");
    fx.add_worktree(&wt, "hand");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);

    let wt_id = add_one(&core, &wt);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);
    assert_eq!(child.id, wt_id, "the hand-added entry keeps its id");
    assert_eq!(core.list_repos().len(), 2);
    // Its running actor now counts as a child: not an auto-fetch input.
    let ids: Vec<RepoId> = core.auto_fetch_inputs().iter().map(|i| i.id).collect();
    assert_eq!(ids, [main]);
    rt.block_on(core.shutdown());
}

#[test]
fn removing_parent_removes_children() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("kid");
    fx.add_worktree(&wt, "kid");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);

    core.remove_repo(main).unwrap();
    assert!(core.list_repos().is_empty());
    assert!(core.handle(child.id).is_none());
    assert!(!repo_dir(data.path(), child.id).exists());
    assert!(!repo_dir(data.path(), main).exists());
    // The worktree itself is untouched.
    assert!(wt.exists());
    rt.block_on(core.shutdown());
}

#[test]
fn child_not_in_autofetch_or_github_targets() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("quiet");
    fx.add_worktree(&wt, "quiet");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);
    wait_until("child actor", || core.handle(child.id).is_some());

    let ids: Vec<RepoId> = core.auto_fetch_inputs().iter().map(|i| i.id).collect();
    assert_eq!(ids, [main]);
    let targets = core.github_targets();
    assert_eq!(targets.iter().map(|t| t.id).collect::<Vec<_>>(), [main]);
    assert!(!targets[0].selected);

    // Selecting the child selects its parent for GitHub polling.
    core.set_selected_repo(Some(child.id));
    let targets = core.github_targets();
    assert_eq!(targets.len(), 1);
    assert!(targets[0].selected);
    rt.block_on(core.shutdown());
}

#[test]
fn child_gets_no_manual_activation() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("idle");
    fx.add_worktree(&wt, "idle");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);
    wait_until("child actor", || core.get_repo_state(child.id).is_some());

    assert!(core
        .get_repo_state(main)
        .unwrap()
        .manual_activated_at
        .is_some());
    assert_eq!(
        core.get_repo_state(child.id).unwrap().manual_activated_at,
        None
    );
    rt.block_on(core.shutdown());
}

#[test]
fn deactivate_closes_child_terminals() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let wt = fx.sibling("term");
    fx.add_worktree(&wt, "term");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let terminals = Arc::new(FakeTerminals::new());
    let opts = CoreOptions {
        terminals: terminals.clone(),
        ..options()
    };
    let core = start_opts(data.path(), &sink, opts);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);

    core.deactivate_repo(main).unwrap();
    let closed = terminals.closed();
    assert!(closed.contains(&main), "{closed:?}");
    assert!(closed.contains(&child.id), "{closed:?}");
    rt.block_on(core.shutdown());
}

/// Fake `docker`: `ps` lists two containers, `inspect` prints the fixture,
/// the `events` replay prints nothing, the live `events` blocks until killed.
fn fake_docker(d: &Path, root: &Path) {
    let fixture =
        include_str!("fixtures/docker/inspect.json").replace("__ROOT__", root.to_str().unwrap());
    std::fs::write(d.join("inspect.json"), fixture).unwrap();
    std::fs::write(d.join("config.json"), r#"{"currentContext":"default"}"#).unwrap();
    let script = format!(
        r#"d='{d}'
case "$1" in
  ps) printf 'a1\nb2\n';;
  inspect) cat "$d/inspect.json";;
  events) case "$*" in *--until*) ;; *) exec sleep 60;; esac;;
esac"#,
        d = d.display()
    );
    fake_cli_streaming(d, "docker", &script);
}

#[test]
fn containers_in_a_nested_worktree_map_to_the_parent() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    // The fixture's `jobs` project runs in `<root>/local_docker`: make that
    // folder a nested linked worktree.
    let nested = fx.main.path().join("local_docker");
    fx.add_worktree(&nested, "jobs");
    let d = tempfile::tempdir().unwrap();
    fake_docker(d.path(), fx.main.path());
    let base = query_env();
    let env = ProcEnv {
        path: format!("{}:{}", d.path().display(), base.path.to_string_lossy()).into(),
        ..base
    };
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let opts = CoreOptions {
        env: Some(env),
        docker: Some(DockerConfig {
            relist_debounce: Duration::from_millis(50),
            retry: Duration::from_millis(50),
            context_poll: Duration::from_millis(50),
            context_file: Some(d.path().join("config.json")),
        }),
        ..options()
    };
    let core = start_opts(data.path(), &sink, opts);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &nested);
    wait_until("both compose groups listed", || {
        core.list_containers().groups.len() == 2
    });

    let groups = core.list_containers().groups;
    for g in &groups {
        assert_eq!(g.repo_id, main, "group {} maps to the parent", g.project);
    }
    assert!(core.running_containers(child.id).is_empty());
    rt.block_on(core.shutdown());
}

/// Core with a child worktree `name`; returns (core, main id, child info).
fn with_child(
    fx: &Fx,
    data: &Path,
    sink: &Arc<RecordingSink>,
    terminals: Arc<FakeTerminals>,
    name: &str,
) -> (Core, RepoId, RepoInfo) {
    let wt = fx.sibling(name);
    fx.add_worktree(&wt, name);
    let opts = CoreOptions {
        terminals,
        trash: fx.trash.func(),
        ..options()
    };
    let core = start_opts(data, sink, opts);
    let main = add_one(&core, fx.main.path());
    let child = wait_child(&core, main, &wt);
    sink.wait_for(|e| is_fresh(e, child.id), WAIT);
    (core, main, child)
}

#[test]
fn remove_clean_worktree_moves_folder_to_trash_and_drops_child() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let terminals = Arc::new(FakeTerminals::new());
    let (core, _main, child) = with_child(&fx, data.path(), &sink, terminals.clone(), "gone");
    // Ignored files are not changes, but they must reach the Trash too.
    std::fs::write(fx.main.path().join(".git/info/exclude"), "*.log\n").unwrap();
    std::fs::write(child.root.join("debug.log"), "keep me\n").unwrap();

    core.remove_worktree(child.id).unwrap();
    assert!(!child.root.exists());
    assert_eq!(*fx.trash.calls.lock().unwrap(), vec![child.root.clone()]);
    assert_eq!(
        fx.trash.holds("gone/debug.log").as_deref(),
        Some("keep me\n")
    );
    assert!(terminals.closed().contains(&child.id));
    // The record is pruned: git no longer lists the worktree.
    let list = fx.main.git(&["worktree", "list", "--porcelain"]);
    assert!(!list.contains("gone"), "{list}");
    wait_until("child entry dropped", || {
        child_at(&core, &child.root).is_none()
    });
    rt.block_on(core.shutdown());
}

#[test]
fn remove_refuses_untracked_file() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let (core, _main, child) = with_child(
        &fx,
        data.path(),
        &sink,
        Arc::new(FakeTerminals::new()),
        "dirty",
    );
    std::fs::write(child.root.join("new.txt"), "x").unwrap();
    wait_until("untracked counted", || {
        core.handle(child.id)
            .and_then(|h| h.current().data)
            .is_some_and(|d| d.worktree.untracked > 0)
    });

    let err = core.remove_worktree(child.id).unwrap_err();
    assert!(matches!(err, WorktreeError::HasChanges), "{err:?}");
    assert!(child.root.exists());
    rt.block_on(core.shutdown());
}

#[test]
fn remove_refuses_running_terminal() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let terminals = Arc::new(FakeTerminals::new());
    let (core, _main, child) = with_child(&fx, data.path(), &sink, terminals.clone(), "busy");
    terminals.set_running(child.id, true);

    let err = core.remove_worktree(child.id).unwrap_err();
    assert!(matches!(err, WorktreeError::TerminalRunning), "{err:?}");
    assert!(child.root.exists());
    assert!(terminals.closed().is_empty());
    rt.block_on(core.shutdown());
}

#[test]
fn remove_on_main_checkout_is_not_a_worktree() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());

    let err = core.remove_worktree(main).unwrap_err();
    assert!(matches!(err, WorktreeError::NotAWorktree), "{err:?}");
    let err = core.remove_worktree(RepoId(9999)).unwrap_err();
    assert!(matches!(err, WorktreeError::UnknownId), "{err:?}");
    assert!(fx.main.path().exists());
    rt.block_on(core.shutdown());
}

#[test]
fn prune_drops_missing_folder_record() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let (core, main, child) = with_child(
        &fx,
        data.path(),
        &sink,
        Arc::new(FakeTerminals::new()),
        "lost",
    );
    // The folder lives in the fixture's temp dir.
    std::fs::remove_dir_all(&child.root).unwrap();

    core.prune_worktrees(main).unwrap();
    wait_until("child entry dropped", || {
        child_at(&core, &child.root).is_none()
    });
    rt.block_on(core.shutdown());
}

#[test]
fn locked_worktree_is_refused_and_keeps_terminals() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let terminals = Arc::new(FakeTerminals::new());
    let (core, _main, child) = with_child(&fx, data.path(), &sink, terminals.clone(), "locked");
    // Clean and idle, but locked: nothing goes to the Trash.
    fx.main
        .git(&["worktree", "lock", child.root.to_str().unwrap()]);

    let err = core.remove_worktree(child.id).unwrap_err();
    assert!(matches!(err, WorktreeError::Locked), "{err:?}");
    assert!(err.to_string().contains("lock"), "{err}");
    assert!(child.root.exists());
    assert!(fx.trash.calls.lock().unwrap().is_empty());
    assert!(!terminals.closed().contains(&child.id));
    rt.block_on(core.shutdown());
}

#[test]
fn add_new_branch_worktree_becomes_child() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());

    let spec = NewWorktree::New {
        name: "fix/x".into(),
        from: "main".into(),
    };
    let path = core.add_worktree(main, spec).unwrap();
    assert_eq!(path, fx.main.path().join(".worktrees/x"));
    let child = wait_child(&core, main, &path);
    sink.wait_for(|e| is_fresh(e, child.id), WAIT);
    let head = core
        .handle(child.id)
        .and_then(|h| h.current().data)
        .map(|d| d.head);
    assert_eq!(
        head,
        Some(Head::Branch {
            name: "fix/x".into()
        })
    );
    let exclude = std::fs::read_to_string(fx.main.path().join(".git/info/exclude")).unwrap();
    assert!(exclude.lines().any(|l| l == "/.worktrees/"), "{exclude}");
    // The main checkout does not see the worktree folder as untracked.
    fx.main.write("touch.txt", "t\n");
    wait_until("main rescanned with the new file", || {
        core.handle(main)
            .and_then(|h| h.current().data)
            .is_some_and(|d| d.worktree.untracked == 1)
    });
    rt.block_on(core.shutdown());
}

#[test]
fn add_existing_branch_worktree() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    fx.main.git(&["branch", "feat/y"]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());

    let spec = NewWorktree::Existing {
        name: "feat/y".into(),
    };
    let path = core.add_worktree(main, spec).unwrap();
    assert_eq!(path, fx.main.path().join(".worktrees/y"));
    wait_child(&core, main, &path);
    rt.block_on(core.shutdown());
}

#[test]
fn add_remote_branch_worktree_tracks_it() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_origin, local) = TestRepo::with_bare_origin();
    local.git(&["push", "-q", "origin", "main:feat/r"]);
    local.git(&["fetch", "-q", "origin"]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, local.path());

    let spec = NewWorktree::Remote {
        remote: "origin".into(),
        name: "feat/r".into(),
    };
    let path = core.add_worktree(main, spec).unwrap();
    wait_child(&core, main, &path);
    let upstream = local.git(&["rev-parse", "--abbrev-ref", "feat/r@{upstream}"]);
    assert_eq!(upstream.trim(), "origin/feat/r");
    rt.block_on(core.shutdown());
}

#[test]
fn new_with_existing_branch_name_is_refused() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    fx.main.git(&["branch", "dup"]);
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());

    let spec = NewWorktree::New {
        name: "dup".into(),
        from: "main".into(),
    };
    let err = core.add_worktree(main, spec).unwrap_err();
    assert!(
        matches!(err, WorktreeError::Git(RunError::Refused(_))),
        "{err:?}"
    );
    assert!(err.to_string().contains("already exists"), "{err}");
    assert!(!fx.main.path().join(".worktrees/dup").exists());
    rt.block_on(core.shutdown());
}

#[test]
fn add_refused_on_child() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let (core, _main, child) = with_child(
        &fx,
        data.path(),
        &sink,
        Arc::new(FakeTerminals::new()),
        "kid",
    );

    let spec = NewWorktree::Existing {
        name: "main".into(),
    };
    let err = core.add_worktree(child.id, spec.clone()).unwrap_err();
    assert!(matches!(err, WorktreeError::NotMainCheckout), "{err:?}");
    let err = core.add_worktree(RepoId(9999), spec).unwrap_err();
    assert!(matches!(err, WorktreeError::UnknownId), "{err:?}");
    rt.block_on(core.shutdown());
}

#[test]
fn add_refused_on_standalone_linked_worktree() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let linked = fx.sibling("solo");
    fx.add_worktree(&linked, "solo");
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    // Its main checkout is not registered: a top-level entry (`parent: None`).
    let solo = add_one(&core, &linked);

    let spec = NewWorktree::New {
        name: "fix/y".into(),
        from: "solo".into(),
    };
    let err = core.add_worktree(solo, spec).unwrap_err();
    assert!(matches!(err, WorktreeError::NotMainCheckout), "{err:?}");
    assert!(!linked.join(".worktrees").exists());
    rt.block_on(core.shutdown());
}

#[test]
fn add_writes_exclude_to_separate_git_dir() {
    let rt = runtime();
    let _guard = rt.enter();
    let fx = Fx::new();
    let gd = tempfile::tempdir().unwrap();
    let git_dir = gd.path().canonicalize().unwrap().join("repo.git");
    // Moves the git dir out; `.git` becomes a `gitdir:` file.
    fx.main.git(&[
        "init",
        "-q",
        "--separate-git-dir",
        git_dir.to_str().unwrap(),
    ]);
    assert!(fx.main.path().join(".git").is_file());
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = start(data.path(), &sink);
    let main = add_one(&core, fx.main.path());

    let spec = NewWorktree::New {
        name: "fix/z".into(),
        from: "main".into(),
    };
    let path = core.add_worktree(main, spec).unwrap();
    wait_child(&core, main, &path);
    let exclude = std::fs::read_to_string(git_dir.join("info/exclude")).unwrap();
    assert!(exclude.lines().any(|l| l == "/.worktrees/"), "{exclude}");
    let status = fx.main.git(&["status", "--porcelain"]);
    assert!(!status.contains(".worktrees"), "{status}");
    rt.block_on(core.shutdown());
}
