//! Rename branch: local `branch -m` only; upstream config kept.

mod support;

use std::sync::Arc;
use std::time::Duration;

use ramuri_core::{Core, CoreEvent, CoreOptions, RepoId, SnapshotStatus, Tuning};
use support::sink::RecordingSink;
use support::TestRepo;

const WAIT: Duration = Duration::from_secs(15);

struct Fixture {
    rt: tokio::runtime::Runtime,
    core: Core,
    id: RepoId,
    _data: tempfile::TempDir,
}

impl Fixture {
    fn shutdown(self) {
        self.rt.block_on(self.core.shutdown());
    }
}

fn open(repo: &TestRepo) -> Fixture {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let options = CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        ..CoreOptions::default()
    };
    let core = {
        let _guard = rt.enter();
        Core::start_with(data.path().to_path_buf(), sink.clone(), None, options).unwrap()
    };
    // No unrequested fetch job racing this file's job and lastFetch assertions
    // (auto-fetch has its own tests).
    core.update_settings(serde_json::json!({ "autoFetchIntervalMin": 0 }))
        .unwrap();
    let result = core.add_repos(&[repo.path().to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    let id = result.added[0].id;
    sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );
    Fixture {
        rt,
        core,
        id,
        _data: data,
    }
}

/// Branch `x` with `n` commits beyond `main`, pushed to origin; back on `main`.
fn pushed_branch(local: &TestRepo, n: usize) {
    local.git(&["checkout", "-q", "-b", "x"]);
    for i in 0..n {
        local.write(&format!("x{i}.txt"), "x\n");
        local.commit(&format!("x{i}"));
    }
    local.git(&["push", "-q", "-u", "origin", "x"]);
    local.git(&["checkout", "-q", "main"]);
}

fn ref_exists(repo: &TestRepo, name: &str) -> bool {
    repo.git_may_fail(&["rev-parse", "-q", "--verify", name])
}

fn local_branch(local: &TestRepo, name: &str) {
    local.git(&["checkout", "-q", "-b", name]);
    local.write(&format!("{name}.txt"), "x\n");
    local.commit(name);
    local.git(&["checkout", "-q", "main"]);
}

#[test]
fn rename_moves_ref() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local_branch(&local, "x");
    let f = open(&local);
    f.core.rename_branch(f.id, "x", "y").unwrap();
    assert!(ref_exists(&local, "refs/heads/y"));
    assert!(!ref_exists(&local, "refs/heads/x"));
    f.shutdown();
}

#[test]
fn rename_active_branch() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local.git(&["checkout", "-q", "-b", "x"]);
    let f = open(&local);
    f.core.rename_branch(f.id, "x", "y").unwrap();
    assert_eq!(local.git(&["symbolic-ref", "--short", "HEAD"]).trim(), "y");
    f.shutdown();
}

#[test]
fn rename_keeps_upstream() {
    let (origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 1);
    let f = open(&local);
    f.core.rename_branch(f.id, "x", "y").unwrap();
    assert_eq!(local.git(&["config", "branch.y.remote"]).trim(), "origin");
    assert_eq!(
        local.git(&["config", "branch.y.merge"]).trim(),
        "refs/heads/x"
    );
    assert!(ref_exists(&origin, "refs/heads/x"));
    assert!(!ref_exists(&origin, "refs/heads/y"));
    f.shutdown();
}

#[test]
fn push_after_rename_goes_to_old_remote() {
    let (origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 1);
    let f = open(&local);
    f.core.rename_branch(f.id, "x", "y").unwrap();
    local.git(&["checkout", "-q", "y"]);
    local.write("y.txt", "y\n");
    let tip = local.commit("y");
    f.core.push_branch(f.id, "y").unwrap();
    assert_eq!(
        origin.git(&["rev-parse", "refs/heads/x"]).trim(),
        tip.trim()
    );
    assert!(!ref_exists(&origin, "refs/heads/y"));
    f.shutdown();
}

#[test]
fn rename_to_existing_refused() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local_branch(&local, "x");
    local_branch(&local, "y");
    let x = local.git(&["rev-parse", "refs/heads/x"]);
    let y = local.git(&["rev-parse", "refs/heads/y"]);
    let f = open(&local);
    assert!(f.core.rename_branch(f.id, "x", "y").is_err());
    assert_eq!(local.git(&["rev-parse", "refs/heads/x"]), x);
    assert_eq!(local.git(&["rev-parse", "refs/heads/y"]), y);
    f.shutdown();
}

#[test]
fn rename_refused_during_operation() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local_branch(&local, "x");
    // A merge stopped on conflicts in the work tree.
    local.git(&["checkout", "-q", "-b", "side"]);
    local.write("a.txt", "side\n");
    local.commit("side");
    local.git(&["checkout", "-q", "main"]);
    local.write("a.txt", "main\n");
    local.commit("main");
    assert!(!local.git_may_fail(&["merge", "side"]));
    let f = open(&local);
    let err = f.core.rename_branch(f.id, "x", "y").unwrap_err();
    assert_eq!(
        err.message,
        "A merge, rebase, cherry-pick or revert is in progress"
    );
    assert!(ref_exists(&local, "refs/heads/x"));
    f.shutdown();
}

#[test]
fn rename_moves_base_override() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local_branch(&local, "x");
    let f = open(&local);
    f.core
        .update_repo_state(f.id, serde_json::json!({ "baseOverride": "x" }))
        .unwrap();
    f.core.rename_branch(f.id, "x", "y").unwrap();
    let state = f.core.get_repo_state(f.id).unwrap();
    assert_eq!(state.base_override.as_deref(), Some("y"));
    f.shutdown();
}
