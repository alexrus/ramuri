mod support;

use branchkite_core::{
    default_file_groups, worktree_files, FileGroupMatcher, FileStatus, WorktreeFile,
};
use support::{with_ctx, TestRepo};

fn files(repo: &TestRepo) -> Vec<WorktreeFile> {
    let matcher = FileGroupMatcher::new(&default_file_groups());
    with_ctx(repo, |ctx| worktree_files(ctx, &matcher).unwrap().files)
}

fn one(repo: &TestRepo, path: &str) -> WorktreeFile {
    let all = files(repo);
    let mut hits = all.into_iter().filter(|f| f.path == path);
    let f = hits.next().unwrap_or_else(|| panic!("{path} listed"));
    assert!(hits.next().is_none(), "{path} once");
    f
}

fn base() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.commit("seed");
    repo
}

#[test]
fn worktree_file_keeps_derived_status() {
    let repo = base();
    repo.write("seed.txt", "seed\nmore\n");
    repo.write("new.txt", "n\n");
    repo.git(&["add", "new.txt"]);
    repo.write("untr.txt", "u\n");
    let added = one(&repo, "new.txt");
    assert_eq!((added.index_status, added.status), ('A', FileStatus::Added));
    let edited = one(&repo, "seed.txt");
    assert_eq!(edited.worktree_status, 'M');
    assert_eq!(edited.status, FileStatus::Modified);
    let untr = one(&repo, "untr.txt");
    assert_eq!((untr.index_status, untr.worktree_status), ('?', '?'));
    assert_eq!(untr.status, FileStatus::Untracked);

    // Conflict.
    repo.commit("wip");
    repo.write("c.txt", "base\n");
    repo.commit("c");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("c.txt", "side\n");
    repo.commit("side");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("c.txt", "main\n");
    repo.commit("main");
    assert!(!repo.git_may_fail(&["merge", "side"]));
    let c = one(&repo, "c.txt");
    assert!(c.conflicted);
    assert_eq!(c.status, FileStatus::Conflicted);
    assert_eq!((c.index_status, c.worktree_status), ('U', 'U'));
}

#[test]
fn partially_staged_has_both_sides() {
    let repo = TestRepo::new();
    repo.write("a.txt", "0\n");
    repo.commit("a");
    repo.write("a.txt", "0\n1\n2\n3\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "0\n1\n2\n3\n4\n5\n");
    let f = one(&repo, "a.txt");
    assert_eq!(f.staged_lines.added, 3);
    assert_eq!(f.unstaged_lines.added, 2);
}

#[test]
fn rename_has_orig_path() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n2\n3\n4\n5\n");
    repo.commit("a");
    repo.git(&["mv", "a.txt", "b.txt"]);
    let f = one(&repo, "b.txt");
    assert_eq!(f.orig_path.as_deref(), Some("a.txt"));
    assert_eq!(f.index_status, 'R');
}

#[test]
fn binary_flagged_without_counts() {
    let repo = base();
    std::fs::write(
        repo.path().join("p.png"),
        [0x89, b'P', b'N', b'G', 0, 1, 2, 3, 0, 0xff],
    )
    .unwrap();
    repo.git(&["add", "p.png"]);
    let f = one(&repo, "p.png");
    assert!(f.binary);
    assert_eq!((f.staged_lines.added, f.staged_lines.removed), (0, 0));
}

#[test]
fn untracked_counts_lines() {
    let repo = base();
    repo.write("u.txt", "a\nb\nc");
    let f = one(&repo, "u.txt");
    assert_eq!(f.unstaged_lines.added, 3);
    assert!(!f.binary);
}

#[test]
fn unicode_space_dash_paths() {
    let repo = base();
    repo.write("dir ă/-fișier 1.txt", "x\n");
    let paths: Vec<String> = files(&repo).into_iter().map(|f| f.path).collect();
    assert_eq!(paths, vec!["dir ă/-fișier 1.txt".to_owned()]);
}

#[test]
fn unborn_staged_file_counts() {
    let repo = TestRepo::new();
    repo.write("s.txt", "a\nb\n");
    repo.git(&["add", "s.txt"]);
    let f = one(&repo, "s.txt");
    assert_eq!(f.staged_lines.added, 2);
}

#[test]
fn group_index_assigned() {
    let repo = base();
    repo.write("docs/x.md", "d\n");
    repo.write("src/y.rs", "r\n");
    assert_eq!(one(&repo, "docs/x.md").group, 3);
    assert_eq!(one(&repo, "src/y.rs").group, 4);
}

#[test]
fn huge_untracked_not_read() {
    let repo = base();
    std::fs::write(repo.path().join("big.log"), vec![b'x'; 9 * 1024 * 1024]).unwrap();
    let f = one(&repo, "big.log");
    assert_eq!((f.unstaged_lines.added, f.unstaged_lines.removed), (0, 0));
    assert!(!f.binary);
}
