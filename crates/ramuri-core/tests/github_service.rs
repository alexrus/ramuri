//! `GitHubService` scheduling with a fake host, `FakeClock`, `FakeGitHub` and a fake `gh`.
//!
//! Synchronization: the handle reports when its loop is idle (nothing in
//! flight, waiting in `select!`) and until when it sleeps. Tests advance the
//! fake clock, then wait (≤ 2 s real time) for the next idle state.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use ramuri_core::github::cache;
use ramuri_core::github::service::{
    GitHubConfig, GitHubHandle, GitHubHost, GitHubService, GitSignal, PollTarget,
};
use ramuri_core::github::tuning;
use ramuri_core::runtime::clock::{BoxFuture, Clock, FakeClock};
use ramuri_core::{BaseInfo, BaseSource, Head, Operation, WorktreeCounts};
use ramuri_core::{
    BranchGitHub, ChecksState, CoreEvent, GitHubAuth, GitHubError, GitHubInterest, GitHubRepo,
    GitHubRepoStatus, GitJobEvent, HistoryInterest, JobId, JobKind, JobPhase, LocalBranch,
    OpenPrList, PrState, ProcEnv, RemoteRef, RepoActivity, RepoActivityEntry, RepoData,
    RepoGitHubState, RepoId, RepoSlug,
};
use serde_json::{json, Value};
use support::fake_cli::fake_cli_streaming;
use support::fake_github::{rate, FakeGitHub};
use support::sink::RecordingSink;
use tempfile::TempDir;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::sync::{broadcast, mpsc, watch};
use wiremock::ResponseTemplate;

const GUARD: StdDuration = StdDuration::from_secs(2);

const Q_VIEWER: &str = "query { viewer";
const Q_META: &str = "parent {";
const Q_BRANCHES: &str = "pullRequests(headRefName";
const Q_CHECKS: &str = "object(oid:";
const Q_OPEN: &str = "search(";

fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn secs(n: i64) -> Duration {
    Duration::seconds(n)
}

fn mins(n: i64) -> Duration {
    Duration::minutes(n)
}

fn sha(c: char) -> String {
    c.to_string().repeat(40)
}

fn repo_data() -> RepoData {
    let branch = |name: &str| LocalBranch {
        name: name.into(),
        tip_sha: sha('a'),
        tip_time: t0(),
        is_head: name == "main",
        upstream: None,
        upstream_configured: false,
        merged_into_base: false,
        checked_out_in: None,
    };
    RepoData {
        head: Head::Branch {
            name: "main".into(),
        },
        operation: Operation::None,
        base: Some(BaseInfo {
            name: "main".into(),
            source: BaseSource::Auto,
        }),
        local_branches: vec![branch("main"), branch("feat")],
        remote_branches: vec![],
        worktree: WorktreeCounts::default(),
        stash_count: 0,
        linked_worktrees: vec![],
        last_activity: None,
    }
}

fn target(id: u64, active: bool, selected: bool) -> PollTarget {
    PollTarget {
        id: RepoId(id),
        data: Some(repo_data()),
        active,
        selected,
    }
}

fn ok(data: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "data": data }))
}

fn viewer_reply() -> ResponseTemplate {
    ok(json!({"viewer": {"login": "octo"}, "rateLimit": rate(4990, 5000)}))
}

fn meta_reply(name: &str) -> ResponseTemplate {
    ok(json!({"repository": {"owner": {"login": "o"}, "name": name,
        "defaultBranchRef": {"name": "main"}, "parent": null},
        "rateLimit": rate(4990, 5000)}))
}

/// One open PR for `feat` (head repo `o/<name>`) with the given rollup.
fn branches_reply(name: &str, rollup: Option<&str>) -> ResponseTemplate {
    let node = json!({
        "number": 7, "url": "https://github.com/o/n/pull/7", "title": "t", "state": "OPEN",
        "isDraft": false, "createdAt": "2026-11-19T10:00:00Z", "baseRefName": "main",
        "headRefOid": sha('a'), "headRepository": {"owner": {"login": "o"}, "name": name},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": rollup.map(|s| json!({"state": s}))}}]}
    });
    ok(json!({"o": {"b0": {"nodes": [node]}}, "rateLimit": rate(4990, 5000)}))
}

/// `feat`'s PR, merged, with head `sha('a')` (the fixture's tips).
fn merged_reply() -> ResponseTemplate {
    let node = json!({
        "number": 7, "url": "https://github.com/o/n/pull/7", "title": "t", "state": "MERGED",
        "isDraft": false, "createdAt": "2026-11-19T10:00:00Z", "baseRefName": "main",
        "headRefOid": sha('a'), "headRepository": {"owner": {"login": "o"}, "name": "n"},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": null}}]}
    });
    ok(json!({"o": {"b0": {"nodes": [node]}}, "rateLimit": rate(4990, 5000)}))
}

fn checks_reply(committed: OffsetDateTime, rollup: Option<&str>) -> ResponseTemplate {
    ok(
        json!({"o": {"c0": {"committedDate": committed.format(&Rfc3339).unwrap(),
        "statusCheckRollup": rollup.map(|s| json!({"state": s}))}},
        "rateLimit": rate(4990, 5000)}),
    )
}

fn open_prs_reply() -> ResponseTemplate {
    open_prs_reply_login("octo")
}

fn open_prs_reply_login(login: &str) -> ResponseTemplate {
    ok(json!({"viewer": {"login": login},
        "r": {"pullRequests": {"totalCount": 0, "nodes": []}},
        "rr": {"nodes": []}, "rateLimit": rate(4990, 5000)}))
}

struct FakeHost {
    targets: Mutex<Vec<PollTarget>>,
    interval: AtomicU32,
    env: ProcEnv,
    dir: PathBuf,
    /// Child id to parent id (linked worktrees; never targets).
    parents: Mutex<BTreeMap<RepoId, RepoId>>,
}

impl FakeHost {
    fn set_targets(&self, t: Vec<PollTarget>) {
        *self.targets.lock().unwrap() = t;
    }
}

impl GitHubHost for FakeHost {
    fn targets(&self) -> Vec<PollTarget> {
        self.targets.lock().unwrap().clone()
    }

    fn poll_owner(&self, id: RepoId) -> RepoId {
        self.parents.lock().unwrap().get(&id).copied().unwrap_or(id)
    }

    fn interval_min(&self) -> u32 {
        self.interval.load(Ordering::SeqCst)
    }

    fn env(&self) -> ProcEnv {
        self.env.clone()
    }

    fn data_dir(&self) -> PathBuf {
        self.dir.clone()
    }

    /// Repo `id` has `origin` = `github.com/o/n` for id 1, else `o/r<id>`,
    /// except `o/gone` for id 99.
    fn remote_urls(&self, id: RepoId) -> BoxFuture<Option<BTreeMap<String, String>>> {
        let known = self.targets.lock().unwrap().iter().any(|t| t.id == id);
        Box::pin(async move {
            known.then(|| {
                BTreeMap::from([(
                    "origin".to_string(),
                    format!("https://github.com/o/{}.git", repo_name(id)),
                )])
            })
        })
    }

    /// Merged when the PR is merged and the target's local tip is its head.
    fn apply_merged(
        &self,
        id: RepoId,
        mut branches: BTreeMap<String, BranchGitHub>,
    ) -> BoxFuture<BTreeMap<String, BranchGitHub>> {
        let data = self
            .targets()
            .into_iter()
            .find(|t| t.id == id)
            .and_then(|t| t.data);
        for (name, entry) in branches.iter_mut() {
            let tip = data
                .as_ref()
                .and_then(|d| d.local_branches.iter().find(|b| &b.name == name))
                .map(|b| b.tip_sha.clone());
            entry.merged = entry.pr.as_ref().is_some_and(|pr| {
                pr.state == PrState::Merged && tip.as_ref() == Some(&pr.head_sha)
            });
        }
        Box::pin(async move { branches })
    }
}

fn repo_name(id: RepoId) -> String {
    match id.0 {
        1 => "n".into(),
        99 => "gone".into(),
        n => format!("r{n}"),
    }
}

/// Everything before `spawn`: tweak the fake server, `gh` or the cache first.
struct Pre {
    gh: FakeGitHub,
    tmp: TempDir,
    host: Arc<FakeHost>,
    clock: Arc<FakeClock>,
    selected: Option<RepoId>,
}

/// `gh` prints `tok<N>` while `<dir>/token` exists, else exits 1. Each call
/// appends a line to `<dir>/calls`, then waits while `<dir>/hold` exists
/// (a gate the test opens).
fn write_gh(dir: &Path) {
    let d = dir.to_str().unwrap();
    fake_cli_streaming(
        dir,
        "gh",
        &format!(
            "echo x >> '{d}/calls'\n\
             while [ -f '{d}/hold' ]; do sleep 0.01; done\n\
             [ -f '{d}/token' ] || exit 1\n\
             printf 'tok%s\\n' \"$(wc -l < '{d}/calls' | tr -d ' ')\""
        ),
    );
}

async fn prepare(targets: Vec<PollTarget>, interval: u32) -> Pre {
    let gh = FakeGitHub::start().await;
    gh.respond(Q_VIEWER, viewer_reply());
    gh.respond(Q_META, meta_reply("n"));
    gh.respond(Q_BRANCHES, branches_reply("n", Some("SUCCESS")));
    gh.respond(Q_CHECKS, checks_reply(t0() - mins(60), Some("SUCCESS")));
    gh.respond(Q_OPEN, open_prs_reply());
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    let data = tmp.path().join("data");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&data).unwrap();
    write_gh(&bin);
    fs::write(bin.join("token"), "").unwrap();
    let selected = targets.iter().find(|t| t.selected).map(|t| t.id);
    let host = Arc::new(FakeHost {
        targets: Mutex::new(targets),
        interval: AtomicU32::new(interval),
        env: ProcEnv {
            path: bin.as_os_str().to_owned(),
            shell: "/bin/sh".into(),
            git: "/usr/bin/git".into(),
        },
        dir: data,
        parents: Mutex::new(BTreeMap::new()),
    });
    Pre {
        gh,
        tmp,
        host,
        clock: FakeClock::new(t0()),
        selected,
    }
}

impl Pre {
    fn bin(&self) -> PathBuf {
        self.tmp.path().join("bin")
    }

    fn signed_out(&self) {
        fs::remove_file(self.bin().join("token")).unwrap();
    }

    fn spawn(self) -> Rig {
        let sink = Arc::new(RecordingSink::new());
        let (wake, wake_rx) = broadcast::channel(4);
        let (select, select_rx) = watch::channel(self.selected);
        let (activity, activity_rx) = broadcast::channel(16);
        let (jobs, jobs_rx) = mpsc::unbounded_channel();
        let cfg = GitHubConfig {
            api_url: self.gh.url(),
            request_timeout: StdDuration::from_secs(5),
            gh_timeout: StdDuration::from_secs(5),
        };
        let handle = GitHubService::spawn(
            cfg,
            self.host.clone(),
            self.clock.clone(),
            sink.clone(),
            wake_rx,
            select_rx,
            activity_rx,
            jobs_rx,
        );
        Rig {
            gh: self.gh,
            tmp: self.tmp,
            host: self.host,
            clock: self.clock,
            sink,
            wake,
            select,
            activity,
            jobs,
            handle,
        }
    }
}

struct Rig {
    gh: FakeGitHub,
    tmp: TempDir,
    host: Arc<FakeHost>,
    clock: Arc<FakeClock>,
    sink: Arc<RecordingSink>,
    wake: broadcast::Sender<()>,
    select: watch::Sender<Option<RepoId>>,
    activity: broadcast::Sender<RepoActivityEntry>,
    jobs: mpsc::UnboundedSender<GitSignal>,
    handle: GitHubHandle,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.handle.stop();
    }
}

async fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + GUARD;
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(StdDuration::from_millis(2)).await;
    }
}

impl Rig {
    fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    fn epoch(&self) -> u64 {
        self.handle.loop_state().epoch
    }

    /// Waits until the loop is idle after at least one turn past `epoch`;
    /// returns when it sleeps until.
    async fn idle_after(&self, epoch: u64) -> Option<OffsetDateTime> {
        let mut wake_at = None;
        wait_until("an idle loop", || {
            let s = self.handle.loop_state();
            wake_at = s.wake_at;
            s.idle && s.epoch > epoch
        })
        .await;
        wake_at
    }

    /// Advances the fake clock by `d` and waits for the next idle state.
    async fn advance(&self, d: Duration) -> Option<OffsetDateTime> {
        let e = self.epoch();
        self.clock.advance(d);
        self.idle_after(e).await
    }

    /// Runs `f`, then waits for the next idle state.
    async fn after(&self, f: impl FnOnce(&Rig)) -> Option<OffsetDateTime> {
        let e = self.epoch();
        f(self);
        self.idle_after(e).await
    }

    fn count(&self, needle: &str) -> usize {
        self.gh
            .requests()
            .iter()
            .filter(|b| b["query"].as_str().unwrap_or("").contains(needle))
            .count()
    }

    /// Branch requests for repo `o/<name>`.
    fn branch_requests(&self, name: &str) -> usize {
        self.gh
            .requests()
            .iter()
            .filter(|b| b["query"].as_str().unwrap_or("").contains(Q_BRANCHES))
            .filter(|b| b["variables"]["on"] == json!(name))
            .count()
    }

    fn gh_calls(&self) -> usize {
        fs::read_to_string(self.tmp.path().join("bin/calls"))
            .map(|s| s.lines().count())
            .unwrap_or(0)
    }

    fn statuses(&self, id: u64) -> Vec<GitHubRepoStatus> {
        self.sink
            .events()
            .into_iter()
            .filter_map(|e| match e {
                CoreEvent::GitHubStatus(s) if s.repo_id == RepoId(id) => Some(s),
                _ => None,
            })
            .collect()
    }

    fn job(&self, kind: JobKind, auto: bool) {
        self.jobs
            .send(GitSignal::Job(GitJobEvent {
                job_id: JobId(1),
                repo_id: RepoId(1),
                kind,
                auto,
                phase: JobPhase::Finished {
                    exit_code: Some(0),
                    cancelled: false,
                },
            }))
            .unwrap();
    }
}

/// Spawns with one active repo and waits for the first idle state.
async fn one_repo(interval: u32, setup: impl FnOnce(&Pre)) -> (Rig, Option<OffsetDateTime>) {
    let pre = prepare(vec![target(1, true, false)], interval).await;
    setup(&pre);
    let rig = pre.spawn();
    let next = rig.idle_after(0).await;
    (rig, next)
}

// ---------- Cadence ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fast_while_running_then_normal() {
    let (r, next) = one_repo(5, |p| {
        p.gh.respond(Q_BRANCHES, branches_reply("n", Some("PENDING")))
    })
    .await;
    assert_eq!(r.count(Q_BRANCHES), 1);
    assert_eq!(next, Some(t0() + secs(45)));
    let next = r.advance(secs(45)).await;
    assert_eq!(r.count(Q_BRANCHES), 2);
    assert_eq!(next, Some(t0() + secs(90)));
    r.gh.respond(Q_BRANCHES, branches_reply("n", Some("SUCCESS")));
    let next = r.advance(secs(45)).await;
    assert_eq!(r.count(Q_BRANCHES), 3);
    assert_eq!(next, Some(t0() + secs(90) + mins(5)));
    let next = r.advance(mins(5)).await;
    assert_eq!(r.count(Q_BRANCHES), 4);
    assert_eq!(next, Some(t0() + secs(90) + mins(10)));
}

async fn next_after_history_interest(committed_ago: Duration) -> Option<OffsetDateTime> {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    pre.gh
        .respond(Q_CHECKS, checks_reply(t0() - committed_ago, None));
    let r = pre.spawn();
    assert_eq!(r.idle_after(0).await, Some(t0() + mins(5)));
    let next = r
        .after(|r| {
            r.handle.set_interest(
                RepoId(1),
                GitHubInterest {
                    history: Some(HistoryInterest {
                        branch: "feat".into(),
                        shas: vec![sha('c')],
                    }),
                    repo_details: false,
                },
            )
        })
        .await;
    assert_eq!(r.count(Q_CHECKS), 1);
    next
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fast_for_young_unfinished_history_sha() {
    assert_eq!(
        next_after_history_interest(mins(5)).await,
        Some(t0() + secs(45))
    );
    assert_eq!(
        next_after_history_interest(mins(40)).await,
        Some(t0() + mins(5))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn push_polls_now_and_fast_for_10_min() {
    let (r, next) = one_repo(5, |_| {}).await;
    assert_eq!(next, Some(t0() + mins(5)));
    let next = r.after(|r| r.job(JobKind::Push, false)).await;
    assert_eq!(r.count(Q_BRANCHES), 2);
    assert_eq!(next, Some(t0() + secs(45)));
    let mut polls = 2;
    loop {
        let next = r.advance(secs(45)).await;
        if r.now() < t0() + mins(10) {
            polls += 1;
            assert_eq!(r.count(Q_BRANCHES), polls);
            assert_eq!(next, Some(r.now() + secs(45)), "fast at {}", r.now());
        } else {
            // The window closed: normal cadence from the last (fast) poll.
            assert_eq!(r.count(Q_BRANCHES), polls);
            assert_eq!(next, Some(r.now() - secs(45) + mins(5)));
            break;
        }
    }
    assert_eq!(polls, 2 + 13, "13 fast polls in the 10 min window");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_fetch_job_no_immediate_poll() {
    let (r, _) = one_repo(5, |_| {}).await;
    let next = r.after(|r| r.job(JobKind::Fetch, true)).await;
    assert_eq!(r.count(Q_BRANCHES), 1);
    assert_eq!(next, Some(t0() + mins(5)));
    let next = r.after(|r| r.job(JobKind::Fetch, false)).await;
    assert_eq!(r.count(Q_BRANCHES), 2);
    assert_eq!(next, Some(t0() + mins(5)));
}

// ---------- Scheduling ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_active_and_selected_polled() {
    let pre = prepare(
        vec![
            target(2, true, false),
            target(3, false, true),
            target(4, false, false),
        ],
        5,
    )
    .await;
    // Requests use the canonical name from the meta answer.
    for name in ["r2", "r3", "r4"] {
        pre.gh
            .respond_vars(Q_META, &format!("\"{name}\""), meta_reply(name));
    }
    let r = pre.spawn();
    r.idle_after(0).await;
    assert_eq!(r.branch_requests("r2"), 1);
    assert_eq!(r.branch_requests("r3"), 1);
    assert_eq!(r.branch_requests("r4"), 0);
    // Activity turning Active makes the overdue (never polled) repo due.
    r.host.set_targets(vec![
        target(2, true, false),
        target(3, false, true),
        target(4, true, false),
    ]);
    r.after(|r| {
        r.activity
            .send(RepoActivityEntry {
                repo_id: RepoId(4),
                activity: RepoActivity::Inactive,
            })
            .unwrap();
    })
    .await;
    assert_eq!(r.branch_requests("r4"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn select_stale_repo_polls_now() {
    let pre = prepare(vec![target(1, false, true)], 5).await;
    let r = pre.spawn();
    r.idle_after(0).await;
    assert_eq!(r.count(Q_BRANCHES), 1);
    let unselected = |r: &Rig| {
        r.host.set_targets(vec![target(1, false, false)]);
        r.select.send(None).unwrap();
    };
    let selected = |r: &Rig| {
        r.host.set_targets(vec![target(1, false, true)]);
        r.select.send(Some(RepoId(1))).unwrap();
    };
    assert_eq!(r.after(unselected).await, None);
    r.clock.advance(secs(61));
    r.after(selected).await;
    assert_eq!(r.count(Q_BRANCHES), 2);
    r.after(unselected).await;
    r.clock.advance(secs(30));
    r.after(selected).await;
    assert_eq!(r.count(Q_BRANCHES), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn max_two_in_flight() {
    let targets = (10..40).map(|id| target(id, true, false)).collect();
    let pre = prepare(targets, 5).await;
    pre.gh.set_delay(StdDuration::from_millis(300));
    let r = pre.spawn();
    wait_until("5 requests", || r.gh.requests().len() >= 5).await;
    assert_eq!(r.gh.max_in_flight(), 2);
}

// ---------- Errors and rate limit ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn secondary_limit_pauses_all() {
    let (r, next) = one_repo(5, |p| {
        p.gh.respond(
            Q_BRANCHES,
            ResponseTemplate::new(429).insert_header("retry-after", "120"),
        )
    })
    .await;
    let until = t0() + secs(120);
    assert_eq!(next, Some(until));
    assert_eq!(r.handle.health().paused_until, Some(until));
    assert!(r
        .sink
        .events()
        .iter()
        .any(|e| matches!(e, CoreEvent::GitHubHealth(h) if h.paused_until == Some(until))));
    let before = r.gh.requests().len();
    r.gh.respond(Q_BRANCHES, branches_reply("n", Some("SUCCESS")));
    // 119 s: the loop still sleeps until the pause ends; no request.
    r.clock.advance(secs(119));
    assert_eq!(r.handle.loop_state().wake_at, Some(until));
    assert_eq!(r.gh.requests().len(), before);
    let next = r.advance(secs(1)).await;
    assert_eq!(r.count(Q_BRANCHES), 2);
    assert_eq!(r.handle.health().paused_until, None);
    assert_eq!(next, Some(until + mins(5)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn network_error_keeps_data_stale() {
    let (r, _) = one_repo(5, |_| {}).await;
    let first = r.statuses(1);
    assert_eq!(first.len(), 1);
    assert!(!first[0].stale);
    r.gh.respond(Q_BRANCHES, ResponseTemplate::new(500));
    r.advance(mins(5)).await;
    let st = r.statuses(1);
    assert_eq!(st.len(), 2);
    assert!(st[1].stale);
    assert_eq!(st[1].branches, first[0].branches);
    assert_eq!(st[1].state, RepoGitHubState::Ok);
    assert!(r.handle.health().last_error.is_some());
    r.advance(mins(5)).await;
    assert_eq!(r.count(Q_BRANCHES), 3);
    assert_eq!(r.statuses(1).len(), 2, "stale is published once");
    // Recovery clears the error.
    r.gh.respond(Q_BRANCHES, branches_reply("n", Some("SUCCESS")));
    r.advance(mins(5)).await;
    assert!(!r.statuses(1).last().unwrap().stale);
    let h = r.handle.health();
    assert!(h.last_error.is_none());
    assert_eq!(h.last_success_at, Some(r.now()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn not_found_only_that_repo_unavailable() {
    let pre = prepare(vec![target(1, true, false), target(99, true, false)], 5).await;
    pre.gh.respond_vars(
        Q_META,
        "\"gone\"",
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"repository": null, "rateLimit": rate(4990, 5000)},
            "errors": [{"type": "NOT_FOUND", "message": "Could not resolve", "path": ["repository"]}]
        })),
    );
    let r = pre.spawn();
    r.idle_after(0).await;
    let gone = r.statuses(99);
    assert_eq!(
        gone.last().unwrap().state,
        RepoGitHubState::Unavailable {
            message: "Can't access o/gone".into()
        }
    );
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
    assert!(r.handle.health().last_error.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_prs_not_found_keeps_repo_ok() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    pre.gh.respond(
        Q_OPEN,
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"r": null, "rateLimit": rate(4990, 5000)},
            "errors": [{"type": "NOT_FOUND", "message": "Could not resolve", "path": ["r"]}]
        })),
    );
    let r = pre.spawn();
    r.idle_after(0).await;
    r.after(|r| {
        r.handle.set_interest(
            RepoId(1),
            GitHubInterest {
                history: None,
                repo_details: true,
            },
        )
    })
    .await;
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
    assert!(r
        .statuses(1)
        .iter()
        .all(|s| !matches!(s.state, RepoGitHubState::Unavailable { .. })));
    assert!(r.handle.health().last_error.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_prs_not_found_emits_parent_unreachable() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    pre.gh.respond(
        Q_META,
        ok(json!({"repository": {"owner": {"login": "o"}, "name": "n",
            "defaultBranchRef": {"name": "main"}, "isFork": true, "parent": null},
            "rateLimit": rate(4990, 5000)})),
    );
    let r = pre.spawn();
    r.idle_after(0).await;
    r.after(|r| {
        r.handle.set_interest(
            RepoId(1),
            GitHubInterest {
                history: None,
                repo_details: true,
            },
        )
    })
    .await;
    assert_eq!(r.count(Q_OPEN), 0);
    let ev = open_prs_events(&r);
    assert_eq!(ev.len(), 1);
    assert!(ev[0].prs.is_empty());
    assert!(ev[0].parent_unreachable);
    assert!(!ev[0].stale);
    assert!(r.handle.open_prs(RepoId(1)).unwrap().is_some());
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
    assert!(r.handle.health().last_error.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_prs_success_clears_parent_unreachable() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    pre.gh.respond(
        Q_OPEN,
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"r": null, "rateLimit": rate(4990, 5000)},
            "errors": [{"type": "NOT_FOUND", "message": "Could not resolve", "path": ["r"]}]
        })),
    );
    let r = pre.spawn();
    r.idle_after(0).await;
    r.after(|r| {
        r.handle.set_interest(
            RepoId(1),
            GitHubInterest {
                history: None,
                repo_details: true,
            },
        )
    })
    .await;
    let ev = open_prs_events(&r);
    assert_eq!(ev.len(), 1);
    assert!(ev[0].parent_unreachable);

    r.gh.respond(Q_OPEN, open_prs_reply());
    r.advance(mins(5)).await;
    let ev = open_prs_events(&r);
    assert_eq!(ev.len(), 2);
    assert!(!ev[1].parent_unreachable);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn non_fork_null_parent_loads_open_prs() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    let r = pre.spawn();
    r.idle_after(0).await;
    r.after(|r| {
        r.handle.set_interest(
            RepoId(1),
            GitHubInterest {
                history: None,
                repo_details: true,
            },
        )
    })
    .await;
    assert_eq!(r.count(Q_OPEN), 1);
    assert!(matches!(r.handle.open_prs(RepoId(1)), Ok(Some(_))));
}

// ---------- Auth ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unauthorized_rereads_token_once() {
    // One 401, then the re-read token works.
    let (r, _) = one_repo(5, |p| {
        p.gh.respond_times(Q_BRANCHES, ResponseTemplate::new(401), 1)
    })
    .await;
    assert_eq!(r.gh_calls(), 2);
    assert_eq!(
        r.handle.auth(),
        GitHubAuth::SignedIn {
            login: "octo".into()
        }
    );
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
    drop(r);

    // Always 401: one re-read, then TokenRejected.
    let (r, next) = one_repo(5, |p| p.gh.respond(Q_BRANCHES, ResponseTemplate::new(401))).await;
    assert_eq!(r.gh_calls(), 2);
    assert_eq!(r.handle.auth(), GitHubAuth::TokenRejected);
    let last = r.statuses(1).last().unwrap().clone();
    assert_eq!(last.state, RepoGitHubState::SignedOut);
    assert!(last.branches.is_empty());
    assert_eq!(next, Some(t0() + mins(5)), "auth re-check");
    assert!(r
        .sink
        .events()
        .iter()
        .any(|e| matches!(e, CoreEvent::GitHubAuth(GitHubAuth::TokenRejected))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signed_out_rechecked_every_5_min() {
    let (r, next) = one_repo(5, |p| p.signed_out()).await;
    assert_eq!(r.handle.auth(), GitHubAuth::SignedOut);
    assert_eq!(next, Some(t0() + tuning_auth_recheck()));
    assert!(r.gh.requests().is_empty());
    let st = r.statuses(1);
    assert_eq!(st.len(), 1);
    assert_eq!(st[0].state, RepoGitHubState::SignedOut);
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('c')]),
        Err(GitHubError::SignedOut)
    );
    fs::write(r.tmp.path().join("bin/token"), "").unwrap();
    r.advance(mins(5)).await;
    assert_eq!(
        r.handle.auth(),
        GitHubAuth::SignedIn {
            login: "octo".into()
        }
    );
    assert_eq!(r.count(Q_BRANCHES), 1);
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
}

fn tuning_auth_recheck() -> Duration {
    Duration::try_from(tuning::AUTH_RECHECK).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wake_triggers_auth_and_poll() {
    let (r, _) = one_repo(5, |_| {}).await;
    assert_eq!((r.gh_calls(), r.count(Q_BRANCHES)), (1, 1));
    r.after(|r| {
        r.wake.send(()).unwrap();
    })
    .await;
    assert_eq!((r.gh_calls(), r.count(Q_BRANCHES)), (2, 2));
    // Check again also re-reads the token.
    r.after(|r| r.handle.check_again()).await;
    assert_eq!(r.gh_calls(), 3);
}

// ---------- Interest and cache ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interest_drives_commit_checks_and_open_prs() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    pre.gh
        .respond(Q_CHECKS, checks_reply(t0() - mins(60), Some("PENDING")));
    let r = pre.spawn();
    r.idle_after(0).await;
    assert_eq!((r.count(Q_CHECKS), r.count(Q_OPEN)), (0, 0));
    let interest = GitHubInterest {
        history: Some(HistoryInterest {
            branch: "feat".into(),
            shas: vec![sha('c')],
        }),
        repo_details: true,
    };
    r.after(|r| r.handle.set_interest(RepoId(1), interest.clone()))
        .await;
    assert_eq!((r.count(Q_CHECKS), r.count(Q_OPEN)), (1, 1));
    let events = r.sink.events();
    assert!(events.iter().any(|e| matches!(e,
        CoreEvent::CommitChecks { repo_id, changes }
            if *repo_id == RepoId(1) && changes.get(&sha('c')) == Some(&ChecksState::Running))));
    assert!(events
        .iter()
        .any(|e| matches!(e, CoreEvent::OpenPrs { repo_id, list } if *repo_id == RepoId(1) && list.viewer_login == "octo")));
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('c')]),
        Ok(BTreeMap::from([(sha('c'), ChecksState::Running)]))
    );
    assert!(r.handle.open_prs(RepoId(1)).unwrap().is_some());
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('d'); 101]),
        Err(GitHubError::TooManyShas)
    );

    // Still interested: the next poll re-asks the Running SHA and the list.
    r.advance(mins(5)).await;
    assert_eq!((r.count(Q_CHECKS), r.count(Q_OPEN)), (2, 2));

    r.after(|r| r.handle.clear_interest(RepoId(1))).await;
    r.advance(mins(5)).await;
    assert_eq!(r.count(Q_BRANCHES), 3);
    assert_eq!((r.count(Q_CHECKS), r.count(Q_OPEN)), (2, 2));
}

fn feat_history() -> GitHubInterest {
    GitHubInterest {
        history: Some(HistoryInterest {
            branch: "feat".into(),
            shas: vec![sha('c')],
        }),
        repo_details: false,
    }
}

/// A selected linked worktree (child 2 of parent 1): the UI sends the
/// history interest to the parent, which owns the GitHub data.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn selected_child_history_interest_on_parent_fetches_checks() {
    let mut pre = prepare(vec![target(1, true, false)], 5).await;
    pre.host
        .parents
        .lock()
        .unwrap()
        .insert(RepoId(2), RepoId(1));
    pre.gh
        .respond(Q_CHECKS, checks_reply(t0() - mins(60), Some("PENDING")));
    pre.selected = Some(RepoId(2));
    let r = pre.spawn();
    r.idle_after(0).await;
    assert_eq!(r.count(Q_CHECKS), 0);
    r.after(|r| r.handle.set_interest(RepoId(1), feat_history()))
        .await;
    assert_eq!(r.count(Q_CHECKS), 1);
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('c')]),
        Ok(BTreeMap::from([(sha('c'), ChecksState::Running)]))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn selecting_child_later_queues_parent_interest() {
    let pre = prepare(vec![target(1, true, false)], 5).await;
    pre.host
        .parents
        .lock()
        .unwrap()
        .insert(RepoId(2), RepoId(1));
    let r = pre.spawn();
    r.idle_after(0).await;
    // Interest set while nothing is selected: nothing asked yet.
    r.after(|r| r.handle.set_interest(RepoId(1), feat_history()))
        .await;
    assert_eq!(r.count(Q_CHECKS), 0);
    // Fresh data: selecting the child queues the parent's interest.
    r.after(|r| r.select.send(Some(RepoId(2))).unwrap()).await;
    assert_eq!(r.count(Q_CHECKS), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_shas_fetched_on_request() {
    let (r, _) = one_repo(5, |_| {}).await;
    let got = r.handle.commit_checks(RepoId(1), vec![sha('e')]);
    assert_eq!(got, Ok(BTreeMap::from([(sha('e'), ChecksState::None)])));
    wait_until("checks fetched", || {
        r.handle.commit_checks(RepoId(1), vec![sha('e')])
            == Ok(BTreeMap::from([(sha('e'), ChecksState::Passed)]))
    })
    .await;
    assert_eq!(r.count(Q_CHECKS), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn branch_prs_through_service() {
    let (r, _) = one_repo(5, |_| {}).await;
    let refs = vec![RemoteRef {
        remote: "origin".into(),
        name: "feat".into(),
    }];
    let got = tokio::time::timeout(GUARD, r.handle.branch_prs(RepoId(1), refs))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got["origin/feat"].as_ref().unwrap().number, 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_publishes_cache_stale() {
    let pre = prepare(vec![target(1, true, false)], 5).await;
    let cached = GitHubRepoStatus {
        repo_id: RepoId(1),
        fetched_at: Some(t0() - mins(30)),
        state: RepoGitHubState::Ok,
        stale: false,
        repo: None,
        branches: BTreeMap::from([(
            "feat".to_string(),
            BranchGitHub {
                pr: None,
                checks: ChecksState::Failed,
                merged: false,
            },
        )]),
    };
    let slug = RepoSlug {
        owner: "o".into(),
        name: "n".into(),
    };
    cache::save(&pre.host.dir, RepoId(1), &slug, &cached).unwrap();
    let r = pre.spawn();
    r.idle_after(0).await;
    let events = r.sink.events();
    let first = events
        .iter()
        .position(|e| matches!(e, CoreEvent::GitHubStatus(_)))
        .unwrap();
    let auth = events
        .iter()
        .position(|e| matches!(e, CoreEvent::GitHubAuth(_)))
        .unwrap();
    assert!(first < auth, "the cached status comes before any request");
    let CoreEvent::GitHubStatus(s) = &events[first] else {
        unreachable!()
    };
    assert!(s.stale);
    assert_eq!(s.branches, cached.branches);
    // The poll then replaces it.
    assert!(!r.statuses(1).last().unwrap().stale);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_cache_still_rereads_repo_meta() {
    // A cache written before `isFork` existed reads as `is_fork: false`; the
    // repo meta must still be asked for, or the hidden-parent guard never runs.
    let pre = prepare(vec![target(1, true, true)], 5).await;
    pre.gh.respond(
        Q_META,
        ok(json!({"repository": {"owner": {"login": "o"}, "name": "n",
            "defaultBranchRef": {"name": "main"}, "isFork": true, "parent": null},
            "rateLimit": rate(4990, 5000)})),
    );
    let cached = GitHubRepoStatus {
        repo_id: RepoId(1),
        fetched_at: Some(t0() - mins(30)),
        state: RepoGitHubState::Ok,
        stale: false,
        repo: Some(GitHubRepo {
            owner: "o".into(),
            name: "n".into(),
            parent: None,
            is_fork: false,
        }),
        branches: BTreeMap::new(),
    };
    let slug = RepoSlug {
        owner: "o".into(),
        name: "n".into(),
    };
    cache::save(&pre.host.dir, RepoId(1), &slug, &cached).unwrap();
    let r = pre.spawn();
    r.idle_after(0).await;
    r.after(|r| {
        r.handle.set_interest(
            RepoId(1),
            GitHubInterest {
                history: None,
                repo_details: true,
            },
        )
    })
    .await;
    assert!(r.count(Q_META) >= 1);
    assert_eq!(r.count(Q_OPEN), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_event_when_unchanged() {
    let (r, _) = one_repo(5, |_| {}).await;
    r.advance(mins(5)).await;
    assert_eq!(r.count(Q_BRANCHES), 2);
    assert_eq!(r.statuses(1).len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offline_startup_rechecks_auth() {
    let (r, next) = one_repo(5, |p| {
        p.gh.respond_times(Q_VIEWER, ResponseTemplate::new(500), 1)
    })
    .await;
    // VIEWER failed: not signed in, retried after AUTH_RECHECK.
    assert_eq!(next, Some(t0() + tuning_auth_recheck()));
    assert_eq!(r.handle.auth(), GitHubAuth::Checking);
    assert!(!r
        .sink
        .events()
        .iter()
        .any(|e| matches!(e, CoreEvent::GitHubAuth(GitHubAuth::SignedOut))));
    assert!(!r
        .statuses(1)
        .iter()
        .any(|s| s.state == RepoGitHubState::SignedOut));
    assert_eq!(r.count(Q_BRANCHES), 0);
    assert!(r.handle.health().last_error.is_some());
    r.advance(tuning_auth_recheck()).await;
    assert_eq!(r.gh_calls(), 2);
    assert_eq!(
        r.handle.auth(),
        GitHubAuth::SignedIn {
            login: "octo".into()
        }
    );
    assert_eq!(r.count(Q_BRANCHES), 1);
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_auth_is_checking() {
    let pre = prepare(vec![target(1, true, false)], 5).await;
    pre.gh.set_delay(StdDuration::from_millis(300));
    let r = pre.spawn();
    assert_eq!(r.handle.auth(), GitHubAuth::Checking);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_401s_reread_once_without_rejecting() {
    let pre = prepare(vec![target(1, true, false), target(2, true, false)], 5).await;
    pre.gh.set_delay(StdDuration::from_millis(100));
    pre.gh
        .respond_times(Q_BRANCHES, ResponseTemplate::new(401), 2);
    let r = pre.spawn();
    r.idle_after(0).await;
    // Both polls hit 401 with the first token; one re-read, then both retry.
    assert_eq!(r.gh_calls(), 2);
    assert_eq!(r.count(Q_BRANCHES), 4);
    assert_eq!(
        r.handle.auth(),
        GitHubAuth::SignedIn {
            login: "octo".into()
        }
    );
    assert!(!r
        .sink
        .events()
        .iter()
        .any(|e| matches!(e, CoreEvent::GitHubAuth(GitHubAuth::TokenRejected))));
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
    assert_eq!(r.statuses(2).last().unwrap().state, RepoGitHubState::Ok);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sign_out_clears_checks_and_open_prs() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    let r = pre.spawn();
    r.idle_after(0).await;
    let interest = GitHubInterest {
        history: Some(HistoryInterest {
            branch: "feat".into(),
            shas: vec![sha('c')],
        }),
        repo_details: true,
    };
    r.after(|r| r.handle.set_interest(RepoId(1), interest.clone()))
        .await;
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('c')]),
        Ok(BTreeMap::from([(sha('c'), ChecksState::Passed)]))
    );
    assert!(r.handle.open_prs(RepoId(1)).unwrap().is_some());

    let token = r.tmp.path().join("bin/token");
    fs::remove_file(&token).unwrap();
    r.after(|r| r.handle.check_again()).await;
    assert_eq!(r.handle.auth(), GitHubAuth::SignedOut);

    // Signed in again (maybe as another account); nothing new arrives yet.
    r.gh.respond(Q_CHECKS, ResponseTemplate::new(500));
    r.gh.respond(Q_OPEN, ResponseTemplate::new(500));
    fs::write(&token, "").unwrap();
    r.after(|r| r.handle.check_again()).await;
    assert!(matches!(r.handle.auth(), GitHubAuth::SignedIn { .. }));
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
    assert_eq!(r.handle.open_prs(RepoId(1)), Ok(None), "no old list");
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('c')]),
        Ok(BTreeMap::from([(sha('c'), ChecksState::None)])),
        "no old checks"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn account_switch_clears_checks_and_open_prs() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    let r = pre.spawn();
    r.idle_after(0).await;
    let interest = GitHubInterest {
        history: Some(HistoryInterest {
            branch: "feat".into(),
            shas: vec![sha('c')],
        }),
        repo_details: true,
    };
    r.after(|r| r.handle.set_interest(RepoId(1), interest.clone()))
        .await;
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('c')]),
        Ok(BTreeMap::from([(sha('c'), ChecksState::Passed)]))
    );
    assert!(r.handle.open_prs(RepoId(1)).unwrap().is_some());

    // Another account, signed in directly: nothing new arrives yet.
    r.gh.respond(
        Q_VIEWER,
        ok(json!({"viewer": {"login": "other"}, "rateLimit": rate(4990, 5000)})),
    );
    r.gh.respond(Q_CHECKS, ResponseTemplate::new(500));
    r.gh.respond(Q_OPEN, ResponseTemplate::new(500));
    r.after(|r| r.handle.check_again()).await;
    assert_eq!(
        r.handle.auth(),
        GitHubAuth::SignedIn {
            login: "other".into()
        }
    );
    assert_eq!(r.handle.open_prs(RepoId(1)), Ok(None), "no old list");
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('c')]),
        Ok(BTreeMap::from([(sha('c'), ChecksState::None)])),
        "no old checks"
    );

    // The new account's first list is published even if it equals the old one.
    let switched = r
        .sink
        .events()
        .iter()
        .rposition(|e| matches!(e, CoreEvent::GitHubAuth(GitHubAuth::SignedIn { login }) if login == "other"))
        .unwrap();
    r.gh.respond(Q_OPEN, open_prs_reply());
    r.advance(mins(5)).await;
    assert!(r.sink.events()[switched..]
        .iter()
        .any(|e| matches!(e, CoreEvent::OpenPrs { repo_id, .. } if *repo_id == RepoId(1))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sha_asked_before_sign_out_is_asked_again() {
    let (r, _) = one_repo(5, |_| {}).await;
    let bin = r.tmp.path().join("bin");
    fs::remove_file(bin.join("token")).unwrap();
    fs::write(bin.join("hold"), "").unwrap();
    // The auth check is held inside `gh`, so the user is still signed in when
    // the SHA is asked; the request waits behind the check and is dropped
    // once the check finds the user signed out.
    r.handle.check_again();
    wait_until("auth check running", || r.gh_calls() == 2).await;
    let e = r.epoch();
    assert_eq!(
        r.handle.commit_checks(RepoId(1), vec![sha('e')]),
        Ok(BTreeMap::from([(sha('e'), ChecksState::None)]))
    );
    fs::remove_file(bin.join("hold")).unwrap();
    r.idle_after(e).await;
    assert_eq!(r.handle.auth(), GitHubAuth::SignedOut);
    assert_eq!(r.count(Q_CHECKS), 0);

    fs::write(bin.join("token"), "").unwrap();
    r.after(|r| r.handle.check_again()).await;
    assert_eq!(r.statuses(1).last().unwrap().state, RepoGitHubState::Ok);
    r.handle.commit_checks(RepoId(1), vec![sha('e')]).unwrap();
    wait_until("checks fetched", || r.count(Q_CHECKS) == 1).await;
}

/// `target(1, ..)` whose `feat` tip moved to `sha('b')` (a new local commit).
fn target_feat_moved() -> PollTarget {
    let mut t = target(1, true, false);
    let data = t.data.as_mut().unwrap();
    data.local_branches
        .iter_mut()
        .find(|b| b.name == "feat")
        .unwrap()
        .tip_sha = sha('b');
    t
}

fn feat_merged(r: &Rig) -> bool {
    r.statuses(1).last().unwrap().branches["feat"].merged
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_commit_after_job_recomputes_merged_without_request() {
    let (r, _) = one_repo(5, |p| p.gh.respond(Q_BRANCHES, merged_reply())).await;
    assert!(feat_merged(&r));
    let requests = r.gh.requests().len();
    r.host.set_targets(vec![target_feat_moved()]);
    r.after(|r| r.job(JobKind::Other, false)).await;
    assert!(!feat_merged(&r), "new local commits: not merged any more");
    assert_eq!(r.gh.requests().len(), requests, "no GitHub request");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn snapshot_change_recomputes_merged() {
    let (r, _) = one_repo(5, |p| p.gh.respond(Q_BRANCHES, merged_reply())).await;
    assert!(feat_merged(&r));
    let events = r.statuses(1).len();
    // Same tips: no recompute is published.
    r.after(|r| r.jobs.send(GitSignal::Snapshot(RepoId(1))).unwrap())
        .await;
    assert_eq!(r.statuses(1).len(), events);
    r.host.set_targets(vec![target_feat_moved()]);
    r.after(|r| r.jobs.send(GitSignal::Snapshot(RepoId(1))).unwrap())
        .await;
    assert!(!feat_merged(&r));
    assert_eq!(r.count(Q_BRANCHES), 1);
}

/// A repo whose first scan is not done yet is polled as soon as its
/// snapshot arrives, not after the `FAST` retry.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_snapshot_polls_without_waiting_for_retry() {
    let mut pending = target(1, true, false);
    pending.data = None;
    let pre = prepare(vec![pending], 5).await;
    let r = pre.spawn();
    r.idle_after(0).await;
    assert_eq!(r.branch_requests("n"), 0, "no data yet: no poll");
    r.host.set_targets(vec![target(1, true, false)]);
    r.after(|r| r.jobs.send(GitSignal::Snapshot(RepoId(1))).unwrap())
        .await;
    assert_eq!(r.branch_requests("n"), 1, "polled on the snapshot");
}

/// `origin`'s URL says `o/n`, but the repo was renamed / transferred to
/// `new/n`: GitHub answers with the canonical owner, PR heads included.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renamed_origin_matches_canonical_head_repo() {
    let (r, _) = one_repo(5, |p| {
        p.gh.respond(
            Q_META,
            ok(
                json!({"repository": {"owner": {"login": "new"}, "name": "n",
                "defaultBranchRef": {"name": "main"}, "parent": null},
                "rateLimit": rate(4990, 5000)}),
            ),
        );
        let node = json!({
            "number": 7, "url": "https://github.com/new/n/pull/7", "title": "t",
            "state": "OPEN", "isDraft": false, "createdAt": "2026-11-19T10:00:00Z",
            "baseRefName": "main", "headRefOid": sha('a'),
            "headRepository": {"owner": {"login": "new"}, "name": "n"},
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "SUCCESS"}}}]}
        });
        p.gh.respond(
            Q_BRANCHES,
            ok(json!({"o": {"b0": {"nodes": [node]}}, "rateLimit": rate(4990, 5000)})),
        );
    })
    .await;
    let st = r.statuses(1).last().unwrap().clone();
    assert_eq!(st.repo.as_ref().unwrap().owner, "new");
    let feat = &st.branches["feat"];
    assert_eq!(feat.pr.as_ref().map(|p| p.number), Some(7));
    assert_eq!(feat.checks, ChecksState::Passed);

    let refs = vec![RemoteRef {
        remote: "origin".into(),
        name: "feat".into(),
    }];
    let got = tokio::time::timeout(GUARD, r.handle.branch_prs(RepoId(1), refs))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got["origin/feat"].as_ref().map(|p| p.number), Some(7));
}

fn open_prs_events(r: &Rig) -> Vec<OpenPrList> {
    r.sink
        .events()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::OpenPrs {
                repo_id: RepoId(1),
                list,
            } => Some(list),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_prs_emitted_only_on_change() {
    let pre = prepare(vec![target(1, true, true)], 5).await;
    let r = pre.spawn();
    r.idle_after(0).await;
    let interest = GitHubInterest {
        history: None,
        repo_details: true,
    };
    r.after(|r| r.handle.set_interest(RepoId(1), interest.clone()))
        .await;
    assert_eq!(open_prs_events(&r).len(), 1);

    r.advance(mins(5)).await;
    assert_eq!(r.count(Q_OPEN), 2);
    assert_eq!(open_prs_events(&r).len(), 1, "same list, no event");
    assert_eq!(
        r.handle.open_prs(RepoId(1)).unwrap().unwrap().fetched_at,
        r.now(),
        "the stored list is still refreshed"
    );

    // A network error: the stale flip is published.
    r.gh.respond_times(Q_OPEN, ResponseTemplate::new(500), 1);
    r.advance(mins(5)).await;
    let ev = open_prs_events(&r);
    assert_eq!(ev.len(), 2);
    assert!(ev[1].stale);

    // Back to the same PRs: stale true -> false is published.
    r.advance(mins(5)).await;
    let ev = open_prs_events(&r);
    assert_eq!(ev.len(), 3);
    assert!(!ev[2].stale);

    // A different list is published.
    r.gh.respond(Q_OPEN, open_prs_reply_login("octo2"));
    r.advance(mins(5)).await;
    assert_eq!(open_prs_events(&r).len(), 4);
}
