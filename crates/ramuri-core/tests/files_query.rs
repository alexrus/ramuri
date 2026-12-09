mod support;

use ramuri_core::{file_view, list_files, FileContent, GutterMark, MarkKind};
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

fn view(repo: &TestRepo, path: &str) -> std::io::Result<ramuri_core::FileView> {
    with_ctx(repo, |ctx| file_view(ctx, path))
}

fn mark(kind: MarkKind, start: u32, count: u32) -> GutterMark {
    GutterMark { kind, start, count }
}

fn seeded() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n2\n3\n4\n");
    repo.commit("seed");
    repo
}

#[test]
fn file_view_text_marks_and_last_commit() {
    let repo = seeded();
    repo.write("a.txt", "1\nX\n3\n4\nnew\n");
    let v = view(&repo, "a.txt").unwrap();
    assert_eq!(
        v.content,
        FileContent::Text {
            text: "1\nX\n3\n4\nnew\n".into()
        }
    );
    assert!(v.stamp.is_some());
    assert_eq!(
        v.marks,
        vec![mark(MarkKind::Modified, 2, 1), mark(MarkKind::Added, 5, 1)]
    );
    assert_eq!(v.last_commit.unwrap().subject, "seed");
}

#[test]
fn file_view_deleted_line_mark() {
    let repo = seeded();
    repo.write("a.txt", "1\n2\n4\n");
    assert_eq!(
        view(&repo, "a.txt").unwrap().marks,
        vec![mark(MarkKind::Deleted, 2, 0)]
    );
}

#[test]
fn file_view_staged_change_marked_against_head() {
    let repo = seeded();
    repo.write("a.txt", "1\nX\n3\n4\n");
    repo.git(&["add", "a.txt"]);
    assert_eq!(
        view(&repo, "a.txt").unwrap().marks,
        vec![mark(MarkKind::Modified, 2, 1)]
    );
}

#[test]
fn file_view_untracked_has_no_marks_and_no_commit() {
    let repo = seeded();
    repo.write("n.txt", "x\n");
    let v = view(&repo, "n.txt").unwrap();
    assert!(v.marks.is_empty() && v.last_commit.is_none());
}

#[test]
fn file_view_binary_too_large_not_utf8() {
    let repo = seeded();
    std::fs::write(repo.path().join("b"), b"a\0b").unwrap();
    assert_eq!(
        view(&repo, "b").unwrap().content,
        FileContent::Binary { size: 3 }
    );
    std::fs::write(repo.path().join("b"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
    assert_eq!(
        view(&repo, "b").unwrap().content,
        FileContent::TooLarge {
            size: 1024 * 1024 + 1
        }
    );
    std::fs::write(repo.path().join("b"), [0xff, 0xfe, b'a']).unwrap();
    assert_eq!(
        view(&repo, "b").unwrap().content,
        FileContent::NotUtf8 { size: 3 }
    );
}

#[test]
fn file_view_missing_when_deleted_on_disk() {
    let repo = seeded();
    std::fs::remove_file(repo.path().join("a.txt")).unwrap();
    let v = view(&repo, "a.txt").unwrap();
    assert_eq!(v.content, FileContent::Missing);
    assert!(v.stamp.is_none() && v.last_commit.is_some());
}

#[test]
fn file_view_unborn_head() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let v = view(&repo, "a.txt").unwrap();
    assert_eq!(v.content, FileContent::Text { text: "a\n".into() });
    assert!(v.marks.is_empty() && v.last_commit.is_none());
}

#[test]
fn file_view_refuses_escape() {
    let repo = seeded();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("x"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path().join("x"), repo.path().join("link")).unwrap();
    for p in ["../x", "/etc/passwd", "link"] {
        let e = view(&repo, p).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{p}");
    }
}

#[test]
fn file_view_missing_when_whole_dir_removed() {
    let repo = TestRepo::new();
    repo.write("src/dir/a.txt", "a\n");
    repo.commit("seed");
    std::fs::remove_dir_all(repo.path().join("src/dir")).unwrap();
    let v = view(&repo, "src/dir/a.txt").unwrap();
    assert_eq!(v.content, FileContent::Missing);
    assert!(v.stamp.is_none() && v.last_commit.is_some());
}
