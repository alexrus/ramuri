//! Delete branch: loss count, `branch -D`, optional remote delete.

mod support;

use std::sync::Arc;
use std::time::Duration;

use branchkite_core::branch_ops::delete_impact;
use branchkite_core::{
    Core, CoreEvent, CoreOptions, DeleteResult, GitErrorKind, RepoId, SnapshotStatus, Tuning,
};
use support::sink::RecordingSink;
use support::{with_ctx, TestRepo};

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

#[test]
fn impact_zero_when_pushed() {
    let (_origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 2);
    let f = open(&local);
    let got = f.core.get_delete_impact(f.id, "x", false).unwrap().value;
    assert_eq!(got.lost_commits, 0);
    assert!(got.origin_exists);
    f.shutdown();
}

#[test]
fn impact_counts_unpushed() {
    let (_origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 1);
    local.git(&["checkout", "-q", "x"]);
    local.write("u1.txt", "u\n");
    local.commit("u1");
    local.write("u2.txt", "u\n");
    local.commit("u2");
    local.git(&["checkout", "-q", "main"]);
    let f = open(&local);
    let got = f.core.get_delete_impact(f.id, "x", false).unwrap().value;
    assert_eq!(got.lost_commits, 2);
    f.shutdown();
}

#[test]
fn impact_also_remote_counts_origin_only_commits() {
    let (_origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 3);
    let f = open(&local);
    let without = f.core.get_delete_impact(f.id, "x", false).unwrap().value;
    let with = f.core.get_delete_impact(f.id, "x", true).unwrap().value;
    assert_eq!(without.lost_commits, 0);
    assert_eq!(with.lost_commits, 3);
    f.shutdown();
}

#[test]
fn impact_no_base_no_upstream() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("init");
    // Unrelated history: no base to subtract.
    repo.git(&["checkout", "-q", "--orphan", "x"]);
    repo.write("x.txt", "x\n");
    repo.commit("x");
    let n = with_ctx(&repo, |ctx| delete_impact(ctx, "x", None, false).unwrap());
    assert_eq!(n, 1);
}

#[test]
fn merged_flag_from_snapshot() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local.git(&["checkout", "-q", "-b", "merged"]);
    local.write("m.txt", "m\n");
    local.commit("m");
    local.git(&["checkout", "-q", "main"]);
    local.git(&["merge", "-q", "--no-ff", "-m", "merge", "merged"]);
    local.git(&["checkout", "-q", "-b", "open"]);
    local.write("o.txt", "o\n");
    local.commit("o");
    local.git(&["checkout", "-q", "main"]);
    let f = open(&local);
    assert!(
        f.core
            .get_delete_impact(f.id, "merged", false)
            .unwrap()
            .value
            .merged_into_base
    );
    assert!(
        !f.core
            .get_delete_impact(f.id, "open", false)
            .unwrap()
            .value
            .merged_into_base
    );
    f.shutdown();
}

#[test]
fn delete_uses_capital_d() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local.git(&["checkout", "-q", "-b", "x"]);
    local.write("x.txt", "x\n");
    local.commit("x");
    local.git(&["checkout", "-q", "main"]);
    let f = open(&local);
    let res = f.core.delete_branch(f.id, "x", false).unwrap();
    assert_eq!(res, DeleteResult { remote_error: None });
    assert!(!ref_exists(&local, "refs/heads/x"));
    f.shutdown();
}

#[test]
fn delete_also_remote() {
    let (origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 1);
    let f = open(&local);
    let res = f.core.delete_branch(f.id, "x", true).unwrap();
    assert_eq!(res.remote_error, None);
    assert!(!ref_exists(&local, "refs/heads/x"));
    assert!(!ref_exists(&local, "refs/remotes/origin/x"));
    assert!(!ref_exists(&origin, "refs/heads/x"));
    f.shutdown();
}

#[test]
fn remote_failure_keeps_local_delete() {
    let (_origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 1);
    let f = open(&local);
    local.git(&["remote", "set-url", "origin", "https://127.0.0.1:9/x.git"]);
    let res = f.core.delete_branch(f.id, "x", true).unwrap();
    let err = res.remote_error.expect("remote delete should fail");
    assert_eq!(err.kind, GitErrorKind::Network);
    assert!(!ref_exists(&local, "refs/heads/x"));
    f.shutdown();
}

#[test]
fn remote_failure_with_unmerged_index_stays_network() {
    let (_origin, local) = TestRepo::with_bare_origin();
    pushed_branch(&local, 1);
    // An unrelated merge stopped on conflicts in the work tree.
    local.git(&["checkout", "-q", "-b", "side"]);
    local.write("a.txt", "side\n");
    local.commit("side");
    local.git(&["checkout", "-q", "main"]);
    local.write("a.txt", "main\n");
    local.commit("main");
    assert!(!local.git_may_fail(&["merge", "side"]));
    let f = open(&local);
    local.git(&["remote", "set-url", "origin", "https://127.0.0.1:9/x.git"]);
    let res = f.core.delete_branch(f.id, "x", true).unwrap();
    let err = res.remote_error.expect("remote delete should fail");
    assert_eq!(err.kind, GitErrorKind::Network);
    assert!(!ref_exists(&local, "refs/heads/x"));
    f.shutdown();
}

#[test]
fn delete_active_refused() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local.git(&["checkout", "-q", "-b", "x"]);
    let f = open(&local);
    let err = f.core.delete_branch(f.id, "x", false).unwrap_err();
    assert_eq!(err.kind, GitErrorKind::Other);
    assert_eq!(err.message, "Can't delete the checked-out branch");
    assert!(ref_exists(&local, "refs/heads/x"));
    f.shutdown();
}

#[test]
fn delete_base_refused() {
    let (_origin, local) = TestRepo::with_bare_origin();
    local.git(&["checkout", "-q", "-b", "x"]);
    let f = open(&local);
    let err = f.core.delete_branch(f.id, "main", false).unwrap_err();
    assert_eq!(err.message, "Can't delete the base branch");
    assert!(ref_exists(&local, "refs/heads/main"));
    f.shutdown();
}
