//! `run_op` against real git: failures are classified (spec: error handling).

mod support;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use branchkite_core::remote::{run_op, GitErrorKind, OpError, OpKind, OpOpts};
use branchkite_core::runtime::CoreEvent;
use branchkite_core::{Core, CoreOptions, RepoId};
use support::sink::RecordingSink;
use support::TestRepo;

fn args(a: &[&str]) -> Vec<OsString> {
    a.iter().map(OsString::from).collect()
}

/// Runs `git <a>` in `repo` through `run_op` and returns the error.
fn fail(repo: &TestRepo, op: OpKind, a: &[&str], o: OpOpts) -> OpError {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let _guard = rt.enter();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let core = Core::start_with(
        data.path().to_path_buf(),
        sink.clone(),
        None,
        CoreOptions::default(),
    )
    .expect("core starts");
    let id = add_one(&core, repo.path());
    sink.wait_for(
        |e| matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == id && !s.scanning),
        Duration::from_secs(15),
    );
    let h = core.handle(id).expect("handle");
    let res = rt.block_on(run_op(&h, op, args(a), o));
    rt.block_on(core.shutdown());
    res.expect_err("op should fail")
}

fn add_one(core: &Core, root: &Path) -> RepoId {
    let result = core.add_repos(&[root.to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    result.added[0].id
}

fn origin_opts() -> OpOpts {
    OpOpts {
        remote: Some("origin".into()),
        ..OpOpts::default()
    }
}

#[test]
fn classify_network_refused() {
    let repo = TestRepo::new();
    repo.git(&["remote", "add", "origin", "https://127.0.0.1:9/x.git"]);
    let err = fail(&repo, OpKind::Fetch, &["fetch", "origin"], origin_opts());
    assert_eq!(err.kind, GitErrorKind::Network, "{err:?}");
    assert_eq!(err.message, "Can't reach origin");
}

#[test]
fn classify_rejected_push() {
    let (origin, clone) = TestRepo::with_bare_origin();
    let other = TestRepo::clone_of(&origin);
    other.write("b.txt", "b\n");
    other.commit("other");
    other.git(&["push", "-q", "origin", "main"]);
    clone.write("c.txt", "c\n");
    clone.commit("mine");
    let err = fail(
        &clone,
        OpKind::Push,
        &["push", "origin", "main"],
        origin_opts(),
    );
    assert_eq!(err.kind, GitErrorKind::Rejected, "{err:?}");
    assert_eq!(err.remote.as_deref(), Some("origin"));
}

#[test]
fn classify_diverged_nonactive() {
    let (origin, clone) = TestRepo::with_bare_origin();
    clone.git(&["branch", "dev", "main"]);
    clone.git(&["push", "-q", "-u", "origin", "dev"]);
    let other = TestRepo::clone_of(&origin);
    other.git(&["checkout", "-q", "dev"]);
    other.write("o.txt", "o\n");
    other.commit("remote side");
    other.git(&["push", "-q", "origin", "dev"]);
    clone.git(&["checkout", "-q", "dev"]);
    clone.write("l.txt", "l\n");
    clone.commit("local side");
    clone.git(&["checkout", "-q", "main"]);
    let o = OpOpts {
        remote: Some("origin".into()),
        upstream: Some("origin/dev".into()),
        ..OpOpts::default()
    };
    let err = fail(
        &clone,
        OpKind::PullNonActive,
        &["fetch", "origin", "dev:dev"],
        o,
    );
    assert_eq!(err.kind, GitErrorKind::Diverged, "{err:?}");
}

#[test]
fn classify_local_changes_rebase_dirty() {
    let (origin, clone) = TestRepo::with_bare_origin();
    let other = TestRepo::clone_of(&origin);
    other.write("a.txt", "changed upstream\n");
    other.commit("upstream change");
    other.git(&["push", "-q", "origin", "main"]);
    clone.write("a.txt", "dirty\n");
    let err = fail(&clone, OpKind::Pull, &["pull", "--rebase"], origin_opts());
    assert_eq!(err.kind, GitErrorKind::LocalChanges, "{err:?}");
}

#[test]
fn classify_conflicts_from_index() {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feat"]);
    repo.write("a.txt", "feat\n");
    repo.commit("feat");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", "main\n");
    repo.commit("main");
    let err = fail(&repo, OpKind::Merge, &["merge", "feat"], OpOpts::default());
    assert_eq!(err.kind, GitErrorKind::Conflicts, "{err:?}");
}

#[test]
fn classify_fetch_network_during_conflict() {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feat"]);
    repo.write("a.txt", "feat\n");
    repo.commit("feat");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", "main\n");
    repo.commit("main");
    assert!(!repo.git_may_fail(&["merge", "feat"]));
    repo.git(&["remote", "add", "origin", "https://127.0.0.1:9/x.git"]);
    let err = fail(&repo, OpKind::Fetch, &["fetch", "origin"], origin_opts());
    assert_eq!(err.kind, GitErrorKind::Network, "{err:?}");
}
