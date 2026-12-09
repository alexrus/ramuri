mod support;

use ramuri_core::list_files;
use support::{with_ctx, TestRepo};

fn paths(repo: &TestRepo) -> Vec<String> {
    with_ctx(repo, |ctx| list_files(ctx).unwrap().paths)
}

#[test]
fn lists_tracked_and_untracked_not_ignored() {
    let repo = TestRepo::new();
    repo.write(".gitignore", "target/\n.env\n");
    repo.write("src/a.rs", "a\n");
    repo.commit("seed");
    repo.write("new.txt", "n\n");
    repo.write(".env", "x\n");
    repo.write("target/out.bin", "x\n");
    assert_eq!(paths(&repo), vec![".gitignore", "new.txt", "src/a.rs"]);
}

#[test]
fn deleted_tracked_file_still_listed_and_conflict_listed_once() {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.write("c.txt", "base\n");
    repo.commit("seed");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("c.txt", "side\n");
    repo.commit("side");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("c.txt", "main\n");
    repo.commit("main");
    assert!(!repo.git_may_fail(&["merge", "side"]));
    std::fs::remove_file(repo.path().join("seed.txt")).unwrap();
    let p = paths(&repo);
    assert_eq!(p.iter().filter(|x| *x == "c.txt").count(), 1);
    assert!(p.contains(&"seed.txt".to_string()));
}

#[test]
fn unborn_head_lists_untracked() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    assert_eq!(paths(&repo), vec!["a.txt"]);
}
