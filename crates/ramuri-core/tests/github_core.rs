//! `GitHubService` wired into `Core`: a real repo whose `origin` reads as
//! `https://github.com/o/n.git` (git itself is redirected to a bare repo via
//! `url.<bare>.insteadOf`), `FakeGitHub` as the API and a fake `gh`.

mod support;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use ramuri_core::github::service::GitHubConfig;
use ramuri_core::runtime::clock::FakeClock;
use ramuri_core::{
    Core, CoreEvent, CoreOptions, GitHubAuth, GitHubError, ProcEnv, RepoGitHubState, RepoId,
};
use serde_json::{json, Value};
use support::fake_cli::fake_cli_streaming;
use support::fake_github::{rate, FakeGitHub};
use support::sink::RecordingSink;
use support::{query_env, TestRepo};
use tempfile::TempDir;
use time::OffsetDateTime;
use tokio::runtime::Runtime;
use wiremock::ResponseTemplate;

const WAIT: StdDuration = StdDuration::from_secs(15);

const Q_VIEWER: &str = "query { viewer";
const Q_META: &str = "parent {";
const Q_BRANCHES: &str = "pullRequests(headRefName";
const Q_CHECKS: &str = "object(oid:";
const Q_OPEN: &str = "search(";

const ORIGIN_URL: &str = "https://github.com/o/n.git";

fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn ok(data: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "data": data }))
}

/// One open PR for `feat` with passing checks.
fn branches_reply() -> ResponseTemplate {
    let node = json!({
        "number": 7, "url": "https://github.com/o/n/pull/7", "title": "t", "state": "OPEN",
        "isDraft": false, "createdAt": "2026-11-19T10:00:00Z", "baseRefName": "main",
        "headRefOid": "a".repeat(40), "headRepository": {"owner": {"login": "o"}, "name": "n"},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "SUCCESS"}}}]}
    });
    ok(json!({"o": {"b0": {"nodes": [node]}}, "rateLimit": rate(4990, 5000)}))
}

fn mount_replies(gh: &FakeGitHub) {
    gh.respond(
        Q_VIEWER,
        ok(json!({"viewer": {"login": "octo"}, "rateLimit": rate(4990, 5000)})),
    );
    gh.respond(
        Q_META,
        ok(json!({"repository": {"owner": {"login": "o"}, "name": "n",
            "defaultBranchRef": {"name": "main"}, "parent": null},
            "rateLimit": rate(4990, 5000)})),
    );
    gh.respond(Q_BRANCHES, branches_reply());
    gh.respond(
        Q_CHECKS,
        ok(json!({"o": {}, "rateLimit": rate(4990, 5000)})),
    );
    gh.respond(
        Q_OPEN,
        ok(json!({"viewer": {"login": "octo"},
            "r": {"pullRequests": {"totalCount": 0, "nodes": []}},
            "rr": {"nodes": []}, "rateLimit": rate(4990, 5000)})),
    );
}

/// `gh` prints a token and appends a line to `<dir>/calls` per call.
fn write_gh(dir: &Path) {
    let d = dir.to_str().unwrap();
    fake_cli_streaming(
        dir,
        "gh",
        &format!("echo x >> '{d}/calls'\nprintf 'tok\\n'"),
    );
}

/// `(origin, clone)`: `feat` pushed and tracking `origin/feat`, then
/// `origin`'s URL rewritten to GitHub while git keeps using the bare repo.
fn github_repo() -> (TestRepo, TestRepo) {
    let (origin, local) = TestRepo::with_bare_origin();
    local.git(&["checkout", "-q", "-b", "feat"]);
    local.write("f.txt", "f\n");
    local.commit("feat");
    local.git(&["push", "-q", "-u", "origin", "feat"]);
    local.git(&["checkout", "-q", "main"]);
    local.git(&["remote", "set-url", "origin", ORIGIN_URL]);
    let key = format!("url.{}.insteadOf", origin.path().to_str().unwrap());
    local.git(&["config", &key, ORIGIN_URL]);
    (origin, local)
}

struct Rig {
    rt: Runtime,
    gh: FakeGitHub,
    tmp: TempDir,
    sink: Arc<RecordingSink>,
    core: Option<Core>,
    repo: (TestRepo, TestRepo),
    local: PathBuf,
}

impl Rig {
    fn new(github: bool) -> Rig {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let gh = rt.block_on(FakeGitHub::start());
        mount_replies(&gh);
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        let data = tmp.path().join("data");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&data).unwrap();
        write_gh(&bin);
        let mut path = OsString::from(bin.as_os_str());
        path.push(":/usr/bin:/bin");
        let env = ProcEnv {
            path,
            shell: "/bin/sh".into(),
            git: query_env().git,
        };
        let repo = github_repo();
        let local = repo.1.path().to_path_buf();
        let sink = Arc::new(RecordingSink::new());
        let options = CoreOptions {
            clock: FakeClock::new(t0()),
            env: Some(env),
            github: github.then(|| GitHubConfig {
                api_url: gh.url(),
                request_timeout: StdDuration::from_secs(5),
                gh_timeout: StdDuration::from_secs(5),
            }),
            ..CoreOptions::default()
        };
        let core = {
            let _guard = rt.enter();
            Core::start_with(data, sink.clone(), None, options).unwrap()
        };
        Rig {
            rt,
            gh,
            tmp,
            sink,
            core: Some(core),
            repo,
            local,
        }
    }

    fn core(&self) -> &Core {
        self.core.as_ref().unwrap()
    }

    fn add(&self) -> RepoId {
        self.core()
            .add_repos(std::slice::from_ref(&self.local))
            .added[0]
            .id
    }

    /// Waits for an `Ok` status of `id` whose `feat` has the fixture PR.
    fn wait_status(&self, id: RepoId) {
        self.sink.wait_for(
            |e| {
                matches!(e, CoreEvent::GitHubStatus(s)
                    if s.repo_id == id
                        && s.state == RepoGitHubState::Ok
                        && s.branches.get("feat").and_then(|b| b.pr.as_ref())
                            .is_some_and(|pr| pr.number == 7))
            },
            WAIT,
        );
    }

    fn branch_requests(&self) -> usize {
        self.gh
            .requests()
            .iter()
            .filter(|b| b["query"].as_str().is_some_and(|q| q.contains(Q_BRANCHES)))
            .count()
    }

    fn gh_calls(&self) -> usize {
        fs::read_to_string(self.tmp.path().join("bin/calls"))
            .map(|s| s.lines().count())
            .unwrap_or(0)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(core) = self.core.take() {
            self.rt.block_on(core.shutdown());
        }
    }
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(StdDuration::from_millis(10));
    }
}

#[test]
fn core_publishes_status_event() {
    let r = Rig::new(true);
    let id = r.add();
    r.wait_status(id);
    assert!(matches!(
        r.core().get_github_auth(),
        GitHubAuth::SignedIn { login } if login == "octo"
    ));
    let statuses = r.core().get_github_statuses();
    let s = statuses.iter().find(|s| s.repo_id == id).unwrap();
    assert_eq!(s.state, RepoGitHubState::Ok);
    assert!(r
        .sink
        .events()
        .iter()
        .any(|e| matches!(e, CoreEvent::GitHubAuth(GitHubAuth::SignedIn { .. }))));
}

/// Deterministic route (plan's call): a real `push_branch` through the
/// bare origin; the clock is fake, so only the push can cause another poll.
#[test]
fn push_job_triggers_poll() {
    let r = Rig::new(true);
    let id = r.add();
    r.wait_status(id);
    let before = r.branch_requests();
    assert!(before >= 1);
    let local = &r.repo.1;
    local.git(&["checkout", "-q", "feat"]);
    local.write("g.txt", "g\n");
    local.commit("more");
    r.core().rescan_repo(id).unwrap();
    wait_until("a scan with the new feat tip", || {
        r.core()
            .handle(id)
            .unwrap()
            .current()
            .data
            .is_some_and(|d| {
                d.local_branches
                    .iter()
                    .any(|b| b.name == "feat" && b.upstream.as_ref().is_some_and(|u| u.ahead == 1))
            })
    });
    r.core().push_branch(id, "feat").unwrap();
    wait_until("one more branch request", || r.branch_requests() > before);
}

/// A push from a linked worktree (child entry, never a poll target)
/// refreshes the parent's GitHub data, which the UI reads for the child.
#[test]
fn push_from_worktree_child_polls_parent() {
    let r = Rig::new(true);
    let siblings = tempfile::tempdir().unwrap();
    let wt = siblings.path().canonicalize().unwrap().join("wt");
    let local = &r.repo.1;
    local.git(&["worktree", "add", "-q", wt.to_str().unwrap(), "feat"]);
    let id = r.add();
    r.wait_status(id);
    wait_until("child entry", || {
        r.core().list_repos().iter().any(|c| c.root == wt)
    });
    let child = r
        .core()
        .list_repos()
        .into_iter()
        .find(|c| c.root == wt)
        .unwrap();
    assert_eq!(child.parent, Some(id));
    let before = r.branch_requests();

    std::fs::write(wt.join("g.txt"), "g\n").unwrap();
    local.git(&["-C", wt.to_str().unwrap(), "add", "-A"]);
    local.git(&["-C", wt.to_str().unwrap(), "commit", "-q", "-m", "more"]);
    wait_until("child scan with feat ahead", || {
        let _ = r.core().rescan_repo(child.id);
        r.core().handle(child.id).is_some_and(|h| {
            h.current().data.is_some_and(|d| {
                d.local_branches
                    .iter()
                    .any(|b| b.name == "feat" && b.upstream.as_ref().is_some_and(|u| u.ahead == 1))
            })
        })
    });
    r.core().push_branch(child.id, "feat").unwrap();
    wait_until("a parent branch request after the child push", || {
        r.branch_requests() > before
    });
}

#[test]
fn no_config_no_service() {
    let r = Rig::new(false);
    let id = r.add();
    assert_eq!(r.core().get_github_auth(), GitHubAuth::GhMissing);
    assert!(r.core().get_github_statuses().is_empty());
    assert_eq!(
        r.core().get_commit_checks(id, vec!["a".repeat(40)]),
        Err(GitHubError::SignedOut)
    );
    assert_eq!(r.core().get_open_prs(id), Err(GitHubError::SignedOut));
    // Give a service (there is none) time to read the token.
    std::thread::sleep(StdDuration::from_millis(300));
    assert_eq!(r.gh_calls(), 0);
    assert!(r.gh.requests().is_empty());
    assert!(!r
        .sink
        .events()
        .iter()
        .any(|e| matches!(e, CoreEvent::GitHubAuth(_) | CoreEvent::GitHubStatus(_))));
}

#[test]
fn too_many_shas_through_core() {
    let r = Rig::new(true);
    let id = r.add();
    r.wait_status(id);
    let shas: Vec<String> = (0..101).map(|i| format!("{i:040}")).collect();
    assert_eq!(
        r.core().get_commit_checks(id, shas),
        Err(GitHubError::TooManyShas)
    );
}

#[test]
fn create_pr_url_through_core() {
    let r = Rig::new(true);
    let id = r.add();
    r.wait_status(id);
    assert_eq!(
        r.core().create_pr_url(id, "feat"),
        Ok("https://github.com/o/n/compare/main...feat?expand=1".to_string())
    );
    assert_eq!(
        r.core().create_pr_url(RepoId(999), "feat"),
        Err(ramuri_core::CreatePrBlocked::Hidden)
    );
}

/// Spec (anti-goal "work hidden although not merged"): new local commits on
/// a squash-merged branch un-merge it at once, without waiting for a poll.
#[test]
fn local_commit_unmerges_without_poll() {
    let r = Rig::new(true);
    let local = &r.repo.1;
    let tip = local.git(&["rev-parse", "feat"]).trim().to_string();
    let node = json!({
        "number": 7, "url": "https://github.com/o/n/pull/7", "title": "t", "state": "MERGED",
        "isDraft": false, "createdAt": "2026-11-19T10:00:00Z", "baseRefName": "main",
        "headRefOid": tip, "headRepository": {"owner": {"login": "o"}, "name": "n"},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": null}}]}
    });
    r.gh.respond(
        Q_BRANCHES,
        ok(json!({"o": {"b0": {"nodes": [node]}}, "rateLimit": rate(4990, 5000)})),
    );
    let id = r.add();
    let feat_merged = |merged: bool| {
        move |e: &CoreEvent| {
            matches!(e, CoreEvent::GitHubStatus(s)
                if s.repo_id == id && s.branches.get("feat").is_some_and(|b| b.merged == merged))
        }
    };
    r.sink.wait_for(feat_merged(true), WAIT);
    let before = r.branch_requests();
    local.git(&["checkout", "-q", "feat"]);
    local.write("g.txt", "g\n");
    local.commit("more");
    r.core().rescan_repo(id).unwrap();
    r.sink.wait_for(feat_merged(false), WAIT);
    assert_eq!(r.branch_requests(), before, "no poll");
}
