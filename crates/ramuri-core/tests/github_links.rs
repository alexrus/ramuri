//! Pure GitHub link helpers: the Create PR URL and the openable-URL check.

use std::collections::BTreeMap;

use ramuri_core::github::links::{create_pr_url, is_openable_github_url, repo_url};
use ramuri_core::{
    BaseInfo, BaseSource, CreatePrBlocked, GitHubRepo, GitHubRepoStatus, Head, LocalBranch,
    Operation, ParentRepo, RepoData, RepoGitHubState, RepoId, RepoSlug, Upstream, WorktreeCounts,
};
use time::OffsetDateTime;

fn branch(name: &str, upstream: Option<&str>) -> LocalBranch {
    LocalBranch {
        name: name.into(),
        tip_sha: "a".repeat(40),
        tip_time: OffsetDateTime::UNIX_EPOCH,
        is_head: false,
        upstream: upstream.map(|r| Upstream {
            ref_name: r.into(),
            ahead: 0,
            behind: 0,
        }),
        upstream_configured: upstream.is_some(),
        merged_into_base: false,
        checked_out_in: None,
    }
}

fn data(branches: Vec<LocalBranch>) -> RepoData {
    RepoData {
        head: Head::Branch {
            name: "main".into(),
        },
        operation: Operation::None,
        base: Some(BaseInfo {
            name: "main".into(),
            source: BaseSource::Auto,
        }),
        local_branches: branches,
        remote_branches: vec![],
        worktree: WorktreeCounts::default(),
        stash_count: 0,
        linked_worktrees: vec![],
        last_activity: None,
    }
}

fn status(state: RepoGitHubState, parent: Option<ParentRepo>) -> GitHubRepoStatus {
    GitHubRepoStatus {
        repo_id: RepoId(1),
        fetched_at: None,
        state,
        stale: false,
        repo: Some(GitHubRepo {
            owner: "o".into(),
            name: "n".into(),
            is_fork: parent.is_some(),
            parent,
        }),
        branches: BTreeMap::new(),
    }
}

#[test]
fn create_pr_url_plain_and_fork() {
    let d = data(vec![branch("feat", Some("refs/remotes/origin/feat"))]);
    assert_eq!(
        create_pr_url(&status(RepoGitHubState::Ok, None), &d, "feat"),
        Ok("https://github.com/o/n/compare/main...feat?expand=1".to_string())
    );
    let parent = ParentRepo {
        owner: "up".into(),
        name: "n".into(),
        default_branch: "develop".into(),
    };
    assert_eq!(
        create_pr_url(&status(RepoGitHubState::Ok, Some(parent)), &d, "feat"),
        Ok("https://github.com/up/n/compare/develop...o:feat?expand=1".to_string())
    );
}

#[test]
fn create_pr_url_encodes_path_parts() {
    let d = data(vec![branch("local", Some("refs/remotes/origin/feat/ă b"))]);
    assert_eq!(
        create_pr_url(&status(RepoGitHubState::Ok, None), &d, "local"),
        Ok("https://github.com/o/n/compare/main...feat/%C4%83%20b?expand=1".to_string())
    );
}

#[test]
fn create_pr_without_upstream_blocked() {
    let d = data(vec![
        branch("feat", None),
        branch("other", Some("refs/remotes/upstream/other")),
    ]);
    let ok = status(RepoGitHubState::Ok, None);
    assert_eq!(
        create_pr_url(&ok, &d, "feat"),
        Err(CreatePrBlocked::NoUpstream)
    );
    // An upstream on another remote is not `origin`.
    assert_eq!(
        create_pr_url(&ok, &d, "other"),
        Err(CreatePrBlocked::NoUpstream)
    );
    let tracked = data(vec![branch("feat", Some("refs/remotes/origin/feat"))]);
    for state in [RepoGitHubState::NoGitHubRemote, RepoGitHubState::SignedOut] {
        assert_eq!(
            create_pr_url(&status(state, None), &tracked, "feat"),
            Err(CreatePrBlocked::Hidden)
        );
    }
    // Ok without repo metadata: nothing to link to.
    let mut no_repo = status(RepoGitHubState::Ok, None);
    no_repo.repo = None;
    assert_eq!(
        create_pr_url(&no_repo, &tracked, "feat"),
        Err(CreatePrBlocked::Hidden)
    );
    // No base and no parent: the default branch is unknown.
    let mut no_base = tracked.clone();
    no_base.base = None;
    assert_eq!(
        create_pr_url(&ok, &no_base, "feat"),
        Err(CreatePrBlocked::Hidden)
    );
}

#[test]
fn open_url_rejects_non_github() {
    for bad in [
        "http://github.com/x",
        "https://github.com.evil/x",
        "https://evil.com/https://github.com/",
        "https://u@github.com/x",
        "javascript:alert(1)",
        "https://github.com:8443/x",
        "https://github.com",
        "https://github.com/x y",
        "https://github.com/x\\@evil.com",
        "HTTPS://github.com/x",
        "https://github.com/o/n/pull/1\u{202E}",
        "https://github.com/o/\u{200B}n",
        "https://github.com/o/n\u{e9}",
        "",
    ] {
        assert!(!is_openable_github_url(bad), "{bad:?} must be rejected");
    }
    for good in [
        "https://github.com/o/n/pull/1",
        "https://github.com/o/n/compare/main...feat?expand=1",
        "https://github.com/o/n/pull/1#issuecomment-2",
    ] {
        assert!(is_openable_github_url(good), "{good:?} must be accepted");
    }
}

#[test]
fn repo_url_is_the_github_home_page() {
    let slug = RepoSlug {
        owner: "o".into(),
        name: "r".into(),
    };
    assert_eq!(repo_url(&slug), "https://github.com/o/r");
    assert!(is_openable_github_url(&repo_url(&slug)));
}
