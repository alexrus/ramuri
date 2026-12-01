mod support;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ramuri_core::queries::FileStatus;
use ramuri_core::{
    Core, CoreEvent, CoreOptions, NameCheck, RepoId, SnapshotStatus, SwitchError, SwitchMode,
    Tuning,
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

/// `main` with `a.txt`, plus a `feature` branch one commit ahead that
/// changes `a.txt`. HEAD ends on `main`.
fn two_branches() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("initial");
    repo.git(&["switch", "-q", "-c", "feature"]);
    repo.write("a.txt", "feature\n");
    repo.commit("feature work");
    repo.git(&["switch", "-q", "main"]);
    repo
}

/// A real conflicted merge of `other` into `main` on `conf.txt`.
fn conflicted_merge(repo: &TestRepo) {
    repo.write("conf.txt", "base\n");
    repo.commit("initial");
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("conf.txt", "other\n");
    repo.commit("other change");
    repo.git(&["switch", "-q", "main"]);
    repo.write("conf.txt", "main\n");
    repo.commit("main change");
    assert!(
        !repo.git_may_fail(&["merge", "other"]),
        "merge must conflict"
    );
}

fn head(repo: &TestRepo) -> String {
    repo.git(&["rev-parse", "--abbrev-ref", "HEAD"])
}

#[test]
fn worktree_files_statuses() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = TestRepo::new();
    repo.write("mod.txt", "one\n");
    repo.write("del.txt", "gone\n");
    repo.write("ren.txt", "line 1\nline 2\nline 3\nline 4\nline 5\n");
    conflicted_merge(&repo);
    // The merge left HEAD on main with `conf.txt` conflicted; now add one of each other kind.
    repo.write("mod.txt", "two\n");
    repo.write("add.txt", "new\n");
    repo.git(&["add", "add.txt"]);
    repo.git(&["rm", "-q", "del.txt"]);
    repo.git(&["mv", "ren.txt", "ren2.txt"]);
    repo.write("dir ă/fișier 1.txt", "u\n");

    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    let got = core.get_worktree_files(id).expect("query runs");
    assert!(got.version >= 1);
    let by_path: BTreeMap<String, FileStatus> = got
        .value
        .files
        .iter()
        .map(|f| (f.path.clone(), f.status))
        .collect();
    assert_eq!(by_path.len(), got.value.files.len(), "each path once");
    let want: BTreeMap<String, FileStatus> = [
        ("mod.txt", FileStatus::Modified),
        ("add.txt", FileStatus::Added),
        ("del.txt", FileStatus::Deleted),
        ("ren2.txt", FileStatus::Renamed),
        ("dir ă/fișier 1.txt", FileStatus::Untracked),
        ("conf.txt", FileStatus::Conflicted),
    ]
    .into_iter()
    .map(|(p, s)| (p.to_owned(), s))
    .collect();
    assert_eq!(by_path, want);
    rt.block_on(core.shutdown());
}

#[test]
fn worktree_files_unknown_repo() {
    let rt = runtime();
    let _guard = rt.enter();
    let data_dir = tempfile::tempdir().unwrap();
    let core = Core::start_with(
        data_dir.path().to_path_buf(),
        Arc::new(RecordingSink::new()),
        None,
        CoreOptions::default(),
    )
    .unwrap();
    assert!(matches!(
        core.get_worktree_files(RepoId(99)),
        Err(ramuri_core::RunError::RepoRemoved)
    ));
    assert!(matches!(
        core.switch_branch(RepoId(99), "x", SwitchMode::Plain),
        Err(SwitchError::Git { .. })
    ));
    rt.block_on(core.shutdown());
}

#[test]
fn switch_plain_clean_switches() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    core.switch_branch(id, "feature", SwitchMode::Plain)
        .expect("clean switch");
    assert_eq!(head(&repo), "feature");
    rt.block_on(core.shutdown());
}

#[test]
fn switch_plain_dirty_returns_dirty() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());

    // Dirtied after the snapshot judged the tree clean.
    repo.write("a.txt", "edited\n");
    assert_eq!(
        core.switch_branch(id, "feature", SwitchMode::Plain),
        Err(SwitchError::Dirty)
    );
    assert_eq!(head(&repo), "main");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "edited\n"
    );

    repo.git(&["checkout", "--", "a.txt"]);
    repo.write("untracked.txt", "u\n");
    assert_eq!(
        core.switch_branch(id, "feature", SwitchMode::Plain),
        Err(SwitchError::Dirty)
    );
    assert_eq!(head(&repo), "main");
    rt.block_on(core.shutdown());
}

#[test]
fn switch_refused_during_merge() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = TestRepo::new();
    conflicted_merge(&repo);
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    for mode in [SwitchMode::Plain, SwitchMode::Stash, SwitchMode::BringAlong] {
        assert_eq!(
            core.switch_branch(id, "other", mode),
            Err(SwitchError::OperationInProgress)
        );
        assert_eq!(
            core.create_branch(id, "new", None, mode),
            Err(SwitchError::OperationInProgress)
        );
    }
    assert_eq!(head(&repo), "main");
    assert!(repo.git(&["stash", "list"]).is_empty());
    rt.block_on(core.shutdown());
}

#[test]
fn switch_refused_when_git_dir_shows_operation_before_snapshot() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    // The snapshot (operation None) is stale: the marker file is what counts.
    let head_sha = repo.git(&["rev-parse", "HEAD"]);
    std::fs::write(
        repo.path().join(".git/CHERRY_PICK_HEAD"),
        format!("{head_sha}\n"),
    )
    .unwrap();
    assert_eq!(
        core.switch_branch(id, "feature", SwitchMode::BringAlong),
        Err(SwitchError::OperationInProgress)
    );
    rt.block_on(core.shutdown());
}

#[test]
fn switch_stash_includes_untracked() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("untracked.txt", "u\n");
    core.switch_branch(id, "feature", SwitchMode::Stash)
        .expect("stash then switch");
    assert_eq!(head(&repo), "feature");
    let top = repo.git(&["stash", "list", "-1", "--format=%gs"]);
    assert!(
        top.ends_with("Ramuri: main before switch"),
        "stash message: {top}"
    );
    assert!(!repo.path().join("untracked.txt").exists());
    rt.block_on(core.shutdown());
}

#[test]
fn switch_stash_failing_switch_reports_stash() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    let err = core
        .switch_branch(id, "no-such-branch", SwitchMode::Stash)
        .unwrap_err();
    match err {
        SwitchError::Git { stderr, stashed } => {
            assert!(!stderr.is_empty());
            assert_eq!(stashed.as_deref(), Some("Ramuri: main before switch"));
        }
        other => panic!("unexpected {other:?}"),
    }
    // Stash is kept, never auto-applied.
    assert_eq!(repo.git(&["stash", "list"]).lines().count(), 1);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "base\n"
    );
    rt.block_on(core.shutdown());
}

#[test]
fn switch_stash_on_clean_tree_reports_no_stash() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    let err = core
        .switch_branch(id, "no-such-branch", SwitchMode::Stash)
        .unwrap_err();
    assert!(
        matches!(err, SwitchError::Git { stashed: None, .. }),
        "{err:?}"
    );
    assert!(repo.git(&["stash", "list"]).is_empty());
    rt.block_on(core.shutdown());
}

#[test]
fn switch_bring_along_conflict_unchanged() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "local\n");
    let err = core
        .switch_branch(id, "feature", SwitchMode::BringAlong)
        .unwrap_err();
    match err {
        SwitchError::Git { stderr, stashed } => {
            assert!(stderr.contains("would be overwritten"), "{stderr}");
            assert_eq!(stashed, None);
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(head(&repo), "main");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "local\n"
    );
    assert!(repo.git(&["stash", "list"]).is_empty());
    rt.block_on(core.shutdown());
}

#[test]
fn switch_bring_along_carries_clean_changes() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("untracked.txt", "u\n");
    core.switch_branch(id, "feature", SwitchMode::BringAlong)
        .expect("carries along");
    assert_eq!(head(&repo), "feature");
    assert!(repo.path().join("untracked.txt").exists());
    rt.block_on(core.shutdown());
}

#[test]
fn create_from_active_carries_changes() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    // Mode is ignored when creating from the active branch.
    core.create_branch(id, "new", None, SwitchMode::Plain)
        .expect("creates");
    assert_eq!(head(&repo), "new");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "edited\n"
    );
    rt.block_on(core.shutdown());
}

#[test]
fn create_from_other_with_stash() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    core.create_branch(id, "new", Some("feature".into()), SwitchMode::Stash)
        .expect("creates");
    assert_eq!(head(&repo), "new");
    assert_eq!(
        repo.git(&["rev-parse", "HEAD"]),
        repo.git(&["rev-parse", "feature"])
    );
    assert_eq!(repo.git(&["stash", "list"]).lines().count(), 1);
    rt.block_on(core.shutdown());
}

#[test]
fn create_from_other_plain_dirty_returns_dirty() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    assert_eq!(
        core.create_branch(id, "new", Some("feature".into()), SwitchMode::Plain),
        Err(SwitchError::Dirty)
    );
    assert_eq!(head(&repo), "main");
    assert!(repo.git(&["branch", "--list", "new"]).is_empty());
    rt.block_on(core.shutdown());
}

#[test]
fn name_check() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    repo.git(&["branch", "fix"]);
    repo.git(&["branch", "fix-2"]);
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());

    match core.check_branch_name(id, "my branch").unwrap() {
        NameCheck::Invalid { reason, suggestion } => {
            assert_eq!(suggestion, "my-branch");
            assert!(reason.contains("spaces"), "{reason}");
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(
        core.check_branch_name(id, "fix").unwrap(),
        NameCheck::Exists {
            suggestion: "fix-3".into()
        }
    );
    assert_eq!(
        core.check_branch_name(id, "feat/ok").unwrap(),
        NameCheck::Ok
    );
    rt.block_on(core.shutdown());
}

#[test]
fn create_branch_rejects_dash_name() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    let err = core
        .create_branch(id, "-f", Some("feature".into()), SwitchMode::Stash)
        .unwrap_err();
    assert_eq!(
        err,
        SwitchError::Git {
            stderr: "Invalid branch name".into(),
            stashed: None
        }
    );
    assert!(repo.git(&["stash", "list"]).is_empty());
    assert_eq!(repo.git(&["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    rt.block_on(core.shutdown());
}

#[test]
fn switch_branch_rejects_dash_name() {
    let rt = runtime();
    let _guard = rt.enter();
    let repo = two_branches();
    let data_dir = tempfile::tempdir().unwrap();
    let (core, id) = open(data_dir.path(), repo.path());
    repo.write("a.txt", "edited\n");
    let err = core.switch_branch(id, "-f", SwitchMode::Stash).unwrap_err();
    assert_eq!(
        err,
        SwitchError::Git {
            stderr: "Invalid branch name".into(),
            stashed: None
        }
    );
    assert!(repo.git(&["stash", "list"]).is_empty());
    assert_eq!(repo.git(&["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    rt.block_on(core.shutdown());
}
