mod support;

use ramuri_core::branch_view::diff_query::{commit_file_diff, file_diff};
use ramuri_core::diff::{DiffSide, FileDiff, LineKind};
use support::{with_ctx, TestRepo};

fn diff(repo: &TestRepo, path: &str, side: DiffSide, full: bool) -> FileDiff {
    with_ctx(repo, |ctx| file_diff(ctx, path, None, side, full).unwrap())
}

fn added(d: &FileDiff) -> Vec<String> {
    d.hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter(|l| l.kind == LineKind::Add)
        .map(|l| l.text.clone())
        .collect()
}

fn base() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.commit("seed");
    repo
}

#[test]
fn staged_and_unstaged_parts_differ() {
    let repo = base();
    repo.write("f.txt", "one\n");
    repo.commit("f");
    repo.write("f.txt", "one\nstaged\n");
    repo.git(&["add", "f.txt"]);
    repo.write("f.txt", "one\nstaged\nunstaged\n");
    assert_eq!(
        added(&diff(&repo, "f.txt", DiffSide::Staged, false)),
        ["staged"]
    );
    assert_eq!(
        added(&diff(&repo, "f.txt", DiffSide::Unstaged, false)),
        ["unstaged"]
    );
}

#[test]
fn untracked_diff_all_added() {
    let repo = base();
    repo.write("new.txt", "a\nb\nc\n");
    let d = diff(&repo, "new.txt", DiffSide::Untracked, false);
    assert_eq!(d.status, 'A');
    let lines = &d.hunks[0].lines;
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|l| l.kind == LineKind::Add));
    let nos: Vec<_> = lines.iter().map(|l| l.new_no).collect();
    assert_eq!(nos, [Some(1), Some(2), Some(3)]);
}

#[test]
fn large_diff_placeholder_unless_full() {
    let repo = base();
    repo.write("big.txt", &"line\n".repeat(6_000));
    let d = diff(&repo, "big.txt", DiffSide::Untracked, false);
    assert!(d.too_large);
    assert_eq!(d.line_count, 6_000);
    assert!(d.hunks.is_empty());
    let f = diff(&repo, "big.txt", DiffSide::Untracked, true);
    assert!(!f.too_large);
    assert_eq!(f.hunks.iter().map(|h| h.lines.len()).sum::<usize>(), 6_000);
}

#[test]
fn commit_file_diff_root_and_merge() {
    let repo = TestRepo::new();
    repo.write("r.txt", "root\n");
    let root = repo.commit("root");
    let d = with_ctx(&repo, |ctx| {
        commit_file_diff(ctx, &root, "r.txt", None, false).unwrap()
    });
    assert_eq!(added(&d), ["root"]);
    assert!(d.hunks[0].lines.iter().all(|l| l.kind == LineKind::Add));

    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("s.txt", "side\n");
    repo.commit("side");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("m.txt", "main\n");
    repo.commit("main");
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge", "side"]);
    let merge = repo.git(&["rev-parse", "HEAD"]);
    let d = with_ctx(&repo, |ctx| {
        commit_file_diff(ctx, &merge, "s.txt", None, false).unwrap()
    });
    let want = repo.git(&["diff", "HEAD^1", "HEAD", "--", "s.txt"]);
    let expected = ramuri_core::diff::parse_file_diff(want.as_bytes(), false);
    assert_eq!(d, expected);
    assert_eq!(added(&d), ["side"]);
}

#[test]
fn staged_rename_diff_uses_both_paths() {
    let repo = base();
    repo.write("old.txt", "a\nb\nc\nd\ne\nf\n");
    repo.commit("old");
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.write("new.txt", "a\nb\nc\nd\ne\nF\n");
    repo.git(&["add", "new.txt"]);
    let d = with_ctx(&repo, |ctx| {
        file_diff(ctx, "new.txt", Some("old.txt"), DiffSide::Staged, false).unwrap()
    });
    assert_eq!(d.status, 'R');
    assert_eq!(d.old_path.as_deref(), Some("old.txt"));
    assert_eq!(d.new_path.as_deref(), Some("new.txt"));
    assert_eq!(d.hunks.len(), 1);
}

#[test]
fn textconv_honored() {
    let repo = base();
    repo.write(".gitattributes", "*.bin diff=hex\n");
    repo.write("conv.sh", "#!/bin/sh\necho converted-text\n");
    repo.git(&["config", "diff.hex.textconv", "sh ./conv.sh"]);
    repo.write("d.bin", "a\0b\n");
    repo.commit("bin");
    repo.write("d.bin", "a\0c\n");
    let d = diff(&repo, "d.bin", DiffSide::Unstaged, false);
    assert!(!d.binary);
    assert!(d.hunks.is_empty() || added(&d).iter().all(|t| t == "converted-text"));
    repo.write("conv.sh", "#!/bin/sh\ncat \"$1\" | tr '\\0' '_'\n");
    let d = diff(&repo, "d.bin", DiffSide::Unstaged, false);
    assert!(!d.binary);
    assert_eq!(added(&d), ["a_c"]);
}

#[test]
fn glob_char_path_diff() {
    let repo = base();
    repo.write("a*.txt", "star\n");
    repo.write("ab.txt", "ab\n");
    repo.commit("both");
    repo.write("a*.txt", "star2\n");
    repo.write("ab.txt", "ab2\n");
    let d = diff(&repo, "a*.txt", DiffSide::Unstaged, false);
    assert_eq!(added(&d), ["star2"]);
    assert_eq!(d.new_path.as_deref(), Some("a*.txt"));
}

#[test]
fn diff_of_vanished_path_is_empty() {
    let repo = base();
    for side in [DiffSide::Unstaged, DiffSide::Staged, DiffSide::Untracked] {
        let d = diff(&repo, "never-existed.txt", side, false);
        assert!(d.hunks.is_empty(), "{side:?}");
    }
}

#[test]
fn user_diff_config_does_not_change_paths() {
    let repo = base();
    repo.write("img.bin", "a\0b\n");
    repo.commit("bin");
    repo.git(&["config", "diff.mnemonicPrefix", "true"]);
    repo.git(&["config", "diff.noprefix", "true"]);
    repo.write("img.bin", "a\0c\0\n");
    let d = diff(&repo, "img.bin", DiffSide::Unstaged, false);
    assert!(d.binary);
    assert_eq!(d.new_path.as_deref(), Some("img.bin"));
    assert_eq!(d.old_path.as_deref(), Some("img.bin"));
    assert_eq!(d.binary_size, Some(5));
    repo.write("t.txt", "t\n");
    repo.git(&["add", "t.txt"]);
    let d = diff(&repo, "t.txt", DiffSide::Staged, false);
    assert_eq!(d.new_path.as_deref(), Some("t.txt"));
}

#[test]
fn huge_untracked_is_too_large_without_reading() {
    let repo = base();
    let size = 9 * 1024 * 1024;
    let line = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde\n";
    repo.write("huge.log", &line.repeat(size / line.len()));
    let len = std::fs::metadata(repo.path().join("huge.log"))
        .unwrap()
        .len();
    let start = std::time::Instant::now();
    let d = diff(&repo, "huge.log", DiffSide::Untracked, false);
    let took = start.elapsed();
    assert!(d.too_large);
    assert!(d.hunks.is_empty());
    assert_eq!(d.line_count, 0);
    assert_eq!(d.status, 'A');
    assert_eq!(d.new_path.as_deref(), Some("huge.log"));
    assert_eq!(d.binary_size, Some(len));
    assert!(took < std::time::Duration::from_millis(500), "{took:?}");
    // Show diff still reads it in full.
    let f = diff(&repo, "huge.log", DiffSide::Untracked, true);
    assert!(!f.too_large);
    assert_eq!(f.line_count as usize, size / line.len());
}

#[test]
fn conflicted_file_diff_is_marked() {
    let repo = base();
    repo.write("c.txt", "base\n");
    repo.commit("c");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("c.txt", "side\n");
    repo.commit("side");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("c.txt", "main\n");
    repo.commit("main");
    assert!(!repo.git_may_fail(&["merge", "-q", "side"]));
    let d = diff(&repo, "c.txt", DiffSide::Unstaged, false);
    assert_eq!(d.status, 'U');
    assert!(d.hunks.is_empty());
    assert!(!d.too_large);
}

/// `n` lines of 99 chars plus newline each.
fn lines(n: usize) -> String {
    let line = format!("{}\n", "x".repeat(99));
    line.repeat(n)
}

/// `big.txt` committed empty, then ~22 MB of lines in the work tree (over `DIFF_READ_CAP`).
fn huge_repo() -> TestRepo {
    let repo = base();
    repo.write("big.txt", "");
    repo.commit("empty big");
    repo.write("big.txt", &lines(220_000));
    repo
}

#[test]
fn huge_unstaged_diff_is_cut_off() {
    let repo = huge_repo();
    let d = diff(&repo, "big.txt", DiffSide::Unstaged, false);
    assert!(d.too_large);
    assert!(d.hunks.is_empty());
    assert_eq!(d.line_count, 0);
    assert_eq!(d.new_path.as_deref(), Some("big.txt"));
    assert_eq!(d.status, 'M');
}

#[test]
fn huge_diff_in_full_is_read() {
    let repo = huge_repo();
    let d = diff(&repo, "big.txt", DiffSide::Unstaged, true);
    assert!(!d.too_large);
    assert_eq!(d.line_count, 220_000);
}

#[test]
fn over_line_limit_under_cap_unchanged() {
    let repo = base();
    repo.write("mid.txt", "");
    repo.commit("empty mid");
    repo.write("mid.txt", &"y\n".repeat(6_000));
    let d = diff(&repo, "mid.txt", DiffSide::Unstaged, false);
    assert!(d.too_large);
    assert_eq!(d.line_count, 6_000);
}

#[test]
fn huge_commit_diff_is_cut_off() {
    let repo = huge_repo();
    let sha = repo.commit("fill big");
    let d = with_ctx(&repo, |ctx| {
        commit_file_diff(ctx, &sha, "big.txt", None, false).unwrap()
    });
    assert!(d.too_large);
    assert!(d.hunks.is_empty());
    assert_eq!(d.line_count, 0);
    assert_eq!(d.new_path.as_deref(), Some("big.txt"));
}

#[test]
fn long_lines_under_line_limit_unchanged() {
    // 4_000 lines of 1_500 chars (~6 MB): under LARGE_DIFF_LINES, so it must
    // render (lines cut at MAX_LINE_CHARS), not read as too_large.
    let repo = base();
    repo.write("min.js", "");
    repo.commit("empty min");
    repo.write("min.js", &format!("{}\n", "z".repeat(1_500)).repeat(4_000));
    let d = diff(&repo, "min.js", DiffSide::Unstaged, false);
    assert!(!d.too_large);
    assert_eq!(d.line_count, 4_000);
}
