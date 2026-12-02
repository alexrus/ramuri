#![allow(dead_code)]
//! Shared helpers for integration tests: real temp repos built with the git CLI.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

pub mod agents;
pub mod containers;
pub mod fake_cli;
pub mod fake_github;
pub mod sink;
pub mod terminals;
pub mod trash;

pub struct TestRepo {
    dir: TempDir,
    root: PathBuf,
}

impl TestRepo {
    /// Fresh repo on branch `main` with a local identity configured.
    pub fn new() -> TestRepo {
        let dir = tempfile::tempdir().expect("create temp dir");
        // Canonicalize: on macOS the temp dir lives behind the /var -> /private/var symlink.
        let root = dir.path().canonicalize().expect("canonicalize temp dir");
        let repo = TestRepo { dir, root };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.configure_identity();
        repo
    }

    /// Clone of `origin` into a new temp dir; `origin` becomes the `origin` remote.
    pub fn clone_of(origin: &TestRepo) -> TestRepo {
        let dir = tempfile::tempdir().expect("create temp dir");
        let root = dir.path().canonicalize().expect("canonicalize temp dir");
        run_git(&root, &["clone", "-q", path_str(origin.path()), "."]);
        let repo = TestRepo { dir, root };
        repo.configure_identity();
        repo
    }

    /// Fresh bare repo with default branch `main`.
    pub fn bare() -> TestRepo {
        let dir = tempfile::tempdir().expect("create temp dir");
        let root = dir.path().canonicalize().expect("canonicalize temp dir");
        let repo = TestRepo { dir, root };
        repo.git(&["init", "-q", "--bare", "-b", "main"]);
        repo
    }

    /// `(origin, clone)`: a bare origin and a clone with one commit on `main`
    /// pushed and tracking `origin/main`.
    pub fn with_bare_origin() -> (TestRepo, TestRepo) {
        let origin = TestRepo::bare();
        let clone = TestRepo::clone_of(&origin);
        clone.git(&["checkout", "-q", "-B", "main"]);
        clone.write("a.txt", "a\n");
        clone.commit("initial");
        clone.git(&["push", "-q", "-u", "origin", "main"]);
        (origin, clone)
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    /// Run git in the repo; panics on failure. Returns trimmed stdout.
    pub fn git(&self, args: &[&str]) -> String {
        run_git(&self.root, args)
    }

    /// Run git in the repo, tolerating failure (e.g. a conflicting merge). Returns success.
    pub fn git_may_fail(&self, args: &[&str]) -> bool {
        git_cmd(&self.root, args)
            .output()
            .unwrap_or_else(|e| panic!("spawn git {args:?}: {e}"))
            .status
            .success()
    }

    /// Write `contents` to `rel` (relative to the repo root), creating parent dirs.
    pub fn write(&self, rel: &str, contents: &str) {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(&path, contents).expect("write file");
    }

    /// Stage everything and commit; returns the new commit SHA.
    pub fn commit(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", msg]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Like [`Self::commit`], with author and committer dates (and so the
    /// reflog entry) set to `date` (any format git accepts, e.g. RFC 2822).
    pub fn commit_at(&self, msg: &str, date: &str) -> String {
        self.git(&["add", "-A"]);
        let out = git_cmd(&self.root, &["commit", "-q", "--allow-empty", "-m", msg])
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .expect("spawn git commit");
        assert!(
            out.status.success(),
            "git commit failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        self.git(&["rev-parse", "HEAD"])
    }

    fn configure_identity(&self) {
        self.git(&["config", "user.name", "Ramuri Test"]);
        self.git(&["config", "user.email", "test@ramuri.invalid"]);
        self.git(&["config", "commit.gpgsign", "false"]);
    }

    /// Keeps the temp dir alive; exposed for tests that need the raw handle.
    pub fn temp_dir(&self) -> &TempDir {
        &self.dir
    }
}

fn path_str(p: &Path) -> &str {
    p.to_str().expect("utf-8 temp path")
}

fn git_cmd(cwd: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .args(args)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        // Hermetic: ignore the user's global and system config (signing, hooks, aliases...).
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    cmd
}

fn run_git(cwd: &Path, args: &[&str]) -> String {
    let out = git_cmd(cwd, args)
        .output()
        .unwrap_or_else(|e| panic!("spawn git {args:?}: {e}"));
    if !out.status.success() {
        panic!(
            "git {args:?} failed in {}: {}\n{}",
            cwd.display(),
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The login env, resolved once per call (needs `git` on PATH).
pub fn query_env() -> ramuri_core::ProcEnv {
    ramuri_core::resolve_login_env().unwrap()
}

/// Runs `f` with a [`ramuri_core::QueryCtx`] for `repo`.
pub fn with_ctx<T>(repo: &TestRepo, f: impl FnOnce(&ramuri_core::QueryCtx) -> T) -> T {
    let env = query_env();
    let git_dir = PathBuf::from(repo.git(&["rev-parse", "--absolute-git-dir"]));
    let ctx = ramuri_core::QueryCtx {
        env: &env,
        root: repo.path(),
        git_dir: &git_dir,
    };
    f(&ctx)
}
