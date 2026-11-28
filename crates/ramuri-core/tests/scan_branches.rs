mod support;

use ramuri_core::{
    resolve_login_env, scan_repo, LocalBranch, ProcEnv, RemoteBranch, RepoData, Upstream,
};
use support::TestRepo;

fn env() -> ProcEnv {
    resolve_login_env().expect("git on PATH")
}

fn scan(repo: &TestRepo) -> RepoData {
    scan_repo(&env(), repo.path(), None).expect("scan")
}

fn local<'a>(data: &'a RepoData, name: &str) -> &'a LocalBranch {
    data.local_branches
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("local branch {name} in {:?}", data.local_branches))
}

fn remote<'a>(data: &'a RepoData, remote: &str, name: &str) -> &'a RemoteBranch {
    data.remote_branches
        .iter()
        .find(|b| b.remote == remote && b.name == name)
        .unwrap_or_else(|| {
            panic!(
                "remote branch {remote}/{name} in {:?}",
                data.remote_branches
            )
        })
}

/// `main` with one commit, then `feature` checked out from it.
fn repo_with_feature() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo
}

#[test]
fn ahead_behind_vs_local_upstream() {
    let origin = TestRepo::new();
    origin.commit("init");
    let clone = TestRepo::clone_of(&origin);
    clone.commit("local");
    origin.commit("remote 1");
    origin.commit("remote 2");

    let before = scan(&clone);
    assert_eq!(
        local(&before, "main").upstream,
        Some(Upstream {
            ref_name: "refs/remotes/origin/main".into(),
            ahead: 1,
            behind: 0,
        })
    );

    clone.git(&["fetch", "-q"]);
    let after = scan(&clone);
    assert_eq!(
        local(&after, "main").upstream,
        Some(Upstream {
            ref_name: "refs/remotes/origin/main".into(),
            ahead: 1,
            behind: 2,
        })
    );
}

#[test]
fn no_upstream_is_none() {
    let repo = TestRepo::new();
    repo.commit("init");
    let data = scan(&repo);
    assert_eq!(local(&data, "main").upstream, None);
    assert!(!local(&data, "main").upstream_configured);
}

#[test]
fn upstream_ref_gone_is_none() {
    let origin = TestRepo::new();
    origin.commit("init");
    origin.git(&["branch", "gone"]);
    let clone = TestRepo::clone_of(&origin);
    clone.git(&["checkout", "-q", "gone"]);
    assert!(local(&scan(&clone), "gone").upstream.is_some());

    origin.git(&["branch", "-D", "gone"]);
    clone.git(&["fetch", "-q", "--prune"]);
    // The config still names the upstream, but its remote ref is gone.
    assert_eq!(clone.git(&["config", "branch.gone.remote"]), "origin");
    let gone = scan(&clone);
    assert_eq!(local(&gone, "gone").upstream, None);
    assert!(local(&gone, "gone").upstream_configured);
}

#[test]
fn local_upstream_is_configured() {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["branch", "--track", "feat", "main"]);
    assert_eq!(repo.git(&["config", "branch.feat.remote"]), ".");
    let data = scan(&repo);
    assert_eq!(local(&data, "feat").upstream, None);
    assert!(local(&data, "feat").upstream_configured);
}

#[test]
fn merged_branch_true() {
    let repo = repo_with_feature();
    repo.commit("feature work");
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge feature", "feature"]);
    assert!(local(&scan(&repo), "feature").merged_into_base);
}

#[test]
fn fresh_branch_not_merged() {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["branch", "new"]);
    let data = scan(&repo);
    assert!(!local(&data, "new").merged_into_base);
    // The base branch itself is never "merged".
    assert!(!local(&data, "main").merged_into_base);
}

#[test]
fn branch_without_reflog_uses_ancestry() {
    let repo = TestRepo::new();
    repo.commit("init");
    repo.git(&["branch", "new"]);
    std::fs::remove_file(repo.path().join(".git/logs/refs/heads/new")).expect("remove reflog");
    assert!(local(&scan(&repo), "new").merged_into_base);
}

#[test]
fn unmerged_branch_false() {
    let repo = repo_with_feature();
    repo.commit("feature work");
    repo.git(&["checkout", "-q", "main"]);
    assert!(!local(&scan(&repo), "feature").merged_into_base);
}

#[test]
fn slash_names_kept() {
    let origin = TestRepo::new();
    origin.commit("init");
    origin.git(&["branch", "feature/login"]);
    let clone = TestRepo::clone_of(&origin);
    clone.git(&["branch", "feature/local"]);
    let data = scan(&clone);
    let _ = local(&data, "feature/local");
    let r = remote(&data, "origin", "feature/login");
    assert!(!r.has_local);
    let names: Vec<_> = data
        .local_branches
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(names, ["feature/local", "main"]);
}

#[test]
fn remote_head_not_listed() {
    let origin = TestRepo::new();
    origin.commit("init");
    let clone = TestRepo::clone_of(&origin);
    // The clone has the symref; it must still not be listed.
    assert_eq!(
        clone.git(&["symbolic-ref", "refs/remotes/origin/HEAD"]),
        "refs/remotes/origin/main"
    );
    let data = scan(&clone);
    assert!(data.remote_branches.iter().all(|b| b.name != "HEAD"));
    assert_eq!(data.remote_branches.len(), 1);
}

#[test]
fn has_local_tracks_upstream() {
    let origin = TestRepo::new();
    let sha = origin.commit("init");
    origin.git(&["branch", "other"]);
    let clone = TestRepo::clone_of(&origin);
    let data = scan(&clone);
    let main = remote(&data, "origin", "main");
    assert!(main.has_local);
    assert_eq!(main.tip_sha, sha);
    assert!(!remote(&data, "origin", "other").has_local);
}

#[test]
fn is_head_marks_current() {
    let repo = repo_with_feature();
    let sha = repo.commit("feature work");
    let data = scan(&repo);
    let feature = local(&data, "feature");
    assert!(feature.is_head);
    assert_eq!(feature.tip_sha, sha);
    let unix: i64 = repo
        .git(&["log", "-1", "--format=%ct", "feature"])
        .parse()
        .unwrap();
    assert_eq!(feature.tip_time.unix_timestamp(), unix);
    assert!(!local(&data, "main").is_head);
}
