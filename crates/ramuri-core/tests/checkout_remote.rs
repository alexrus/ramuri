mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ramuri_core::{
    Core, CoreEvent, CoreOptions, RepoId, SnapshotStatus, SwitchError, SwitchMode, Tuning,
};
use support::sink::RecordingSink;
use support::TestRepo;

const WAIT: Duration = Duration::from_secs(15);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

fn open(data_dir: &Path, root: &Path) -> (Core, RepoId) {
    let sink = Arc::new(RecordingSink::new());
    let options = CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        ..CoreOptions::default()
    };
    let core =
        Core::start_with(data_dir.to_path_buf(), sink.clone(), None, options).expect("core starts");
    let result = core.add_repos(&[root.to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    let id = result.added[0].id;
    sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );
    (core, id)
}

/// A clone tracking `origin/main`, plus a second remote `upstream` that has
/// `main` and `feature` (no local `feature`). HEAD on `main`.
fn with_upstream() -> (TestRepo, TestRepo, TestRepo) {
    let (origin, clone) = TestRepo::with_bare_origin();
    let upstream = TestRepo::bare();
    let path = upstream.path().to_str().unwrap().to_owned();
    clone.git(&["remote", "add", "upstream", &path]);
    clone.git(&["push", "-q", "upstream", "main:main"]);
    clone.git(&["switch", "-q", "-c", "feature"]);
    clone.write("f.txt", "feature\n");
    clone.commit("feature work");
    clone.git(&["push", "-q", "upstream", "feature"]);
    clone.git(&["switch", "-q", "main"]);
    clone.git(&["branch", "-q", "-D", "feature"]);
    (origin, upstream, clone)
}

fn head(repo: &TestRepo) -> String {
    repo.git(&["rev-parse", "--abbrev-ref", "HEAD"])
}

#[test]
fn checkout_remote_tracks_when_free() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_o, _u, repo) = with_upstream();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    core.checkout_remote_branch(id, "upstream", "feature", "feature", SwitchMode::Plain)
        .expect("checkout");
    assert_eq!(head(&repo), "feature");
    assert_eq!(
        repo.git(&["rev-parse", "--abbrev-ref", "feature@{u}"]),
        "upstream/feature"
    );
    rt.block_on(core.shutdown());
}

#[test]
fn checkout_remote_with_prefixed_name() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_o, _u, repo) = with_upstream();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    core.checkout_remote_branch(id, "upstream", "main", "upstream-main", SwitchMode::Plain)
        .expect("checkout");
    assert_eq!(head(&repo), "upstream-main");
    assert_eq!(
        repo.git(&["rev-parse", "--abbrev-ref", "upstream-main@{u}"]),
        "upstream/main"
    );
    assert_eq!(
        repo.git(&["rev-parse", "--abbrev-ref", "main@{u}"]),
        "origin/main"
    );
    rt.block_on(core.shutdown());
}

#[test]
fn checkout_remote_dirty_plain_is_dirty_error() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_o, _u, repo) = with_upstream();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    assert_eq!(
        core.checkout_remote_branch(id, "upstream", "feature", "feature", SwitchMode::Plain),
        Err(SwitchError::Dirty)
    );
    assert_eq!(head(&repo), "main");
    rt.block_on(core.shutdown());
}

#[test]
fn checkout_remote_dirty_stash_path() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_o, _u, repo) = with_upstream();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    core.checkout_remote_branch(id, "upstream", "feature", "feature", SwitchMode::Stash)
        .expect("stash then checkout");
    assert_eq!(head(&repo), "feature");
    assert!(repo
        .git(&["stash", "list", "-1", "--format=%gs"])
        .ends_with("Ramuri: main before switch"));
    rt.block_on(core.shutdown());
}

#[test]
fn checkout_remote_refused_during_merge() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_o, _u, repo) = with_upstream();
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("a.txt", "other\n");
    repo.commit("other change");
    repo.git(&["switch", "-q", "main"]);
    repo.write("a.txt", "main\n");
    repo.commit("main change");
    assert!(
        !repo.git_may_fail(&["merge", "other"]),
        "merge must conflict"
    );
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    assert_eq!(
        core.checkout_remote_branch(id, "upstream", "feature", "feature", SwitchMode::Plain),
        Err(SwitchError::OperationInProgress)
    );
    assert_eq!(head(&repo), "main");
    rt.block_on(core.shutdown());
}

fn assert_invalid_name(err: SwitchError) {
    match err {
        SwitchError::Git { stderr, stashed } => {
            assert_eq!(stderr, "Invalid branch name");
            assert_eq!(stashed, None);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn checkout_remote_rejects_dash_local_name() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_o, _u, repo) = with_upstream();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    let err = core
        .checkout_remote_branch(id, "upstream", "feature", "-f", SwitchMode::Stash)
        .unwrap_err();
    assert_invalid_name(err);
    assert!(repo.git(&["stash", "list"]).is_empty());
    assert_eq!(head(&repo), "main");
    rt.block_on(core.shutdown());
}

#[test]
fn checkout_remote_rejects_dash_remote() {
    let rt = runtime();
    let _guard = rt.enter();
    let (_o, _u, repo) = with_upstream();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    let err = core
        .checkout_remote_branch(id, "-x", "feature", "feature", SwitchMode::Stash)
        .unwrap_err();
    assert_invalid_name(err);
    assert!(repo.git(&["stash", "list"]).is_empty());
    assert_eq!(head(&repo), "main");
    rt.block_on(core.shutdown());
}
