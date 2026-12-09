mod support;

use ramuri_core::{
    file_view, last_commit_for_path, list_files, write_file, FileContent, GutterMark, MarkKind,
    WriteOutcome,
};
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

fn last(repo: &TestRepo, path: &str) -> std::io::Result<Option<ramuri_core::LastCommit>> {
    with_ctx(repo, |ctx| last_commit_for_path(ctx, path))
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
fn file_view_text_and_marks() {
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
}

#[test]
fn last_commit_for_path_tracked_untracked_deleted_unborn() {
    let repo = seeded();
    let c = last(&repo, "a.txt").unwrap().unwrap();
    assert_eq!(c.subject, "seed");
    assert!(!c.sha.is_empty() && !c.author.is_empty() && !c.time.is_empty());
    repo.write("n.txt", "x\n");
    assert!(last(&repo, "n.txt").unwrap().is_none());
    std::fs::remove_file(repo.path().join("a.txt")).unwrap();
    assert_eq!(last(&repo, "a.txt").unwrap().unwrap().subject, "seed");
    let unborn = TestRepo::new();
    unborn.write("a.txt", "a\n");
    assert!(last(&unborn, "a.txt").unwrap().is_none());
}

#[test]
fn last_commit_for_path_refuses_escape() {
    let repo = seeded();
    for p in ["../x", "/etc/passwd"] {
        let e = last(&repo, p).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{p}");
    }
}

#[test]
fn git_dir_is_refused() {
    let repo = seeded();
    for p in [".git/config", ".git", "./.git/HEAD", ".GIT/config"] {
        let kind = |r: std::io::Result<()>| r.unwrap_err().kind();
        let denied = std::io::ErrorKind::PermissionDenied;
        assert_eq!(kind(view(&repo, p).map(drop)), denied, "view {p}");
        assert_eq!(
            kind(write(&repo, p, "x", "0:0").map(drop)),
            denied,
            "write {p}"
        );
        assert_eq!(kind(last(&repo, p).map(drop)), denied, "last {p}");
    }
    // only the first component: a nested `.git` name is an ordinary path
    assert!(view(&repo, "sub/.git").is_ok());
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
fn file_view_untracked_has_no_marks() {
    let repo = seeded();
    repo.write("n.txt", "x\n");
    let v = view(&repo, "n.txt").unwrap();
    assert!(v.marks.is_empty());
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
    assert!(v.stamp.is_none());
}

#[test]
fn file_view_unborn_head() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let v = view(&repo, "a.txt").unwrap();
    assert_eq!(v.content, FileContent::Text { text: "a\n".into() });
    assert!(v.marks.is_empty());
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
    assert!(v.stamp.is_none());
}

fn write(repo: &TestRepo, path: &str, text: &str, stamp: &str) -> std::io::Result<WriteOutcome> {
    with_ctx(repo, |ctx| write_file(ctx, path, text, stamp))
}

#[test]
fn write_file_saves_when_stamp_matches() {
    let repo = seeded();
    let stamp = view(&repo, "a.txt").unwrap().stamp.unwrap();
    let out = write(&repo, "a.txt", "new\n", &stamp).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "new\n"
    );
    let now = view(&repo, "a.txt").unwrap().stamp.unwrap();
    assert_eq!(out, WriteOutcome::Saved { stamp: now });
}

#[test]
fn write_file_conflict_when_disk_changed() {
    let repo = seeded();
    let stamp = view(&repo, "a.txt").unwrap().stamp.unwrap();
    std::fs::write(repo.path().join("a.txt"), "other\n").unwrap();
    let current = view(&repo, "a.txt").unwrap().stamp;
    let out = write(&repo, "a.txt", "mine\n", &stamp).unwrap();
    assert_eq!(out, WriteOutcome::Conflict { stamp: current });
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "other\n"
    );
}

#[test]
fn write_file_conflict_when_missing() {
    let repo = seeded();
    let stamp = view(&repo, "a.txt").unwrap().stamp.unwrap();
    std::fs::remove_file(repo.path().join("a.txt")).unwrap();
    let out = write(&repo, "a.txt", "x\n", &stamp).unwrap();
    assert_eq!(out, WriteOutcome::Conflict { stamp: None });
    assert!(!repo.path().join("a.txt").exists());
}

#[test]
fn write_file_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let repo = seeded();
    let p = repo.path().join("a.txt");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    let stamp = view(&repo, "a.txt").unwrap().stamp.unwrap();
    write(&repo, "a.txt", "n\n", &stamp).unwrap();
    assert_eq!(
        std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn write_file_refuses_escape() {
    let repo = seeded();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("x"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path().join("x"), repo.path().join("link")).unwrap();
    for p in ["../x", "link"] {
        let e = write(&repo, p, "bad", "0:0").unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{p}");
    }
    assert_eq!(
        std::fs::read_to_string(outside.path().join("x")).unwrap(),
        "x"
    );
}

#[test]
fn write_file_dangling_symlink_conflicts_and_creates_nothing() {
    let repo = seeded();
    std::os::unix::fs::symlink("nowhere", repo.path().join("dangling")).unwrap();
    let out = write(&repo, "dangling", "x\n", "0:0").unwrap();
    assert_eq!(out, WriteOutcome::Conflict { stamp: None });
    assert!(!repo.path().join("nowhere").exists());
}

#[test]
fn write_file_refuses_directory() {
    let repo = TestRepo::new();
    repo.write("d/a.txt", "a\n");
    assert!(write(&repo, "d", "x", "0:0").is_err());
}
