mod support;

use std::path::PathBuf;

use ramuri_core::{resolve_login_env, scan_repo, Head, RepoData};
use support::TestRepo;

fn scan(path: &std::path::Path) -> RepoData {
    let env = resolve_login_env().expect("git on PATH");
    scan_repo(&env, path, None).expect("scan")
}

/// Main checkout with one commit, nested in a temp dir so `../a` stays inside it.
fn main_repo() -> (TestRepo, PathBuf) {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("init");
    let sibling = repo.path().parent().unwrap().to_path_buf();
    (repo, sibling)
}

#[test]
fn main_checkout_lists_linked_worktrees() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("init");
    let a = repo.path().join("../ramuri-lw-a");
    let b = repo.path().join("../ramuri-lw-b");
    repo.git(&["worktree", "add", "-q", a.to_str().unwrap(), "-b", "fa"]);
    repo.git(&["worktree", "add", "-q", b.to_str().unwrap(), "--detach"]);
    let data = scan(repo.path());
    assert_eq!(data.linked_worktrees.len(), 2);
    assert_eq!(data.linked_worktrees[0].root, a.canonicalize().unwrap());
    assert_eq!(
        data.linked_worktrees[0].head,
        Head::Branch { name: "fa".into() }
    );
    assert_eq!(data.linked_worktrees[1].root, b.canonicalize().unwrap());
    assert!(matches!(
        data.linked_worktrees[1].head,
        Head::Detached { .. }
    ));
    assert!(!data.linked_worktrees[0].prunable && !data.linked_worktrees[0].locked);
    for w in &data.linked_worktrees {
        std::fs::remove_dir_all(&w.root).ok();
    }
}

#[test]
fn linked_checkout_lists_nothing() {
    let (repo, _) = main_repo();
    let wt = repo.path().join(".agents/x");
    repo.git(&["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "fx"]);
    let data = scan(&wt.canonicalize().unwrap());
    assert!(data.linked_worktrees.is_empty());
    assert_eq!(data.head, Head::Branch { name: "fx".into() });
}

#[test]
fn branch_checked_out_elsewhere_is_marked() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("init");
    let a = repo.path().join("../ramuri-lw-mark");
    repo.git(&["worktree", "add", "-q", a.to_str().unwrap(), "-b", "fa"]);
    let data = scan(repo.path());
    let by = |n: &str| data.local_branches.iter().find(|b| b.name == n).unwrap();
    assert_eq!(by("fa").checked_out_in, Some(a.canonicalize().unwrap()));
    assert_eq!(by("main").checked_out_in, None);
    assert!(by("main").is_head);
    std::fs::remove_dir_all(a.canonicalize().unwrap()).ok();
}

#[test]
fn prunable_entry_is_kept() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("init");
    let a = repo.path().join("../ramuri-lw-gone");
    repo.git(&["worktree", "add", "-q", a.to_str().unwrap(), "-b", "fa"]);
    std::fs::remove_dir_all(&a).unwrap();
    let data = scan(repo.path());
    assert_eq!(data.linked_worktrees.len(), 1);
    assert!(data.linked_worktrees[0].prunable);
    // A stale entry does not claim the branch.
    let fa = data.local_branches.iter().find(|b| b.name == "fa").unwrap();
    assert_eq!(fa.checked_out_in, None);
}

#[test]
fn nested_worktree_not_in_parent_status() {
    let (repo, _) = main_repo();
    let wt = repo.path().join(".agents/x");
    repo.git(&["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "fx"]);
    std::fs::write(wt.join("new.txt"), "x\n").unwrap();
    std::fs::write(wt.join("a.txt"), "changed\n").unwrap();
    let data = scan(repo.path());
    assert_eq!(data.linked_worktrees.len(), 1);
    let w = &data.worktree;
    assert_eq!(
        (
            w.staged,
            w.unstaged,
            w.untracked,
            w.conflicted,
            w.changed_paths
        ),
        (0, 0, 0, 0, 0)
    );
    // A real change in the parent is still counted.
    repo.write("p.txt", "p\n");
    assert_eq!(scan(repo.path()).worktree.untracked, 1);
}

#[test]
fn old_cached_snapshot_loads() {
    let (repo, _) = main_repo();
    let mut v = serde_json::to_value(scan(repo.path())).unwrap();
    v.as_object_mut().unwrap().remove("linkedWorktrees");
    for b in v["localBranches"].as_array_mut().unwrap() {
        b.as_object_mut().unwrap().remove("checkedOutIn");
    }
    let data: RepoData = serde_json::from_value(v).unwrap();
    assert!(data.linked_worktrees.is_empty());
    assert_eq!(data.local_branches[0].checked_out_in, None);
}
