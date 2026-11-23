mod support;

use branchkite_core::github::merged::is_merged;
use branchkite_core::github::{BranchPr, PrState};
use support::{with_ctx, TestRepo};

fn pr(head: &str, state: PrState) -> BranchPr {
    BranchPr {
        number: 1,
        url: "https://github.com/o/r/pull/1".into(),
        title: "t".into(),
        state,
        is_draft: false,
        head_sha: head.into(),
        base_ref: "main".into(),
    }
}

fn two_commits() -> (TestRepo, String, String) {
    let repo = TestRepo::new();
    repo.write("a.txt", "1");
    let a = repo.commit("a");
    repo.write("a.txt", "2");
    let b = repo.commit("b");
    (repo, a, b)
}

#[test]
fn tip_equals_head_is_merged() {
    let (repo, _a, b) = two_commits();
    let p = pr(&b, PrState::Merged);
    assert!(with_ctx(&repo, |ctx| is_merged(ctx, &b, Some(&p), false)));
}

#[test]
fn tip_ancestor_of_head_is_merged() {
    let (repo, a, b) = two_commits();
    let p = pr(&b, PrState::Merged);
    assert!(with_ctx(&repo, |ctx| is_merged(ctx, &a, Some(&p), false)));
}

#[test]
fn commit_after_merge_not_merged() {
    let (repo, a, b) = two_commits();
    let p = pr(&a, PrState::Merged);
    assert!(!with_ctx(&repo, |ctx| is_merged(ctx, &b, Some(&p), false)));
}

#[test]
fn head_object_missing_only_equality() {
    let (repo, _a, b) = two_commits();
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let p = pr(missing, PrState::Merged);
    assert!(!with_ctx(&repo, |ctx| is_merged(ctx, &b, Some(&p), false)));
    assert!(with_ctx(&repo, |ctx| is_merged(
        ctx,
        missing,
        Some(&p),
        false
    )));
}

#[test]
fn open_pr_never_merged() {
    let (repo, _a, b) = two_commits();
    let p = pr(&b, PrState::Merged);
    assert!(!with_ctx(&repo, |ctx| is_merged(ctx, &b, Some(&p), true)));
    let open = pr(&b, PrState::Open);
    assert!(!with_ctx(&repo, |ctx| is_merged(
        ctx,
        &b,
        Some(&open),
        false
    )));
    assert!(!with_ctx(&repo, |ctx| is_merged(ctx, &b, None, false)));
}
