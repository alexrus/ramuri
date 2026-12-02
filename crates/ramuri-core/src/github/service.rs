//! The GitHub service (spec 5: Polling): one task that owns the token, the
//! interests, the caches and the timers, next to Spec 4's auto-fetch.
//!
//! The task loops over one `select!`: the next due time on the injectable
//! [`Clock`], wake, selection and activity changes, finished git jobs and
//! published snapshots ([`GitSignal`]), handle commands and finished requests. Each request runs in a job task;
//! at most [`tuning::MAX_IN_FLIGHT`] jobs run at once and each makes its
//! requests one after another. Reads from [`GitHubHandle`] are sync and come
//! from state the task publishes.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

use time::OffsetDateTime;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::{AbortHandle, JoinSet};

use super::auth::{AuthProbe, Token};
use super::cache;
use super::cadence::{next_due, normal_interval, polled, wants_fast, RateGate};
use super::client::{GitHubClient, GqlError, API_URL};
use super::commit_checks::{CommitChecksCache, MAX_SHAS};
use super::model::{
    BranchGitHub, GitHubAuth, GitHubError, GitHubHealth, GitHubInterest, GitHubRepoStatus,
    HealthError, OpenPrList, PrState, RemotePr, RemoteRef, RepoGitHubState, RepoSlug,
};
use super::parse_github_remote;
use super::tuning;
use super::work::{check_auth, AuthDone, AuthReason, Kind, Meta, Outcome, RepoDone, RepoJob, Spec};
use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::runtime::activity::RepoActivityEntry;
use crate::runtime::clock::{BoxFuture, Clock};
use crate::runtime::events::{CoreEvent, EventSink, GitJobEvent, JobKind, JobPhase};
use crate::snapshot::RepoData;

/// One registered repo as the service sees it.
#[derive(Clone, Debug)]
pub struct PollTarget {
    pub id: RepoId,
    /// The current snapshot's data; `None` before the first scan.
    pub data: Option<RepoData>,
    pub active: bool,
    pub selected: bool,
}

/// What the service reads and calls. Production: a host over `Weak<Inner>`.
pub trait GitHubHost: Send + Sync + 'static {
    /// Every registered repo.
    fn targets(&self) -> Vec<PollTarget>;
    /// The repo whose GitHub data covers `id`: the parent of a child entry
    /// (a linked worktree, never a target), else `id` itself.
    fn poll_owner(&self, id: RepoId) -> RepoId {
        id
    }
    /// `Settings.auto_fetch_interval_min` (0 = Off).
    fn interval_min(&self) -> u32;
    fn env(&self) -> ProcEnv;
    /// Where `repos/<id>/github.json` lives.
    fn data_dir(&self) -> PathBuf;
    /// Remote name to URL; `None` when the repo is gone.
    fn remote_urls(&self, id: RepoId) -> BoxFuture<Option<BTreeMap<String, String>>>;
    /// Sets `merged` of every entry against the repo's current tips.
    fn apply_merged(
        &self,
        id: RepoId,
        branches: BTreeMap<String, BranchGitHub>,
    ) -> BoxFuture<BTreeMap<String, BranchGitHub>>;
}

/// What the core tells the service about git: a finished job, or a repo
/// whose snapshot was published (its local tips may have moved).
#[derive(Clone, Debug)]
pub enum GitSignal {
    Job(GitJobEvent),
    Snapshot(RepoId),
}

#[derive(Clone, Debug)]
pub struct GitHubConfig {
    pub api_url: String,
    pub request_timeout: Duration,
    pub gh_timeout: Duration,
}

impl Default for GitHubConfig {
    fn default() -> GitHubConfig {
        GitHubConfig {
            api_url: API_URL.to_string(),
            request_timeout: tuning::REQUEST_TIMEOUT,
            gh_timeout: tuning::GH_TIMEOUT,
        }
    }
}

/// Where the loop is, for tests: `idle` = nothing in flight and waiting in
/// `select!`; `wake_at` = its timer (`None` = none); `epoch` counts turns.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoopState {
    pub epoch: u64,
    pub idle: bool,
    pub wake_at: Option<OffsetDateTime>,
}

/// What the handle reads. Written only by the task.
struct Shared {
    auth: GitHubAuth,
    statuses: BTreeMap<RepoId, GitHubRepoStatus>,
    health: GitHubHealth,
    checks: HashMap<RepoId, CommitChecksCache>,
    /// SHAs the handle asked for that have no result yet.
    checks_asked: HashMap<RepoId, HashSet<String>>,
    open_prs: HashMap<RepoId, OpenPrList>,
    loop_state: LoopState,
}

impl Shared {
    /// `Ok` when GitHub data can exist for `id`.
    fn usable(&self, id: RepoId) -> Result<(), GitHubError> {
        if !matches!(self.auth, GitHubAuth::SignedIn { .. }) {
            return Err(GitHubError::SignedOut);
        }
        match self.statuses.get(&id).map(|s| &s.state) {
            Some(RepoGitHubState::NoGitHubRemote) => Err(GitHubError::NoGitHubRemote),
            Some(RepoGitHubState::Unavailable { .. }) => Err(GitHubError::RepoNotFound),
            Some(RepoGitHubState::SignedOut) => Err(GitHubError::SignedOut),
            _ => Ok(()),
        }
    }
}

enum Cmd {
    SetInterest(RepoId, GitHubInterest),
    ClearInterest(RepoId),
    CheckAgain,
    Poke,
    FetchShas(RepoId, Vec<String>),
    BranchPrs(RepoId, Vec<RemoteRef>, super::work::BranchPrsReply),
}

/// Control and read side of the running service.
#[derive(Clone)]
pub struct GitHubHandle {
    shared: Arc<RwLock<Shared>>,
    tx: mpsc::UnboundedSender<Cmd>,
    task: Arc<AbortHandle>,
}

impl GitHubHandle {
    fn read(&self) -> RwLockReadGuard<'_, Shared> {
        self.shared.read().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn auth(&self) -> GitHubAuth {
        self.read().auth.clone()
    }

    /// Every known status, by repo id.
    pub fn statuses(&self) -> Vec<GitHubRepoStatus> {
        self.read().statuses.values().cloned().collect()
    }

    pub fn health(&self) -> GitHubHealth {
        self.read().health.clone()
    }

    /// Cached checks per SHA (≤ 100); an unknown SHA is `None` and is
    /// fetched at once (a `CommitChecks` event follows).
    pub fn commit_checks(
        &self,
        id: RepoId,
        shas: Vec<String>,
    ) -> Result<BTreeMap<String, crate::providers::ChecksState>, GitHubError> {
        if shas.len() > MAX_SHAS {
            return Err(GitHubError::TooManyShas);
        }
        let mut out = BTreeMap::new();
        let mut unknown = Vec::new();
        {
            let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
            s.usable(id)?;
            for sha in shas {
                match s.checks.get(&id).and_then(|c| c.known(&sha)) {
                    Some(state) => {
                        out.insert(sha, state);
                    }
                    None => {
                        out.insert(sha.clone(), crate::providers::ChecksState::None);
                        if s.checks_asked.entry(id).or_default().insert(sha.clone()) {
                            unknown.push(sha);
                        }
                    }
                }
            }
        }
        if !unknown.is_empty() {
            self.send(Cmd::FetchShas(id, unknown));
        }
        Ok(out)
    }

    /// The cached open PR list; `None` before the first fetch.
    pub fn open_prs(&self, id: RepoId) -> Result<Option<OpenPrList>, GitHubError> {
        let s = self.read();
        s.usable(id)?;
        Ok(s.open_prs.get(&id).cloned())
    }

    /// Replaces the repo's interest. An empty interest clears it.
    pub fn set_interest(&self, id: RepoId, interest: GitHubInterest) {
        self.send(Cmd::SetInterest(id, interest));
    }

    pub fn clear_interest(&self, id: RepoId) {
        self.send(Cmd::ClearInterest(id));
    }

    /// Re-reads the token, then polls every polled repo.
    pub fn check_again(&self) {
        self.send(Cmd::CheckAgain);
    }

    /// Settings changed: re-evaluates the cadence.
    pub fn poke(&self) {
        self.send(Cmd::Poke);
    }

    /// PRs of remote branches, through the same in-flight limit as polls.
    pub async fn branch_prs(
        &self,
        id: RepoId,
        refs: Vec<RemoteRef>,
    ) -> Result<BTreeMap<String, Option<RemotePr>>, GitHubError> {
        if !matches!(self.read().auth, GitHubAuth::SignedIn { .. }) {
            return Err(GitHubError::SignedOut);
        }
        let (reply, rx) = oneshot::channel();
        self.send(Cmd::BranchPrs(id, refs, reply));
        rx.await.unwrap_or(Err(GitHubError::SignedOut))
    }

    /// Stops the service; running requests are dropped with it.
    pub fn stop(&self) {
        self.task.abort();
    }

    #[doc(hidden)]
    pub fn loop_state(&self) -> LoopState {
        self.read().loop_state
    }
}

pub struct GitHubService;

impl GitHubService {
    /// Spawns the service on the current tokio runtime. It publishes the
    /// cached statuses, then reads the token.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        cfg: GitHubConfig,
        host: Arc<dyn GitHubHost>,
        clock: Arc<dyn Clock>,
        sink: Arc<dyn EventSink>,
        wake: broadcast::Receiver<()>,
        selected: watch::Receiver<Option<RepoId>>,
        activity: broadcast::Receiver<RepoActivityEntry>,
        jobs: mpsc::UnboundedReceiver<GitSignal>,
    ) -> GitHubHandle {
        let health = GitHubHealth {
            last_success_at: None,
            last_error: None,
            paused_until: None,
        };
        let shared = Arc::new(RwLock::new(Shared {
            auth: GitHubAuth::Checking,
            statuses: BTreeMap::new(),
            health: health.clone(),
            checks: HashMap::new(),
            checks_asked: HashMap::new(),
            open_prs: HashMap::new(),
            loop_state: LoopState::default(),
        }));
        // A linked worktree's GitHub data lives under its parent.
        let initial = selected.borrow().map(|id| host.poll_owner(id));
        let (tx, rx) = mpsc::unbounded_channel();
        let svc = Service {
            client: GitHubClient::new(cfg.api_url.clone(), cfg.request_timeout),
            cfg,
            host,
            clock,
            sink,
            shared: shared.clone(),
            token: None,
            auth_known: false,
            token_gen: 0,
            gen_from_reread: false,
            auth_wanted: Some(AuthReason::Startup),
            auth_running: false,
            last_auth_check: None,
            gate: RateGate::default(),
            health,
            repos: HashMap::new(),
            selected: initial,
            pending: VecDeque::new(),
            jobs: JoinSet::new(),
            running: HashMap::new(),
            local: JoinSet::new(),
            local_ids: HashMap::new(),
        };
        let task = tokio::spawn(svc.run(wake, selected, activity, jobs, rx)).abort_handle();
        GitHubHandle {
            shared,
            tx,
            task: Arc::new(task),
        }
    }
}

/// Per-repo scheduling state.
#[derive(Default)]
struct RepoEntry {
    /// When the last poll started.
    last_poll: Option<OffsetDateTime>,
    /// Poll as soon as possible, whatever the timer says.
    force: bool,
    /// A poll job is running.
    polling: bool,
    /// No snapshot data yet: try again then.
    data_retry: Option<OffsetDateTime>,
    meta: Option<Meta>,
    push_fast_until: Option<OffsetDateTime>,
    interest: Option<GitHubInterest>,
    /// Local tips (of branches with a merged PR) `merged` was last
    /// recomputed for; `None` = not since the last status from GitHub.
    merged_tips: Option<BTreeMap<String, String>>,
    /// A local `merged` recompute is running.
    remerging: bool,
}

/// Work waiting for a free slot (polls are picked from the timers instead).
enum Pending {
    /// Interest SHAs to ask, plus `extra` ones the handle asked for.
    Checks(RepoId, Vec<String>),
    OpenPrs(RepoId),
    BranchPrs(RepoId, Vec<RemoteRef>, super::work::BranchPrsReply),
}

enum Running {
    Auth,
    Repo(RepoId, Kind),
}

enum Done {
    Auth(AuthReason, AuthDone),
    Repo(Box<RepoDone>),
}

/// A local `merged` recompute: `input` was the status's branches.
struct Remerged {
    id: RepoId,
    input: BTreeMap<String, BranchGitHub>,
    output: BTreeMap<String, BranchGitHub>,
}

struct Service {
    cfg: GitHubConfig,
    client: GitHubClient,
    host: Arc<dyn GitHubHost>,
    clock: Arc<dyn Clock>,
    sink: Arc<dyn EventSink>,
    shared: Arc<RwLock<Shared>>,
    token: Option<Token>,
    /// An auth check has finished at least once.
    auth_known: bool,
    /// Bumped each time a token is accepted. A 401 from an older token is ignored.
    token_gen: u64,
    /// The current token came from a re-read after a 401: its own 401 rejects it.
    gen_from_reread: bool,
    auth_wanted: Option<AuthReason>,
    auth_running: bool,
    last_auth_check: Option<OffsetDateTime>,
    gate: RateGate,
    health: GitHubHealth,
    repos: HashMap<RepoId, RepoEntry>,
    selected: Option<RepoId>,
    pending: VecDeque<Pending>,
    jobs: JoinSet<Done>,
    running: HashMap<tokio::task::Id, Running>,
    /// Local `merged` recomputes (no request; not counted as in flight).
    local: JoinSet<Remerged>,
    local_ids: HashMap<tokio::task::Id, RepoId>,
}

/// Next message; `None` once closed. Lagging only lost triggers.
async fn changed<T: Clone>(rx: &mut broadcast::Receiver<T>) -> Option<()> {
    match rx.recv().await {
        Ok(_) | Err(RecvError::Lagged(_)) => Some(()),
        Err(RecvError::Closed) => None,
    }
}

/// Equal for publishing purposes: everything but `fetched_at`.
fn same_status(a: &GitHubRepoStatus, b: &GitHubRepoStatus) -> bool {
    a.repo_id == b.repo_id
        && a.state == b.state
        && a.stale == b.stale
        && a.repo == b.repo
        && a.branches == b.branches
}

/// Equal for publishing purposes: everything but `fetched_at`.
fn same_open_prs(a: &OpenPrList, b: &OpenPrList) -> bool {
    a.stale == b.stale
        && a.viewer_login == b.viewer_login
        && a.prs == b.prs
        && a.truncated == b.truncated
}

fn plain_status(
    id: RepoId,
    state: RepoGitHubState,
    at: Option<OffsetDateTime>,
) -> GitHubRepoStatus {
    GitHubRepoStatus {
        repo_id: id,
        fetched_at: at,
        state,
        stale: false,
        repo: None,
        branches: BTreeMap::new(),
    }
}

fn std_to_time(d: Duration) -> time::Duration {
    time::Duration::try_from(d).unwrap_or(time::Duration::MAX)
}

fn earliest(a: Option<OffsetDateTime>, b: Option<OffsetDateTime>) -> Option<OffsetDateTime> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

impl Service {
    fn write(&self) -> RwLockWriteGuard<'_, Shared> {
        self.shared.write().unwrap_or_else(|e| e.into_inner())
    }

    fn read(&self) -> RwLockReadGuard<'_, Shared> {
        self.shared.read().unwrap_or_else(|e| e.into_inner())
    }

    fn signed_in(&self) -> bool {
        self.token.is_some() && matches!(self.read().auth, GitHubAuth::SignedIn { .. })
    }

    async fn run(
        mut self,
        mut wake: broadcast::Receiver<()>,
        mut selected: watch::Receiver<Option<RepoId>>,
        mut activity: broadcast::Receiver<RepoActivityEntry>,
        mut git_jobs: mpsc::UnboundedReceiver<GitSignal>,
        mut cmds: mpsc::UnboundedReceiver<Cmd>,
    ) {
        self.restore().await;
        let (mut wake_open, mut sel_open, mut act_open, mut jobs_open, mut cmds_open) =
            (true, true, true, true, true);
        let mut epoch = 0u64;
        loop {
            let now = self.clock.now();
            let targets = self.host.targets();
            self.housekeeping(&targets, now);
            self.remerge(&targets);
            self.spawn_ready(&targets, now);
            let wake_at = self.wake_at(&targets, now);
            self.write().loop_state = LoopState {
                epoch,
                idle: self.jobs.is_empty() && self.local.is_empty(),
                wake_at,
            };
            let sleep = match wake_at {
                Some(t) => self.clock.sleep_until(t),
                None => Box::pin(std::future::pending()),
            };
            tokio::select! {
                _ = sleep => {}
                r = wake.recv(), if wake_open => {
                    wake_open = !matches!(r, Err(RecvError::Closed));
                    if wake_open {
                        self.want_auth(AuthReason::Wake);
                    }
                }
                r = selected.changed(), if sel_open => {
                    sel_open = r.is_ok();
                    let sel = *selected.borrow_and_update();
                    self.on_select(sel);
                }
                r = changed(&mut activity), if act_open => act_open = r.is_some(),
                ev = git_jobs.recv(), if jobs_open => match ev {
                    Some(GitSignal::Job(ev)) => self.on_git_job(&ev),
                    // The turn compares the tips (see `remerge`).
                    Some(GitSignal::Snapshot(_)) => {}
                    None => jobs_open = false,
                },
                cmd = cmds.recv(), if cmds_open => match cmd {
                    Some(cmd) => self.on_cmd(cmd),
                    None => cmds_open = false,
                },
                Some(done) = self.jobs.join_next_with_id(), if !self.jobs.is_empty() => {
                    match done {
                        Ok((task, done)) => {
                            self.running.remove(&task);
                            match done {
                                Done::Auth(reason, d) => self.on_auth_done(reason, d),
                                Done::Repo(d) => self.on_repo_done(*d),
                            }
                        }
                        Err(err) => {
                            let r = self.running.remove(&err.id());
                            self.on_job_lost(r);
                        }
                    }
                }
                Some(done) = self.local.join_next_with_id(), if !self.local.is_empty() => {
                    match done {
                        Ok((task, m)) => {
                            self.local_ids.remove(&task);
                            self.on_remerged(m);
                        }
                        Err(err) => {
                            if let Some(id) = self.local_ids.remove(&err.id()) {
                                if let Some(e) = self.repos.get_mut(&id) {
                                    e.remerging = false;
                                }
                            }
                        }
                    }
                }
            }
            epoch += 1;
        }
    }

    // ---------- Startup ----------

    /// Publishes every cached status that still matches `origin`, with
    /// `merged` recomputed against the current tips.
    async fn restore(&mut self) {
        let dir = self.host.data_dir();
        for t in self.host.targets() {
            let Some(cached) = cache::load(&dir, t.id) else {
                continue;
            };
            let origin = self
                .host
                .remote_urls(t.id)
                .await
                .and_then(|u| u.get("origin").and_then(|url| parse_github_remote(url)));
            let Some(mut status) = cache::restore(cached, origin.as_ref()) else {
                continue;
            };
            status.repo_id = t.id;
            status.branches = self.host.apply_merged(t.id, status.branches).await;
            if let (Some(origin), Some(repo)) = (origin, status.repo.clone()) {
                self.repos.entry(t.id).or_default().meta = Some(Meta { origin, repo });
            }
            self.repos.entry(t.id).or_default().merged_tips = None;
            self.set_status(status);
        }
    }

    // ---------- Each turn ----------

    fn housekeeping(&mut self, targets: &[PollTarget], now: OffsetDateTime) {
        let ids: HashSet<RepoId> = targets.iter().map(|t| t.id).collect();
        self.repos.retain(|id, _| ids.contains(id));
        {
            let mut s = self.write();
            s.statuses.retain(|id, _| ids.contains(id));
            s.checks.retain(|id, _| ids.contains(id));
            s.checks_asked.retain(|id, _| ids.contains(id));
            s.open_prs.retain(|id, _| ids.contains(id));
        }
        if self.health.paused_until.is_some() && self.gate.paused(now).is_none() {
            self.health.paused_until = None;
            self.publish_health();
        }
        if self.auth_known && !self.signed_in() {
            for t in targets {
                self.set_status(plain_status(t.id, RepoGitHubState::SignedOut, None));
            }
        }
    }

    /// Recomputes `merged` locally (no request) for each `Ok` status whose
    /// branches with a merged PR moved their local tip since the last
    /// recompute: new local commits may un-merge a branch before any poll.
    fn remerge(&mut self, targets: &[PollTarget]) {
        for t in targets {
            let Some(data) = &t.data else {
                continue;
            };
            let branches = {
                let s = self.read();
                match s.statuses.get(&t.id) {
                    Some(st) if st.state == RepoGitHubState::Ok => st.branches.clone(),
                    _ => continue,
                }
            };
            let tips: BTreeMap<String, String> = branches
                .iter()
                .filter(|(_, b)| b.pr.as_ref().is_some_and(|p| p.state == PrState::Merged))
                .map(|(name, _)| {
                    let tip = data
                        .local_branches
                        .iter()
                        .find(|b| &b.name == name)
                        .map_or_else(String::new, |b| b.tip_sha.clone());
                    (name.clone(), tip)
                })
                .collect();
            if tips.is_empty() {
                continue;
            }
            let e = self.repos.entry(t.id).or_default();
            if e.remerging || e.merged_tips.as_ref() == Some(&tips) {
                continue;
            }
            e.merged_tips = Some(tips);
            e.remerging = true;
            let (host, id) = (self.host.clone(), t.id);
            let h = self.local.spawn(async move {
                let output = host.apply_merged(id, branches.clone()).await;
                Remerged {
                    id,
                    input: branches,
                    output,
                }
            });
            self.local_ids.insert(h.id(), id);
        }
    }

    fn free_slots(&self) -> usize {
        tuning::MAX_IN_FLIGHT.saturating_sub(self.jobs.len())
    }

    fn spawn_ready(&mut self, targets: &[PollTarget], now: OffsetDateTime) {
        // Not gated on `auth_known`: an offline startup (VIEWER failed) retries too.
        if !self.signed_in()
            && !self.auth_running
            && self.auth_wanted.is_none()
            && self.auth_recheck_at().is_some_and(|t| t <= now)
        {
            self.auth_wanted = Some(AuthReason::Recheck);
        }
        if self.gate.paused(now).is_some() {
            self.fail_branch_prs(GitHubError::Request {
                message: "Paused by GitHub's rate limit".into(),
            });
            return;
        }
        if self.auth_running {
            return;
        }
        if let Some(reason) = self.auth_wanted {
            if self.free_slots() > 0 {
                self.auth_wanted = None;
                self.auth_running = true;
                let job = check_auth(self.host.env(), self.cfg.gh_timeout, self.client.clone());
                let h = self
                    .jobs
                    .spawn(async move { Done::Auth(reason, job.await) });
                self.running.insert(h.id(), Running::Auth);
            }
            return;
        }
        if !self.signed_in() {
            self.fail_branch_prs(GitHubError::SignedOut);
            self.pending.clear();
            // Dropped SHA requests must be asked again once signed in.
            self.write().checks_asked.clear();
            return;
        }
        while self.free_slots() > 0 {
            let Some(p) = self.pending.pop_front() else {
                break;
            };
            match p {
                Pending::Checks(id, extra) => {
                    let shas = self.checks_to_ask(id, extra);
                    if !shas.is_empty() {
                        self.spawn_repo(id, Spec::Checks(shas));
                    }
                }
                Pending::OpenPrs(id) => self.spawn_repo(id, Spec::OpenPrs),
                Pending::BranchPrs(id, refs, reply) => {
                    self.spawn_repo(id, Spec::BranchPrs(refs, reply))
                }
            }
        }
        let (due, _) = self.plan(targets, now);
        for id in due {
            if self.free_slots() == 0 {
                break;
            }
            let Some(data) = targets
                .iter()
                .find(|t| t.id == id)
                .and_then(|t| t.data.clone())
            else {
                let e = self.repos.entry(id).or_default();
                e.data_retry = Some(now + tuning::FAST);
                continue;
            };
            let e = self.repos.entry(id).or_default();
            e.last_poll = Some(now);
            e.force = false;
            e.polling = true;
            e.data_retry = None;
            self.spawn_repo(id, Spec::Poll(Box::new(data)));
        }
    }

    /// Repos due now (selected first, then oldest `last_poll`) and the next
    /// future due time.
    fn plan(
        &mut self,
        targets: &[PollTarget],
        now: OffsetDateTime,
    ) -> (Vec<RepoId>, Option<OffsetDateTime>) {
        let interval = normal_interval(self.host.interval_min());
        let fast_allowed = self.gate.fast_allowed(now);
        let mut due = Vec::new();
        let mut next = None;
        for t in targets {
            let fast = self.wants_fast(t.id, now);
            let e = self.repos.entry(t.id).or_default();
            if e.polling || !(polled(t) || e.force) {
                continue;
            }
            if let Some(retry) = e.data_retry.filter(|r| now < *r) {
                next = earliest(next, Some(retry));
                continue;
            }
            let at = match (e.force, e.last_poll) {
                (false, Some(last)) => next_due(last, interval, fast, fast_allowed),
                _ => now,
            };
            if at <= now {
                due.push((self.selected != Some(t.id), e.last_poll, t.id));
            } else {
                next = earliest(next, Some(at));
            }
        }
        due.sort();
        (due.into_iter().map(|(_, _, id)| id).collect(), next)
    }

    fn wants_fast(&self, id: RepoId, now: OffsetDateTime) -> bool {
        let Some(e) = self.repos.get(&id) else {
            return false;
        };
        let s = self.read();
        let young = self.selected == Some(id)
            && e.interest
                .as_ref()
                .and_then(|i| i.history.as_ref())
                .zip(s.checks.get(&id))
                .is_some_and(|(h, c)| c.young_unfinished(&h.shas, now));
        let empty;
        let status = match s.statuses.get(&id) {
            Some(st) => st,
            None => {
                empty = plain_status(id, RepoGitHubState::Ok, None);
                &empty
            }
        };
        wants_fast(status, young, e.push_fast_until, now)
    }

    fn auth_recheck_at(&self) -> Option<OffsetDateTime> {
        self.last_auth_check.map(|t| t + tuning::AUTH_RECHECK)
    }

    fn wake_at(&mut self, targets: &[PollTarget], now: OffsetDateTime) -> Option<OffsetDateTime> {
        if let Some(until) = self.gate.paused(now) {
            return Some(until);
        }
        if self.auth_running || self.auth_wanted.is_some() {
            return None;
        }
        if !self.signed_in() {
            return self.auth_recheck_at();
        }
        let (_, next) = self.plan(targets, now);
        earliest(next, self.gate.low_until(now))
    }

    fn spawn_repo(&mut self, id: RepoId, spec: Spec) {
        let Some(token) = self.token.clone() else {
            return;
        };
        let kind = spec.kind();
        let job = RepoJob {
            client: self.client.clone(),
            token,
            token_gen: self.token_gen,
            host: self.host.clone(),
            clock: self.clock.clone(),
            id,
            meta: self.repos.get(&id).and_then(|e| e.meta.clone()),
        };
        let h = self
            .jobs
            .spawn(async move { Done::Repo(Box::new(job.run(spec).await)) });
        self.running.insert(h.id(), Running::Repo(id, kind));
    }

    /// The interest SHAs (if selected) plus `extra`, not final yet.
    fn checks_to_ask(&self, id: RepoId, extra: Vec<String>) -> Vec<String> {
        let mut shas: Vec<String> = self
            .repos
            .get(&id)
            .filter(|_| self.selected == Some(id))
            .and_then(|e| e.interest.as_ref())
            .and_then(|i| i.history.as_ref())
            .map(|h| h.shas.clone())
            .unwrap_or_default();
        for s in extra {
            if !shas.contains(&s) {
                shas.push(s);
            }
        }
        match self.read().checks.get(&id) {
            Some(c) => c.to_ask(&shas),
            None => shas,
        }
    }

    fn fail_branch_prs(&mut self, e: GitHubError) {
        let pending = std::mem::take(&mut self.pending);
        for p in pending {
            match p {
                Pending::BranchPrs(_, _, reply) => {
                    let _ = reply.send(Err(e.clone()));
                }
                p => self.pending.push_back(p),
            }
        }
    }

    // ---------- Inputs ----------

    fn want_auth(&mut self, reason: AuthReason) {
        if self.auth_wanted.is_none() {
            self.auth_wanted = Some(reason);
        }
    }

    fn force_polled(&mut self) {
        for t in self.host.targets() {
            if polled(&t) {
                self.repos.entry(t.id).or_default().force = true;
            }
        }
    }

    fn on_select(&mut self, sel: Option<RepoId>) {
        // A linked worktree's GitHub data (and the UI's interest) lives under
        // its parent, so the selection is the poll owner.
        self.selected = sel.map(|id| self.host.poll_owner(id));
        let Some(owner) = self.selected else {
            return;
        };
        let now = self.clock.now();
        let fetched = self.read().statuses.get(&owner).and_then(|s| s.fetched_at);
        let stale = fetched.is_none_or(|f| now - f > std_to_time(tuning::SELECT_STALE));
        if stale {
            self.repos.entry(owner).or_default().force = true;
        } else {
            self.queue_interest(owner);
        }
    }

    fn on_git_job(&mut self, ev: &GitJobEvent) {
        let JobPhase::Finished {
            exit_code: Some(0),
            cancelled: false,
        } = ev.phase
        else {
            return;
        };
        let now = self.clock.now();
        // A push from a linked worktree refreshes its parent's data.
        let owner = self.host.poll_owner(ev.repo_id);
        let e = self.repos.entry(owner).or_default();
        match ev.kind {
            JobKind::Push => {
                e.force = true;
                e.push_fast_until = Some(now + tuning::AFTER_PUSH_FAST);
            }
            JobKind::Fetch if !ev.auto => e.force = true,
            _ => {}
        }
    }

    fn on_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::SetInterest(id, i) if i.history.is_some() || i.repo_details => {
                self.repos.entry(id).or_default().interest = Some(i);
                self.queue_interest(id);
            }
            Cmd::SetInterest(id, _) | Cmd::ClearInterest(id) => {
                if let Some(e) = self.repos.get_mut(&id) {
                    e.interest = None;
                }
                self.pending.retain(|p| match p {
                    Pending::Checks(pid, extra) => *pid != id || !extra.is_empty(),
                    Pending::OpenPrs(pid) => *pid != id,
                    Pending::BranchPrs(..) => true,
                });
            }
            Cmd::CheckAgain => self.want_auth(AuthReason::CheckAgain),
            Cmd::Poke => {}
            Cmd::FetchShas(id, shas) => self.queue_checks(id, shas),
            Cmd::BranchPrs(id, refs, reply) => {
                self.pending.push_back(Pending::BranchPrs(id, refs, reply))
            }
        }
    }

    /// Queues the selected repo's interest work.
    fn queue_interest(&mut self, id: RepoId) {
        if self.selected != Some(id) {
            return;
        }
        let Some(i) = self.repos.get(&id).and_then(|e| e.interest.clone()) else {
            return;
        };
        if i.history.is_some() {
            self.queue_checks(id, Vec::new());
        }
        if i.repo_details
            && !self
                .pending
                .iter()
                .any(|p| matches!(p, Pending::OpenPrs(p) if *p == id))
        {
            self.pending.push_back(Pending::OpenPrs(id));
        }
    }

    fn queue_checks(&mut self, id: RepoId, shas: Vec<String>) {
        for p in self.pending.iter_mut() {
            if let Pending::Checks(pid, extra) = p {
                if *pid == id {
                    extra.extend(shas);
                    return;
                }
            }
        }
        self.pending.push_back(Pending::Checks(id, shas));
    }

    // ---------- Results ----------

    /// Publishes a local recompute unless a newer status replaced its input.
    fn on_remerged(&mut self, m: Remerged) {
        if let Some(e) = self.repos.get_mut(&m.id) {
            e.remerging = false;
        }
        let current = self.read().statuses.get(&m.id).cloned();
        if let Some(mut status) = current {
            if status.state == RepoGitHubState::Ok && status.branches == m.input {
                status.branches = m.output;
                self.set_status(status);
            }
        }
    }

    fn on_job_lost(&mut self, r: Option<Running>) {
        match r {
            Some(Running::Auth) => {
                self.auth_running = false;
                self.last_auth_check = Some(self.clock.now());
            }
            Some(Running::Repo(id, Kind::Poll)) => {
                if let Some(e) = self.repos.get_mut(&id) {
                    e.polling = false;
                }
            }
            _ => {}
        }
    }

    fn on_auth_done(&mut self, reason: AuthReason, done: AuthDone) {
        let now = self.clock.now();
        self.auth_running = false;
        self.last_auth_check = Some(now);
        let was_signed_in = self.signed_in();
        match done {
            AuthDone::Probe(AuthProbe::GhMissing) => self.set_auth(GitHubAuth::GhMissing),
            AuthDone::Probe(AuthProbe::SignedOut) => self.set_auth(GitHubAuth::SignedOut),
            AuthDone::Viewer(Ok((login, token, rate))) => {
                if let Some(r) = rate {
                    self.gate.observe(&r);
                }
                self.token = Some(token);
                self.token_gen += 1;
                self.gen_from_reread = reason == AuthReason::Reread;
                self.set_auth(GitHubAuth::SignedIn { login });
                if reason != AuthReason::Reread || !was_signed_in {
                    self.force_polled();
                }
            }
            AuthDone::Viewer(Err(GqlError::Unauthorized)) => {
                if reason == AuthReason::Reread {
                    self.set_auth(GitHubAuth::TokenRejected);
                } else {
                    self.want_auth(AuthReason::Reread);
                }
            }
            AuthDone::Viewer(Err(
                e @ (GqlError::SecondaryLimit { .. } | GqlError::Exhausted { .. }),
            )) => {
                self.on_rate_error(&e, now);
                self.want_auth(reason);
            }
            AuthDone::Viewer(Err(e)) => self.record_error(&e, now),
        }
    }

    /// A 401 from a repo job. Only a 401 from the current token counts, and
    /// not while a new token is being read: concurrent or late 401s of an
    /// older token only retry their poll.
    fn on_unauthorized(&mut self, token_gen: u64, retry: Option<RepoId>) {
        if let Some(id) = retry {
            self.repos.entry(id).or_default().force = true;
        }
        let current = token_gen == self.token_gen && self.signed_in();
        if !current || self.auth_running || self.auth_wanted.is_some() {
            return;
        }
        if self.gen_from_reread {
            self.set_auth(GitHubAuth::TokenRejected);
        } else {
            self.want_auth(AuthReason::Reread);
        }
    }

    fn on_repo_done(&mut self, d: RepoDone) {
        let now = self.clock.now();
        let id = d.id;
        let token_gen = d.token_gen;
        if token_gen == self.token_gen && !matches!(d.outcome, Outcome::Failed { .. }) {
            // The current token works: a later 401 gets its re-read again.
            self.gen_from_reread = false;
        }
        if let Some(e) = self.repos.get_mut(&id) {
            if d.kind == Kind::Poll {
                e.polling = false;
                // The poll's `merged` may predate the current tips.
                e.merged_tips = None;
            }
            if let Some(m) = d.meta {
                e.meta = Some(m);
            }
        }
        if let Some(r) = &d.rate {
            self.gate.observe(r);
        }
        if d.kind == Kind::Checks {
            // Asked SHAs may be asked again once this answer is in.
            self.write().checks_asked.remove(&id);
        }
        // Data of an earlier sign-in (maybe another account) is not kept.
        let current = token_gen == self.token_gen && self.signed_in();
        if !current && matches!(d.outcome, Outcome::Checks(_) | Outcome::OpenPrs(_)) {
            return;
        }
        match d.outcome {
            Outcome::Gone => {}
            Outcome::NoRemote => {
                self.set_status(plain_status(id, RepoGitHubState::NoGitHubRemote, Some(now)));
            }
            Outcome::Failed { error, origin } => {
                self.on_failure(id, d.kind, token_gen, error, origin, now)
            }
            Outcome::Branches(branches) => {
                self.on_success(now);
                let Some(meta) = self.repos.get(&id).and_then(|e| e.meta.clone()) else {
                    return;
                };
                let status = GitHubRepoStatus {
                    repo_id: id,
                    fetched_at: Some(now),
                    state: RepoGitHubState::Ok,
                    stale: false,
                    repo: Some(meta.repo.clone()),
                    branches,
                };
                let _ = cache::save(&self.host.data_dir(), id, &meta.origin, &status);
                self.set_status(status);
                self.queue_interest(id);
            }
            Outcome::Checks(results) => {
                self.on_success(now);
                let changes = self.write().checks.entry(id).or_default().merge(&results);
                if !changes.is_empty() {
                    self.sink.emit(CoreEvent::CommitChecks {
                        repo_id: id,
                        changes,
                    });
                }
            }
            Outcome::OpenPrs(list) => {
                self.on_success(now);
                let old = self.write().open_prs.insert(id, list.clone());
                if !old.is_some_and(|o| same_open_prs(&o, &list)) {
                    self.sink.emit(CoreEvent::OpenPrs { repo_id: id, list });
                }
            }
            Outcome::BranchPrs => self.on_success(now),
        }
    }

    fn on_failure(
        &mut self,
        id: RepoId,
        kind: Kind,
        token_gen: u64,
        error: GqlError,
        origin: Option<RepoSlug>,
        now: OffsetDateTime,
    ) {
        match &error {
            GqlError::Network(_) | GqlError::Server(_) | GqlError::Timeout | GqlError::Query(_) => {
                self.record_error(&error, now);
                self.on_soft_failure(id, kind);
            }
            // A fork's parent that is private or gone: lasting and per repo, so
            // it is not a health error (like the Unavailable arm below).
            GqlError::NotFound { .. } if kind == Kind::OpenPrs => {
                self.on_soft_failure(id, kind);
            }
            GqlError::NotFound { .. } => {
                let name = origin.map_or_else(String::new, |o| format!("{}/{}", o.owner, o.name));
                let repo = self
                    .repos
                    .get(&id)
                    .and_then(|e| e.meta.as_ref())
                    .map(|m| m.repo.clone());
                let mut status = plain_status(
                    id,
                    RepoGitHubState::Unavailable {
                        message: format!("Can't access {name}"),
                    },
                    Some(now),
                );
                status.repo = repo;
                self.set_status(status);
            }
            GqlError::Unauthorized => {
                self.on_unauthorized(token_gen, (kind == Kind::Poll).then_some(id));
            }
            GqlError::SecondaryLimit { .. } | GqlError::Exhausted { .. } => {
                self.on_rate_error(&error, now);
                if kind == Kind::Poll {
                    self.repos.entry(id).or_default().force = true;
                }
            }
        }
    }

    /// Keeps the repo's data but marks it stale: the poll status, or an
    /// existing open-PR list (emitted again).
    fn on_soft_failure(&mut self, id: RepoId, kind: Kind) {
        match kind {
            Kind::Poll => {
                let old = self.read().statuses.get(&id).cloned();
                if let Some(mut s) = old {
                    s.stale = true;
                    self.set_status(s);
                }
            }
            Kind::OpenPrs => {
                let list = self.write().open_prs.get_mut(&id).and_then(|l| {
                    (!l.stale).then(|| {
                        l.stale = true;
                        l.clone()
                    })
                });
                if let Some(list) = list {
                    self.sink.emit(CoreEvent::OpenPrs { repo_id: id, list });
                }
            }
            _ => {}
        }
    }

    fn on_rate_error(&mut self, e: &GqlError, now: OffsetDateTime) {
        let until = match e {
            GqlError::SecondaryLimit { retry_after } => now + *retry_after,
            GqlError::Exhausted { reset_at } => *reset_at,
            _ => return,
        };
        self.gate.pause_until(until);
        self.health.paused_until = self.gate.paused(now);
        self.publish_health();
    }

    fn on_success(&mut self, now: OffsetDateTime) {
        self.health.last_success_at = Some(now);
        self.health.last_error = None;
        self.publish_health();
    }

    fn record_error(&mut self, e: &GqlError, now: OffsetDateTime) {
        self.health.last_error = Some(HealthError {
            reason: e.to_string(),
            at: now,
        });
        self.publish_health();
    }

    // ---------- Publishing ----------

    fn set_auth(&mut self, auth: GitHubAuth) {
        let first = !self.auth_known;
        self.auth_known = true;
        if !matches!(auth, GitHubAuth::SignedIn { .. }) {
            self.token = None;
        }
        let (changed, account_changed) = {
            let mut s = self.write();
            let changed = s.auth != auth;
            let account_changed = matches!(
                (&s.auth, &auth),
                (GitHubAuth::SignedIn { login: a }, GitHubAuth::SignedIn { login: b }) if a != b
            );
            s.auth = auth.clone();
            (changed, account_changed)
        };
        if first || changed {
            self.sink.emit(CoreEvent::GitHubAuth(auth));
        }
        if !self.signed_in() || account_changed {
            {
                // Checks and open PRs belong to the signed-in account.
                let mut s = self.write();
                s.checks.clear();
                s.checks_asked.clear();
                s.open_prs.clear();
            }
        }
        if !self.signed_in() {
            for t in self.host.targets() {
                self.set_status(plain_status(t.id, RepoGitHubState::SignedOut, None));
            }
        }
    }

    /// Stores `status`; emits it when it differs from the last one ignoring `fetched_at`.
    fn set_status(&mut self, status: GitHubRepoStatus) {
        let emit = {
            let mut s = self.write();
            let emit = s
                .statuses
                .get(&status.repo_id)
                .is_none_or(|old| !same_status(old, &status));
            s.statuses.insert(status.repo_id, status.clone());
            emit
        };
        if emit {
            self.sink.emit(CoreEvent::GitHubStatus(status));
        }
    }

    fn publish_health(&mut self) {
        let changed = {
            let mut s = self.write();
            let changed = s.health != self.health;
            s.health = self.health.clone();
            changed
        };
        if changed {
            self.sink.emit(CoreEvent::GitHubHealth(self.health.clone()));
        }
    }
}
