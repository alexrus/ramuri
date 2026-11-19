mod support;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

use branchkite_core::{resolve_login_env, scan_repo, ProcEnv, RepoData, WorktreeCounts};
use support::TestRepo;

fn env() -> ProcEnv {
    resolve_login_env().expect("git on PATH")
}

fn scan(repo: &TestRepo) -> RepoData {
    scan_repo(&env(), repo.path(), None).expect("scan")
}

#[test]
fn clean_is_zero() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("init");
    let data = scan(&repo);
    assert_eq!(data.worktree, WorktreeCounts::default());
    assert_eq!(data.stash_count, 0);
}

#[test]
fn staged_unstaged_untracked() {
    let repo = TestRepo::new();
    repo.write("staged.txt", "s\n");
    repo.write("modified.txt", "m\n");
    repo.commit("init");
    repo.write("staged.txt", "s2\n");
    repo.git(&["add", "staged.txt"]);
    repo.write("modified.txt", "m2\n");
    repo.write("new1.txt", "n1\n");
    repo.write("sub/new2.txt", "n2\n");

    let wt = scan(&repo).worktree;
    assert_eq!((wt.staged, wt.unstaged, wt.untracked), (1, 1, 2));
    assert_eq!(wt.conflicted, 0);
    assert_eq!(wt.changed_paths, 4);
}

#[test]
fn partially_staged_counts_once() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("init");
    repo.write("a.txt", "1\n2\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "1\n2\n3\n");

    let wt = scan(&repo).worktree;
    assert_eq!((wt.staged, wt.unstaged), (1, 1));
    assert_eq!(wt.changed_paths, 1);
}

#[test]
fn conflicted_counted() {
    let repo = TestRepo::new();
    repo.write("a.txt", "base\n");
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "feat"]);
    repo.write("a.txt", "feat\n");
    repo.commit("feat");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", "main\n");
    repo.commit("main");
    assert!(
        !repo.git_may_fail(&["merge", "-q", "feat"]),
        "merge must conflict"
    );

    let wt = scan(&repo).worktree;
    assert_eq!(wt.conflicted, 1);
    assert_eq!((wt.staged, wt.unstaged, wt.untracked), (0, 0, 0));
    assert_eq!(wt.changed_paths, 1);
}

#[test]
fn lines_vs_head() {
    let repo = TestRepo::new();
    repo.write("a.txt", "x\ny\n");
    repo.commit("init");
    // Index: y -> z (+1 -1). Work tree on top: two more lines (+2).
    repo.write("a.txt", "x\nz\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "x\nz\nw1\nw2\n");

    let wt = scan(&repo).worktree;
    assert_eq!((wt.lines_added, wt.lines_removed), (3, 1));
}

#[test]
fn binary_counts_zero_lines() {
    let repo = TestRepo::new();
    repo.write("bin.dat", "a\0b\n");
    repo.commit("init");
    repo.write("bin.dat", "a\0c\nmore\0\n");

    let wt = scan(&repo).worktree;
    assert_eq!(wt.unstaged, 1);
    assert_eq!((wt.lines_added, wt.lines_removed), (0, 0));
}

#[test]
fn unicode_and_space_paths() {
    let repo = TestRepo::new();
    repo.write("dir ă/fișier 1.txt", "a\n");
    let wt = scan(&repo).worktree;
    assert_eq!((wt.untracked, wt.changed_paths), (1, 1));

    repo.commit("init");
    repo.write("dir ă/fișier 1.txt", "a\nb\n");
    let wt = scan(&repo).worktree;
    assert_eq!((wt.unstaged, wt.changed_paths), (1, 1));
    assert_eq!((wt.lines_added, wt.lines_removed), (1, 0));
}

#[test]
fn renamed_with_special_chars_counts_once() {
    let repo = TestRepo::new();
    repo.write("old name ă.txt", "1\n2\n3\n4\n5\n");
    repo.commit("init");
    repo.git(&["mv", "old name ă.txt", "new name ș.txt"]);
    repo.write("new name ș.txt", "1\n2\n3\n4\n5\n6\n");

    let wt = scan(&repo).worktree;
    assert_eq!((wt.staged, wt.unstaged), (1, 1));
    assert_eq!(wt.changed_paths, 1);
    assert_eq!((wt.lines_added, wt.lines_removed), (1, 0));
}

#[test]
fn unborn_counts() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n2\n");
    repo.git(&["add", "a.txt"]);
    let wt = scan(&repo).worktree;
    assert_eq!(wt.staged, 1);
    assert_eq!((wt.unstaged, wt.untracked, wt.changed_paths), (0, 0, 1));
    assert_eq!((wt.lines_added, wt.lines_removed), (2, 0));

    // Work tree vs the empty tree: +3 (the index's +2 plus one more line).
    repo.write("a.txt", "1\n2\n3\n");
    let wt = scan(&repo).worktree;
    assert_eq!((wt.staged, wt.unstaged), (1, 1));
    assert_eq!((wt.lines_added, wt.lines_removed), (3, 0));
}

#[test]
fn unborn_unstaged_removal_not_double_counted() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n2\n3\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "1\n2\n");

    let wt = scan(&repo).worktree;
    assert_eq!((wt.staged, wt.unstaged), (1, 1));
    // The work tree holds 2 lines vs the empty tree. Summing staged (+3) and unstaged (-1)
    // diffs would give 3 / 1.
    assert_eq!((wt.lines_added, wt.lines_removed), (2, 0));
}

#[test]
fn stash_count_two() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("init");
    repo.write("a.txt", "b\n");
    repo.git(&["stash", "-q"]);
    repo.write("a.txt", "c\n");
    repo.git(&["stash", "-q"]);

    let data = scan(&repo);
    assert_eq!(data.stash_count, 2);
    assert_eq!(data.worktree, WorktreeCounts::default());
}

/// Rewrites every file with its same contents, so the index stat data is stale and a
/// plain `git status` would refresh and write the index (taking `index.lock`).
fn touch_all(repo: &TestRepo, n: usize) {
    for i in 0..n {
        repo.write(&format!("f{i}.txt"), &format!("{i}\n"));
    }
}

#[test]
fn scan_takes_no_lock() {
    const FILES: usize = 200;
    let repo = TestRepo::new();
    touch_all(&repo, FILES);
    repo.commit("init");
    let lock = repo.path().join(".git/index.lock");

    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicUsize::new(0));
    let poller = {
        let (stop, seen, lock) = (stop.clone(), seen.clone(), lock.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if lock.exists() {
                    seen.fetch_add(1, Ordering::Relaxed);
                }
            }
        })
    };

    let env = env();
    for _ in 0..20 {
        touch_all(&repo, FILES);
        scan_repo(&env, repo.path(), None).expect("scan");
    }
    stop.store(true, Ordering::Relaxed);
    poller.join().unwrap();

    assert_eq!(seen.load(Ordering::Relaxed), 0, "index.lock appeared");
    assert!(!lock.exists());
    // Deterministic guard alongside the poll: every CLI read is lock-free.
    let cmd = env.git_read(repo.path());
    assert_eq!(
        cmd.get_args().next().and_then(|a| a.to_str()),
        Some("--no-optional-locks")
    );
}

/// Sanity check for `scan_takes_no_lock`: the same poll does see the lock when `git status`
/// runs without `--no-optional-locks`, so the zero above is meaningful.
#[test]
fn lock_poll_detects_plain_status() {
    const FILES: usize = 200;
    let repo = TestRepo::new();
    touch_all(&repo, FILES);
    repo.commit("init");
    let lock = repo.path().join(".git/index.lock");

    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicUsize::new(0));
    let poller = {
        let (stop, seen, lock) = (stop.clone(), seen.clone(), lock.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if lock.exists() {
                    seen.fetch_add(1, Ordering::Relaxed);
                }
            }
        })
    };
    for _ in 0..20 {
        touch_all(&repo, FILES);
        repo.git(&["status", "--porcelain=v2"]);
        if seen.load(Ordering::Relaxed) > 0 {
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    poller.join().unwrap();
    assert!(
        seen.load(Ordering::Relaxed) > 0,
        "poll never saw index.lock"
    );
}
