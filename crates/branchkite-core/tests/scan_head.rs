mod support;

use branchkite_core::{
    resolve_login_env, scan_repo, BaseInfo, BaseSource, Head, Operation, ProcEnv, RepoData,
    ScanError,
};
use support::TestRepo;

fn env() -> ProcEnv {
    resolve_login_env().expect("git on PATH")
}

fn scan(repo: &TestRepo, base_override: Option<&str>) -> RepoData {
    scan_repo(&env(), repo.path(), base_override).expect("scan")
}

fn auto(name: &str) -> Option<BaseInfo> {
    Some(BaseInfo {
        name: name.to_string(),
        source: BaseSource::Auto,
    })
}

/// `main` and `feat` both change line 1 of `a.txt`; HEAD is left on `branch`.
fn diverged(branch: &str) -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feat"]);
    repo.write("a.txt", "feat\n");
    repo.commit("feat");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", "main\n");
    repo.commit("main");
    repo.git(&["checkout", "-q", branch]);
    repo
}

#[test]
fn head_branch() {
    let repo = TestRepo::new();
    repo.commit("init");
    let data = scan(&repo, None);
    assert_eq!(
        data.head,
        Head::Branch {
            name: "main".into()
        }
    );
    assert_eq!(data.operation, Operation::None);
}

#[test]
fn head_detached() {
    let repo = TestRepo::new();
    let sha = repo.commit("init");
    repo.git(&["checkout", "-q", "--detach"]);
    let data = scan(&repo, None);
    assert_eq!(data.head, Head::Detached { sha });
    // `main` still exists, so the check below is not vacuous.
    assert!(!data.local_branches.is_empty());
    assert!(data.local_branches.iter().all(|b| !b.is_head));
}

#[test]
fn head_unborn() {
    let repo = TestRepo::new();
    let data = scan(&repo, None);
    assert_eq!(
        data.head,
        Head::Unborn {
            name: "main".into()
        }
    );
    assert!(data.local_branches.is_empty());
    assert!(data.remote_branches.is_empty());
    assert_eq!(data.last_activity, None);
}

#[test]
fn operation_merge_conflict() {
    let repo = diverged("main");
    assert!(
        !repo.git_may_fail(&["merge", "-q", "feat"]),
        "merge must conflict"
    );
    assert_eq!(scan(&repo, None).operation, Operation::Merge);
}

#[test]
fn operation_rebase_stopped() {
    let repo = diverged("feat");
    assert!(!repo.git_may_fail(&["rebase", "main"]), "rebase must stop");
    assert_eq!(scan(&repo, None).operation, Operation::Rebase);
}

#[test]
fn base_main_auto() {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["branch", "master"]);
    assert_eq!(scan(&repo, None).base, auto("main"));
}

#[test]
fn base_master_auto() {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["branch", "-m", "main", "master"]);
    assert_eq!(scan(&repo, None).base, auto("master"));
}

#[test]
fn base_origin_head_auto() {
    let origin = TestRepo::new();
    origin.commit("init");
    origin.git(&["branch", "-m", "main", "trunk"]);
    let clone = TestRepo::clone_of(&origin);
    assert_eq!(
        clone.git(&["symbolic-ref", "refs/remotes/origin/HEAD"]),
        "refs/remotes/origin/trunk"
    );
    assert_eq!(scan(&clone, None).base, auto("trunk"));
}

#[test]
fn base_none_when_unknown() {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["branch", "-m", "main", "dev"]);
    assert_eq!(scan(&repo, None).base, None);
}

#[test]
fn base_override_wins() {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["branch", "develop"]);
    assert_eq!(
        scan(&repo, Some("develop")).base,
        Some(BaseInfo {
            name: "develop".into(),
            source: BaseSource::Override,
        })
    );
}

#[test]
fn base_override_missing_falls_back() {
    let repo = TestRepo::new();
    repo.commit("init");
    assert_eq!(scan(&repo, Some("gone")).base, auto("main"));
}

#[test]
fn last_activity_from_head_reflog() {
    let repo = TestRepo::new();
    repo.commit("init");
    let commit_time: i64 = repo.git(&["log", "-1", "--format=%ct"]).parse().unwrap();
    let got = scan(&repo, None)
        .last_activity
        .expect("reflog present")
        .unix_timestamp();
    assert!(
        (got - commit_time).abs() <= 2,
        "last_activity {got} vs commit {commit_time}"
    );
}

#[test]
fn missing_root_is_missing_error() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("nope");
    let err = scan_repo(&env(), &gone, None).unwrap_err();
    assert!(matches!(err, ScanError::Missing), "{err:?}");
}

#[test]
fn unsearchable_parent_is_unreadable_not_missing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let locked = dir.path().join("locked");
    let root = locked.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let res = scan_repo(&env(), &root, None);
    // Restore before asserting so the temp dir can always be cleaned up.
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    let err = res.unwrap_err();
    assert!(matches!(err, ScanError::Unreadable(_)), "{err:?}");
}
