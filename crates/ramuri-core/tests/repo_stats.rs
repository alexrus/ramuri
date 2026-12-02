//! `get_repo_stats` / `read_stats`: counts, size, remotes and the base-tip cache.

mod support;

use std::sync::Arc;
use std::time::Duration;

use ramuri_core::{
    read_stats, Core, CoreEvent, CoreOptions, RepoId, RunError, SnapshotStatus, StatsError, Tuning,
};
use support::sink::RecordingSink;
use support::{with_ctx, TestRepo};

const WAIT: Duration = Duration::from_secs(15);

struct Fixture {
    rt: tokio::runtime::Runtime,
    core: Core,
    id: RepoId,
    sink: Arc<RecordingSink>,
    _data: tempfile::TempDir,
}

impl Fixture {
    fn shutdown(self) {
        self.rt.block_on(self.core.shutdown());
    }

    /// Rescans and waits for the fresh snapshot.
    fn rescan(&self) {
        self.core.rescan_repo(self.id).unwrap();
        let start = self.sink.len();
        self.sink.wait_for_after(
            start,
            |e| {
                matches!(e, CoreEvent::RepoSnapshot(s)
                    if s.repo_id == self.id && s.status == SnapshotStatus::Fresh && !s.scanning)
            },
            WAIT,
        );
    }
}

fn open(repo: &TestRepo) -> Fixture {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let options = CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        ..CoreOptions::default()
    };
    let core = {
        let _guard = rt.enter();
        Core::start_with(data.path().to_path_buf(), sink.clone(), None, options).unwrap()
    };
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
        _data: data,
    }
}

fn main_with(n: usize) -> TestRepo {
    let repo = TestRepo::new();
    for i in 0..n {
        repo.write("a.txt", &format!("{i}\n"));
        repo.commit(&format!("c{i}"));
    }
    repo
}

#[test]
fn no_base_gives_none() {
    let repo = TestRepo::new();
    repo.git(&["checkout", "-q", "-b", "dev"]);
    repo.write("a.txt", "x\n");
    repo.commit("c");
    let s = with_ctx(&repo, |ctx| read_stats(ctx, None, None)).unwrap();
    assert_eq!(s.base_commits, None);
    assert_eq!(s.contributors, None);
    assert!(s.git_size_bytes > 0);
}

#[test]
fn counts_commits_on_base() {
    let repo = main_with(3);
    let s = with_ctx(&repo, |ctx| read_stats(ctx, Some("main"), None)).unwrap();
    assert_eq!(s.base_commits, Some(3));
    assert_eq!(s.contributors, Some(1));
}

fn commit_as(repo: &TestRepo, email: &str, msg: &str) {
    repo.write("a.txt", msg);
    repo.git(&["add", "-A"]);
    repo.git(&[
        "-c",
        "user.name=Ann",
        "-c",
        &format!("user.email={email}"),
        "commit",
        "-q",
        "-m",
        msg,
    ]);
}

#[test]
fn mailmap_merges_aliases() {
    let repo = TestRepo::new();
    commit_as(&repo, "ann@x.io", "one");
    commit_as(&repo, "ANN@Old.io", "two");
    let s = with_ctx(&repo, |ctx| read_stats(ctx, Some("main"), None)).unwrap();
    assert_eq!(s.contributors, Some(2));
    repo.write(".mailmap", "Ann <ann@x.io> <ann@old.io>\n");
    // Authored by the same person, so the helper identity is not a third author.
    repo.git(&["add", "-A"]);
    repo.git(&[
        "-c",
        "user.name=Ann",
        "-c",
        "user.email=ann@x.io",
        "commit",
        "-q",
        "-m",
        "mailmap",
    ]);
    let s = with_ctx(&repo, |ctx| read_stats(ctx, Some("main"), None)).unwrap();
    assert_eq!(s.contributors, Some(1));
}

#[test]
fn linked_worktree_size_from_common_dir() {
    let repo = main_with(2);
    repo.git(&["worktree", "add", "-q", "../bk-stats-wt", "-b", "wt"]);
    let wt_path = repo.path().parent().unwrap().join("bk-stats-wt");
    let env = support::query_env();
    let main_size = with_ctx(&repo, |ctx| read_stats(ctx, None, None))
        .unwrap()
        .git_size_bytes;
    let wt_git_dir = std::path::PathBuf::from(repo.git(&["rev-parse", "--absolute-git-dir"]))
        .join("worktrees")
        .join("bk-stats-wt");
    let ctx = ramuri_core::QueryCtx {
        env: &env,
        root: &wt_path,
        git_dir: &wt_git_dir,
    };
    let wt_size = read_stats(&ctx, None, None).unwrap().git_size_bytes;
    assert!(main_size > 0);
    assert_eq!(wt_size, main_size);
    let _ = std::fs::remove_dir_all(&wt_path);
}

#[test]
fn cached_counts_skip_git() {
    let repo = main_with(3);
    let s = with_ctx(&repo, |ctx| read_stats(ctx, Some("main"), Some((99, 7)))).unwrap();
    assert_eq!(s.base_commits, Some(99));
    assert_eq!(s.contributors, Some(7));
}

#[test]
fn base_tip_change_recounts() {
    let repo = main_with(3);
    let f = open(&repo);
    assert_eq!(
        f.core.get_repo_stats(f.id).unwrap().value.base_commits,
        Some(3)
    );
    repo.write("a.txt", "new\n");
    repo.commit("c3");
    f.rescan();
    assert_eq!(
        f.core.get_repo_stats(f.id).unwrap().value.base_commits,
        Some(4)
    );
    f.shutdown();
}

#[test]
fn remotes_listed_with_push_url_only_when_different() {
    let repo = main_with(1);
    let none = with_ctx(&repo, |ctx| read_stats(ctx, None, None)).unwrap();
    assert!(none.remotes.is_empty());
    repo.git(&["remote", "add", "origin", "git@github.com:o/r.git"]);
    repo.git(&["remote", "add", "upstream", "https://gitlab.com/o/r.git"]);
    repo.git(&["remote", "add", "web", "https://github.com/o/w.git"]);
    repo.git(&[
        "config",
        "remote.upstream.pushurl",
        "git@gitlab.com:me/r.git",
    ]);
    let s = with_ctx(&repo, |ctx| read_stats(ctx, None, None)).unwrap();
    let origin = s.remotes.iter().find(|r| r.name == "origin").unwrap();
    assert_eq!(origin.github_url.as_deref(), Some("https://github.com/o/r"));
    assert_eq!(origin.host.as_deref(), Some("github.com"));
    assert_eq!(origin.fetch_url.as_deref(), Some("git@github.com:o/r.git"));
    assert_eq!(origin.push_url, None);
    let up = s.remotes.iter().find(|r| r.name == "upstream").unwrap();
    assert_eq!(up.github_url, None);
    let web = s.remotes.iter().find(|r| r.name == "web").unwrap();
    assert_eq!(web.github_url.as_deref(), Some("https://github.com/o/w"));
    assert_eq!(up.push_url.as_deref(), Some("git@gitlab.com:me/r.git"));
}

#[test]
fn returns_snapshot_version() {
    let repo = main_with(1);
    let f = open(&repo);
    let before = f.core.get_snapshots()[0].version;
    let got = f.core.get_repo_stats(f.id).unwrap();
    assert!(got.version >= before);
    f.shutdown();
}

#[test]
fn removed_repo_errors() {
    let repo = main_with(1);
    let f = open(&repo);
    f.core.remove_repo(f.id).unwrap();
    assert!(matches!(
        f.core.get_repo_stats(f.id),
        Err(RunError::RepoRemoved)
    ));
    f.shutdown();
}

#[test]
fn stats_git_failure_is_git_failed() {
    let repo = main_with(1);
    // `dev` has its own commit so its tip object can be removed without
    // touching `main`; the snapshot still names `dev` as the base.
    repo.git(&["checkout", "-q", "-b", "dev"]);
    repo.write("b.txt", "x\n");
    repo.commit("dev only");
    repo.git(&["checkout", "-q", "main"]);
    let f = open(&repo);
    f.core
        .update_repo_state(f.id, serde_json::json!({ "baseOverride": "dev" }))
        .unwrap();
    f.rescan();
    let tip = repo.git(&["rev-parse", "dev"]);
    let git_dir = std::path::PathBuf::from(repo.git(&["rev-parse", "--absolute-git-dir"]));
    let obj = git_dir.join("objects").join(&tip[..2]).join(&tip[2..]);
    let mut perms = std::fs::metadata(&obj).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&obj, perms).unwrap();
    std::fs::remove_file(&obj).unwrap();
    // Direct read: a non-zero git exit is `StatsError::Git`, not `Spawn`.
    let direct = with_ctx(&repo, |ctx| read_stats(ctx, Some("dev"), None));
    assert!(matches!(direct, Err(StatsError::Git(_))), "{direct:?}");
    let got = f.core.get_repo_stats(f.id);
    assert!(matches!(got, Err(RunError::GitFailed(_))), "{got:?}");
    f.shutdown();
}
