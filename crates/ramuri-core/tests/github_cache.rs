mod support;

use std::collections::BTreeMap;

use ramuri_core::github::cache::{self, CachedStatus};
use ramuri_core::github::merged::apply_merged;
use ramuri_core::github::{
    BranchGitHub, BranchPr, GitHubRepoStatus, PrState, RepoGitHubState, RepoSlug,
};
use ramuri_core::providers::ChecksState;
use ramuri_core::snapshot::{Head, LocalBranch, Operation, RepoData, WorktreeCounts};
use ramuri_core::{delete_repo_files, repo_dir, RepoId};
use support::{with_ctx, TestRepo};
use time::OffsetDateTime;

fn slug(o: &str, n: &str) -> RepoSlug {
    RepoSlug {
        owner: o.into(),
        name: n.into(),
    }
}

fn status(head: &str, merged: bool) -> GitHubRepoStatus {
    let mut branches = BTreeMap::new();
    branches.insert(
        "feat".to_string(),
        BranchGitHub {
            pr: Some(BranchPr {
                number: 1,
                url: "u".into(),
                title: "t".into(),
                state: PrState::Merged,
                is_draft: false,
                head_sha: head.into(),
                base_ref: "main".into(),
            }),
            checks: ChecksState::None,
            merged,
        },
    );
    GitHubRepoStatus {
        repo_id: RepoId(7),
        fetched_at: Some(OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()),
        state: RepoGitHubState::Ok,
        stale: false,
        repo: None,
        branches,
    }
}

fn data(tip: &str) -> RepoData {
    RepoData {
        head: Head::Branch {
            name: "main".into(),
        },
        operation: Operation::None,
        base: None,
        local_branches: vec![LocalBranch {
            name: "feat".into(),
            tip_sha: tip.into(),
            tip_time: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
            is_head: false,
            upstream: None,
            upstream_configured: false,
            merged_into_base: false,
            checked_out_in: None,
        }],
        remote_branches: vec![],
        worktree: WorktreeCounts::default(),
        stash_count: 0,
        linked_worktrees: vec![],
        last_activity: None,
    }
}

#[test]
fn cache_roundtrip_and_corrupt_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(7);
    assert!(cache::load(dir.path(), id).is_none());
    let st = status(&"a".repeat(40), true);
    cache::save(dir.path(), id, &slug("a", "x"), &st).unwrap();
    let c = cache::load(dir.path(), id).unwrap();
    assert_eq!((c.owner.as_str(), c.name.as_str()), ("a", "x"));
    assert_eq!(c.status, st);

    let path = repo_dir(dir.path(), id).join("github.json");
    std::fs::write(&path, "garbage").unwrap();
    assert!(cache::load(dir.path(), id).is_none());
    assert!(!path.exists());
    assert!(repo_dir(dir.path(), id).join("github.json.bak").exists());
}

#[test]
fn startup_recomputes_merged() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1");
    let a = repo.commit("a");
    repo.write("a.txt", "2");
    let b = repo.commit("b");
    let cached = CachedStatus {
        owner: "a".into(),
        name: "x".into(),
        status: status(&a, true),
    };
    let mut st = cache::restore(cached, Some(&slug("a", "x"))).unwrap();
    assert!(st.stale);
    with_ctx(&repo, |ctx| apply_merged(ctx, &data(&b), &mut st.branches));
    assert!(!st.branches["feat"].merged);
    with_ctx(&repo, |ctx| apply_merged(ctx, &data(&a), &mut st.branches));
    assert!(st.branches["feat"].merged);
}

#[test]
fn cache_dropped_when_origin_changed() {
    let mk = || CachedStatus {
        owner: "a".into(),
        name: "x".into(),
        status: status(&"a".repeat(40), false),
    };
    assert!(cache::restore(mk(), Some(&slug("b", "y"))).is_none());
    assert!(cache::restore(mk(), None).is_none());
    assert!(cache::restore(mk(), Some(&slug("A", "X"))).is_some());
}

#[test]
fn cache_removed_with_repo() {
    let dir = tempfile::tempdir().unwrap();
    let id = RepoId(7);
    cache::save(
        dir.path(),
        id,
        &slug("a", "x"),
        &status(&"a".repeat(40), false),
    )
    .unwrap();
    let path = repo_dir(dir.path(), id).join("github.json");
    assert!(path.exists());
    delete_repo_files(dir.path(), id).unwrap();
    assert!(!path.exists());
}
