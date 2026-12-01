//! Branch-view writes: stage, unstage, discard (to a test Trash) and commit,
//! run through `Core` and the repo's write queue.

mod support;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ramuri_core::branch_view::writes::DiscardSide;
use ramuri_core::runtime::TrashFn;
use ramuri_core::{
    Core, CoreEvent, CoreOptions, GitOutput, JobPhase, RepoId, RunError, SnapshotStatus, Tuning,
};
use support::sink::RecordingSink;
use support::TestRepo;

const WAIT: Duration = Duration::from_secs(15);
/// Window after a write in which every scan it causes must have started.
const AFTER_WRITE: Duration = Duration::from_millis(1500);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

/// A recording Trash: moves each file into its own temp dir (never deletes).
struct TestTrash {
    dir: tempfile::TempDir,
    calls: Arc<Mutex<Vec<PathBuf>>>,
}

impl TestTrash {
    fn new() -> TestTrash {
        TestTrash {
            dir: tempfile::tempdir().unwrap(),
            calls: Arc::default(),
        }
    }

    fn func(&self) -> TrashFn {
        let dir = self.dir.path().to_path_buf();
        let calls = self.calls.clone();
        Arc::new(move |path: &Path| -> io::Result<()> {
            calls.lock().unwrap().push(path.to_path_buf());
            fs::rename(path, dir.join(path.file_name().unwrap()))
        })
    }

    fn holds(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.path().join(name)).ok()
    }
}

struct Fixture {
    rt: tokio::runtime::Runtime,
    core: Core,
    id: RepoId,
    sink: Arc<RecordingSink>,
    trash: TestTrash,
    _data: tempfile::TempDir,
}

impl Fixture {
    fn shutdown(self) {
        self.rt.block_on(self.core.shutdown());
    }
}

/// Starts a `Core` (recording Trash) with `repo` added and its first scan done.
fn open(repo: &TestRepo) -> Fixture {
    let rt = runtime();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let trash = TestTrash::new();
    let options = CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        trash: trash.func(),
        ..CoreOptions::default()
    };
    let core = {
        let _guard = rt.enter();
        Core::start_with(data.path().to_path_buf(), sink.clone(), None, options).unwrap()
    };
    // No unrequested fetch job racing this file's job and lastFetch assertions
    // (auto-fetch has its own tests).
    core.update_settings(serde_json::json!({ "autoFetchIntervalMin": 0 }))
        .unwrap();
    let result = core.add_repos(&[repo.path().to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    let id = result.added[0].id;
    sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );
    Fixture {
        rt,
        core,
        id,
        sink,
        trash,
        _data: data,
    }
}

/// A fresh repo whose hooks come only from `.git/hooks` (no global hooksPath).
fn new_repo() -> TestRepo {
    let repo = TestRepo::new();
    repo.git(&["config", "core.hooksPath", ".git/hooks"]);
    repo
}

/// `a.txt` committed as `1`, staged as `1 2`, work tree `1 2 3`.
fn partially_staged() -> TestRepo {
    let repo = new_repo();
    repo.write("a.txt", "1\n");
    repo.commit("initial");
    repo.write("a.txt", "1\n2\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "1\n2\n3\n");
    repo
}

fn ok(out: &GitOutput) {
    assert_eq!(
        out.exit_code,
        Some(0),
        "git failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn read(repo: &TestRepo, rel: &str) -> String {
    fs::read_to_string(repo.path().join(rel)).unwrap()
}

/// Paths in the index (`ls-files -z`).
fn index_paths(repo: &TestRepo) -> Vec<String> {
    repo.git(&["ls-files", "-z"])
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

fn paths(p: &[&str]) -> Vec<String> {
    p.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn stage_whole_partially_staged_file() {
    let repo = partially_staged();
    let f = open(&repo);
    ok(&f.core.stage(f.id, paths(&["a.txt"])).unwrap());
    assert_eq!(repo.git(&["diff", "--name-only", "--", "a.txt"]), "");
    assert_eq!(repo.git(&["show", ":a.txt"]), "1\n2\n3");
    f.shutdown();
}

#[test]
fn unstage_whole_file() {
    let repo = partially_staged();
    let f = open(&repo);
    ok(&f.core.unstage(f.id, paths(&["a.txt"])).unwrap());
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(read(&repo, "a.txt"), "1\n2\n3\n");
    f.shutdown();
}

#[test]
fn unstage_on_unborn_uses_rm_cached() {
    let repo = new_repo();
    repo.write("f.txt", "new\n");
    repo.git(&["add", "f.txt"]);
    let f = open(&repo);
    ok(&f.core.unstage(f.id, paths(&["f.txt"])).unwrap());
    assert_eq!(repo.git(&["status", "--porcelain"]), "?? f.txt");
    assert_eq!(read(&repo, "f.txt"), "new\n");
    f.shutdown();
}

#[test]
fn unstage_rename_restores_both_paths() {
    let repo = new_repo();
    repo.write("a.txt", "a\nb\nc\n");
    repo.commit("initial");
    repo.git(&["mv", "a.txt", "b.txt"]);
    let f = open(&repo);
    ok(&f.core.unstage(f.id, paths(&["b.txt", "a.txt"])).unwrap());
    assert_eq!(index_paths(&repo), vec!["a.txt"]);
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "");
    let status = repo.git(&["status", "--porcelain"]);
    assert!(status.contains("?? b.txt"), "{status}");
    assert_eq!(read(&repo, "b.txt"), "a\nb\nc\n");
    f.shutdown();
}

#[test]
fn stage_all_5000_paths_via_stdin() {
    let repo = new_repo();
    repo.write("seed.txt", "s\n");
    repo.commit("initial");
    let all: Vec<String> = (0..5000).map(|i| format!("d{}/f{i}.txt", i % 50)).collect();
    for p in &all {
        repo.write(p, "x\n");
    }
    let f = open(&repo);
    let start = f.sink.len();
    ok(&f.core.stage(f.id, all.clone()).unwrap());
    let staged = repo.git(&["diff", "--cached", "--name-only", "-z"]);
    assert_eq!(staged.split('\0').filter(|p| !p.is_empty()).count(), 5000);
    let started = f.sink.events()[start..]
        .iter()
        .filter(|e| matches!(e, CoreEvent::GitJob(j) if j.phase == JobPhase::Started))
        .count();
    assert_eq!(started, 1, "expected one job");
    f.shutdown();
}

#[test]
fn dash_and_unicode_paths_stage() {
    let repo = new_repo();
    repo.write("-rf", "dash\n");
    repo.write("dir ă/f 1.txt", "u\n");
    let f = open(&repo);
    ok(&f
        .core
        .stage(f.id, paths(&["-rf", "dir ă/f 1.txt"]))
        .unwrap());
    let mut got = index_paths(&repo);
    got.sort();
    assert_eq!(got, vec!["-rf", "dir ă/f 1.txt"]);
    f.shutdown();
}

#[test]
fn glob_char_path_stages_only_itself() {
    let repo = new_repo();
    repo.write("a*.txt", "star\n");
    repo.write("ab.txt", "ab\n");
    let f = open(&repo);
    ok(&f.core.stage(f.id, paths(&["a*.txt"])).unwrap());
    assert_eq!(index_paths(&repo), vec!["a*.txt"]);
    assert!(repo.git(&["status", "--porcelain"]).contains("?? ab.txt"));
    f.shutdown();
}

#[test]
fn discard_changes_keeps_staged_part() {
    let repo = partially_staged();
    let f = open(&repo);
    ok(&f
        .core
        .discard(f.id, "a.txt".into(), None, DiscardSide::Changes)
        .unwrap());
    assert_eq!(read(&repo, "a.txt"), "1\n2\n");
    assert_eq!(repo.git(&["show", ":a.txt"]), "1\n2");
    assert!(f.trash.calls.lock().unwrap().is_empty());
    f.shutdown();
}

#[test]
fn discard_untracked_goes_to_trash() {
    let repo = new_repo();
    repo.write("seed.txt", "s\n");
    repo.commit("initial");
    repo.write("u.txt", "keep me\n");
    let f = open(&repo);
    // Let the watcher's startup events settle before counting scans.
    std::thread::sleep(Duration::from_millis(500));
    let start = f.sink.len();
    let out = f
        .core
        .discard(f.id, "u.txt".into(), None, DiscardSide::Changes)
        .unwrap();
    ok(&out);
    assert!(!repo.path().join("u.txt").exists());
    assert_eq!(f.trash.holds("u.txt").as_deref(), Some("keep me\n"));
    assert_eq!(
        *f.trash.calls.lock().unwrap(),
        vec![repo.path().join("u.txt")]
    );
    std::thread::sleep(AFTER_WRITE);
    let scans = f.sink.events()[start..]
        .iter()
        .filter(|e| matches!(e, CoreEvent::RepoSnapshot(s) if s.repo_id == f.id && s.scanning))
        .count();
    assert_eq!(scans, 1, "expected exactly one post-write scan");
    f.shutdown();
}

#[test]
fn discard_staged_drops_whole_file() {
    let repo = partially_staged();
    let f = open(&repo);
    ok(&f
        .core
        .discard(f.id, "a.txt".into(), None, DiscardSide::Staged)
        .unwrap());
    assert_eq!(read(&repo, "a.txt"), "1\n");
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    f.shutdown();
}

#[test]
fn discard_staged_index_only_file_trashed() {
    let repo = new_repo();
    repo.write("seed.txt", "s\n");
    repo.commit("initial");
    repo.write("n.txt", "new\n");
    repo.git(&["add", "n.txt"]);
    let f = open(&repo);
    ok(&f
        .core
        .discard(f.id, "n.txt".into(), None, DiscardSide::Staged)
        .unwrap());
    assert_eq!(index_paths(&repo), vec!["seed.txt"]);
    assert!(!repo.path().join("n.txt").exists());
    assert_eq!(f.trash.holds("n.txt").as_deref(), Some("new\n"));
    f.shutdown();
}

#[test]
fn discard_staged_rename_restores_orig() {
    let repo = new_repo();
    repo.write("a.txt", "a\nb\nc\n");
    repo.commit("initial");
    repo.git(&["mv", "a.txt", "b.txt"]);
    let f = open(&repo);
    ok(&f
        .core
        .discard(
            f.id,
            "b.txt".into(),
            Some("a.txt".into()),
            DiscardSide::Staged,
        )
        .unwrap());
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert_eq!(read(&repo, "a.txt"), "a\nb\nc\n");
    assert_eq!(f.trash.holds("b.txt").as_deref(), Some("a\nb\nc\n"));
    f.shutdown();
}

#[test]
fn discard_staged_rename_is_one_write() {
    let repo = new_repo();
    repo.write("a.txt", "a\nb\nc\n");
    repo.commit("initial");
    repo.git(&["mv", "a.txt", "b.txt"]);
    let f = open(&repo);
    let start = f.sink.len();
    ok(&f
        .core
        .discard(
            f.id,
            "b.txt".into(),
            Some("a.txt".into()),
            DiscardSide::Staged,
        )
        .unwrap());
    let started = f.sink.events()[start..]
        .iter()
        .filter(|e| matches!(e, CoreEvent::GitJob(j) if j.phase == JobPhase::Started))
        .count();
    assert_eq!(started, 0, "discard must be one local write");
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert_eq!(read(&repo, "a.txt"), "a\nb\nc\n");
    assert_eq!(f.trash.holds("b.txt").as_deref(), Some("a\nb\nc\n"));
    f.shutdown();
}

#[test]
fn discard_conflicted_refused() {
    let repo = new_repo();
    repo.write("conf.txt", "base\n");
    repo.commit("initial");
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("conf.txt", "other\n");
    repo.commit("other change");
    repo.git(&["switch", "-q", "main"]);
    repo.write("conf.txt", "main\n");
    repo.commit("main change");
    assert!(
        !repo.git_may_fail(&["merge", "other"]),
        "merge must conflict"
    );
    let before = read(&repo, "conf.txt");
    let f = open(&repo);
    for side in [DiscardSide::Changes, DiscardSide::Staged] {
        let got = f.core.discard(f.id, "conf.txt".into(), None, side);
        assert!(matches!(got, Err(RunError::Refused(_))), "{got:?}");
    }
    assert_eq!(read(&repo, "conf.txt"), before);
    assert!(f.trash.calls.lock().unwrap().is_empty());
    f.shutdown();
}

#[test]
fn commit_contains_only_staged_part() {
    let repo = partially_staged();
    let f = open(&repo);
    ok(&f.core.commit(f.id, "add two".into(), false).unwrap());
    assert_eq!(repo.git(&["show", "HEAD:a.txt"]), "1\n2");
    assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "add two");
    assert_eq!(read(&repo, "a.txt"), "1\n2\n3\n");
    f.shutdown();
}

#[test]
fn amend_with_nothing_staged_rewords() {
    let repo = new_repo();
    repo.write("a.txt", "1\n");
    repo.commit("old message");
    let tree = repo.git(&["rev-parse", "HEAD^{tree}"]);
    let f = open(&repo);
    ok(&f.core.commit(f.id, "new message".into(), true).unwrap());
    assert_eq!(repo.git(&["log", "-1", "--format=%B"]), "new message");
    assert_eq!(repo.git(&["rev-parse", "HEAD^{tree}"]), tree);
    assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), "1");
    f.shutdown();
}

#[test]
fn failing_hook_returns_stderr() {
    let repo = partially_staged();
    let head = repo.git(&["rev-parse", "HEAD"]);
    let hook = repo.path().join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho nope\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let f = open(&repo);
    let out = f.core.commit(f.id, "blocked".into(), false).unwrap();
    assert_eq!(out.exit_code, Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("nope"), "{stderr}");
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), head);
    f.shutdown();
}

#[test]
fn multiline_message_via_stdin() {
    let repo = partially_staged();
    let f = open(&repo);
    let msg = "Subject line\n\nBody line one.\nBody line two.\n";
    ok(&f.core.commit(f.id, msg.into(), false).unwrap());
    assert_eq!(repo.git(&["log", "-1", "--format=%B"]), msg.trim_end());
    assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "Subject line");
    f.shutdown();
}

#[test]
fn writes_on_unknown_repo_fail_removed() {
    let repo = new_repo();
    let f = open(&repo);
    let id = RepoId(999);
    assert!(matches!(
        f.core.stage(id, paths(&["a"])),
        Err(RunError::RepoRemoved)
    ));
    assert!(matches!(
        f.core.unstage(id, paths(&["a"])),
        Err(RunError::RepoRemoved)
    ));
    assert!(matches!(
        f.core.discard(id, "a".into(), None, DiscardSide::Changes),
        Err(RunError::RepoRemoved)
    ));
    assert!(matches!(
        f.core.commit(id, "m".into(), false),
        Err(RunError::RepoRemoved)
    ));
    f.shutdown();
}

#[test]
fn git_output_serializes_camel_case_strings() {
    let out = GitOutput {
        exit_code: Some(1),
        stdout: b"out\n".to_vec(),
        stderr: vec![b'e', 0xff],
        cancelled: false,
        timed_out: true,
    };
    let json = serde_json::to_value(&out).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "exitCode": 1,
            "stdout": "out\n",
            "stderr": "e\u{fffd}",
            "cancelled": false,
            "timedOut": true,
        })
    );
    let refused = RunError::Refused("Conflicted files can't be discarded".into());
    assert_eq!(refused.to_string(), "Conflicted files can't be discarded");
}

#[test]
fn discard_trash_metadata_error_is_reported() {
    let repo = new_repo();
    repo.write("seed.txt", "s\n");
    repo.commit("initial");
    repo.write("d/x.txt", "new\n");
    repo.git(&["add", "d/x.txt"]);
    // `d` becomes a regular file: reading `d/x.txt` fails with ENOTDIR, not NotFound.
    fs::remove_dir_all(repo.path().join("d")).unwrap();
    repo.write("d", "file\n");
    let f = open(&repo);
    let got = f
        .core
        .discard(f.id, "d/x.txt".into(), None, DiscardSide::Staged);
    assert!(matches!(got, Err(RunError::Local(_))), "{got:?}");
    assert!(f.trash.calls.lock().unwrap().is_empty());
    assert_eq!(read(&repo, "d"), "file\n");
    f.shutdown();
}

#[test]
fn rename_then_edit_stage_new_path_only() {
    let repo = new_repo();
    repo.write("old.txt", "a\nb\nc\nd\ne\n");
    repo.commit("initial");
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.write("new.txt", "a\nb\nc\nd\nE\n");
    let f = open(&repo);
    ok(&f.core.stage(f.id, paths(&["new.txt"])).unwrap());
    assert_eq!(index_paths(&repo), vec!["new.txt"]);
    assert_eq!(repo.git(&["diff", "--name-only"]), "");
    assert_eq!(repo.git(&["show", ":new.txt"]), "a\nb\nc\nd\nE");
    f.shutdown();
}
