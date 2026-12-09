use std::collections::HashSet;
use std::path::PathBuf;

use ramuri_core::agents::notify::{
    due_notices, new_waits, notice_body, wait_body, CacheNotice, WaitKey, WaitNotice,
};
use ramuri_core::agents::{AgentInfo, AgentState, AgentTool, AgentWait};
use ramuri_core::RepoId;
use time::{Duration, OffsetDateTime};

fn now() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn question(q: &str) -> AgentWait {
    AgentWait::Question {
        question: q.to_string(),
        options: vec![],
    }
}

/// A session waiting with a question since `since`, `left` of cache left.
fn ag(state: AgentState, ttl: Option<u32>, left: Duration, since: OffsetDateTime) -> AgentInfo {
    AgentInfo {
        session_id: "s1".to_string(),
        repo_id: RepoId(1),
        cwd: PathBuf::from("/r"),
        title: "Fix login".to_string(),
        state,
        wait: Some(question("Which approach?")),
        may_need_you: false,
        hooks_active: true,
        closed: false,
        open: true,
        stale: false,
        entrypoint: None,
        git_branch: None,
        state_since: since,
        cache_expires_at: Some(now() + left),
        cache_ttl_secs: ttl,
        last_entry_at: None,
        hidden: false,
        background_agents: 0,
        background_commands: 0,
        waiting_for_background: false,
        subagents_changed_at: None,
        model: None,
        permission_mode: None,
        context_tokens: None,
        context_window: None,
        auto_compact_at: None,
        tool: AgentTool::Claude,
        home_dir: PathBuf::from("/h/.claude"),
    }
}

fn waiting(left: Duration) -> AgentInfo {
    ag(
        AgentState::AsksQuestion,
        Some(3600),
        left,
        now() - Duration::minutes(40),
    )
}

fn run(agents: &[AgentInfo], set: &mut HashSet<WaitKey>) -> Vec<CacheNotice> {
    due_notices(agents, set, now())
}

#[test]
fn due_when_ttl_1h_waiting_and_10m_left() {
    let mut set = HashSet::new();
    let out = run(&[waiting(Duration::minutes(10))], &mut set);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].session_id, "s1");
    assert_eq!(out[0].title, "Fix login");
    assert_eq!(out[0].minutes_left, 10);
    assert_eq!(out[0].wait, Some(question("Which approach?")));
}

#[test]
fn no_notice_when_hidden() {
    let mut set = HashSet::new();
    let mut a = waiting(Duration::minutes(8));
    a.hidden = true;
    assert!(run(&[a], &mut set).is_empty());
    assert!(set.is_empty());
}

#[test]
fn not_due_above_threshold() {
    let mut set = HashSet::new();
    let a = waiting(Duration::minutes(10) + Duration::seconds(1));
    assert!(run(&[a], &mut set).is_empty());
}

#[test]
fn ttl_5m_and_none_never_notify() {
    let mut set = HashSet::new();
    let since = now() - Duration::minutes(3);
    let five = ag(
        AgentState::AsksQuestion,
        Some(300),
        Duration::minutes(2),
        since,
    );
    let none = ag(AgentState::AsksQuestion, None, Duration::minutes(2), since);
    assert!(run(&[five, none], &mut set).is_empty());
}

#[test]
fn only_waiting_states() {
    let since = now() - Duration::minutes(40);
    let left = Duration::minutes(5);
    for state in [AgentState::Working, AgentState::Done] {
        let mut set = HashSet::new();
        assert!(run(&[ag(state, Some(3600), left, since)], &mut set).is_empty());
    }
    let mut closed = ag(AgentState::AsksQuestion, Some(3600), left, since);
    closed.closed = true;
    assert!(run(&[closed], &mut HashSet::new()).is_empty());
    let perm = ag(AgentState::NeedsPermission, Some(3600), left, since);
    assert_eq!(run(&[perm], &mut HashSet::new()).len(), 1);
}

#[test]
fn cold_cache_never_notifies() {
    let mut set = HashSet::new();
    assert!(run(&[waiting(Duration::seconds(-1))], &mut set).is_empty());
    assert!(run(&[waiting(Duration::ZERO)], &mut set).is_empty());
}

#[test]
fn inside_window_at_wait_start_notifies_once() {
    let mut set = HashSet::new();
    let a = waiting(Duration::minutes(3));
    let first = run(std::slice::from_ref(&a), &mut set);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].minutes_left, 3);
    assert!(run(&[a], &mut set).is_empty());
}

#[test]
fn minutes_left_rounds_up() {
    let mut set = HashSet::new();
    let out = run(&[waiting(Duration::seconds(9 * 60 + 30))], &mut set);
    assert_eq!(out[0].minutes_left, 10);
}

#[test]
fn new_wait_notifies_again() {
    let mut set = HashSet::new();
    let a = waiting(Duration::minutes(5));
    assert_eq!(run(std::slice::from_ref(&a), &mut set).len(), 1);
    let mut again = a;
    again.state_since = now() - Duration::minutes(1);
    assert_eq!(run(&[again], &mut set).len(), 1);
}

#[test]
fn key_pruned_when_wait_ends() {
    let mut set = HashSet::new();
    let a = waiting(Duration::minutes(5));
    run(std::slice::from_ref(&a), &mut set);
    assert_eq!(set.len(), 1);
    let mut working = a;
    working.state = AgentState::Working;
    run(&[working], &mut set);
    assert!(set.is_empty());
}

fn notice(wait: Option<AgentWait>) -> CacheNotice {
    CacheNotice {
        session_id: "s1".to_string(),
        title: "Fix login".to_string(),
        wait,
        minutes_left: 10,
    }
}

#[test]
fn body_formats() {
    assert_eq!(
        notice_body(&notice(Some(question("Which approach?")))),
        "Cache expires in 10m · needs your attention: Which approach?"
    );
    let perm = AgentWait::Permission {
        tool: "Bash".to_string(),
        input: "rm -rf target".to_string(),
    };
    assert_eq!(
        notice_body(&notice(Some(perm))),
        "Cache expires in 10m · needs permission: Bash"
    );
    assert_eq!(notice_body(&notice(None)), "Cache expires in 10m");
}

#[test]
fn body_one_line_truncated() {
    assert_eq!(
        notice_body(&notice(Some(question("a\nb  c")))),
        "Cache expires in 10m · needs your attention: a b c"
    );
    let long = notice_body(&notice(Some(question(&"x".repeat(500)))));
    assert_eq!(long.chars().count(), 160);
    assert!(long.ends_with('…'));
}

#[test]
fn notices_skip_dead_process() {
    let dead = AgentInfo {
        open: false,
        ..waiting(Duration::minutes(5))
    };
    assert!(run(&[dead], &mut HashSet::new()).is_empty());
}

/// Service start time used by the new-wait tests.
fn started() -> OffsetDateTime {
    now() - Duration::hours(1)
}

fn new_wait(since: OffsetDateTime) -> AgentInfo {
    ag(
        AgentState::AsksQuestion,
        Some(3600),
        Duration::minutes(30),
        since,
    )
}

#[test]
fn new_wait_noticed_once() {
    let mut seen = HashSet::new();
    let a = new_wait(now() - Duration::minutes(1));
    let out = new_waits(std::slice::from_ref(&a), &mut seen, started());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].session_id, "s1");
    assert_eq!(out[0].title, "Fix login");
    assert_eq!(out[0].wait, Some(question("Which approach?")));
    assert!(new_waits(&[a], &mut seen, started()).is_empty());
}

#[test]
fn wait_before_start_not_noticed() {
    let mut seen = HashSet::new();
    let a = new_wait(started() - Duration::minutes(1));
    assert!(new_waits(std::slice::from_ref(&a), &mut seen, started()).is_empty());
    assert!(new_waits(&[a], &mut seen, started()).is_empty());
}

#[test]
fn new_wait_after_answer_noticed_again() {
    let mut seen = HashSet::new();
    let first = new_wait(now() - Duration::minutes(5));
    assert_eq!(new_waits(&[first], &mut seen, started()).len(), 1);
    let working = ag(
        AgentState::Working,
        Some(3600),
        Duration::minutes(30),
        now() - Duration::minutes(2),
    );
    assert!(new_waits(&[working], &mut seen, started()).is_empty());
    let again = new_wait(now() - Duration::minutes(1));
    assert_eq!(new_waits(&[again], &mut seen, started()).len(), 1);
}

#[test]
fn permission_wait_noticed() {
    let a = ag(
        AgentState::NeedsPermission,
        Some(3600),
        Duration::minutes(30),
        now(),
    );
    assert_eq!(new_waits(&[a], &mut HashSet::new(), started()).len(), 1);
}

#[test]
fn hidden_or_closed_wait_not_noticed() {
    let hidden = AgentInfo {
        hidden: true,
        ..new_wait(now())
    };
    let closed = AgentInfo {
        closed: true,
        ..new_wait(now())
    };
    assert!(new_waits(&[hidden], &mut HashSet::new(), started()).is_empty());
    assert!(new_waits(&[closed], &mut HashSet::new(), started()).is_empty());
}

#[test]
fn wait_notice_ignores_cache_ttl() {
    for ttl in [Some(300), None] {
        let a = ag(AgentState::AsksQuestion, ttl, Duration::minutes(3), now());
        assert_eq!(new_waits(&[a], &mut HashSet::new(), started()).len(), 1);
    }
}

fn wn(wait: Option<AgentWait>) -> WaitNotice {
    WaitNotice {
        session_id: "s1".to_string(),
        title: "Fix login".to_string(),
        wait,
    }
}

#[test]
fn wait_body_text() {
    assert_eq!(
        wait_body(&wn(Some(question("Which approach?")))),
        "Needs your attention: Which approach?"
    );
    let perm = AgentWait::Permission {
        tool: "Bash".to_string(),
        input: "ls".to_string(),
    };
    assert_eq!(wait_body(&wn(Some(perm))), "Needs permission: Bash");
    assert_eq!(wait_body(&wn(None)), "Needs your attention");
    assert_eq!(
        wait_body(&wn(Some(question("a\nb  c")))),
        "Needs your attention: a b c"
    );
    let long = wait_body(&wn(Some(question(&"x".repeat(500)))));
    assert_eq!(long.chars().count(), 160);
    assert!(long.ends_with('…'));
}

#[test]
fn flicker_does_not_renotify_same_wait() {
    let mut seen = HashSet::new();
    let a = new_wait(now() - Duration::minutes(1));
    assert_eq!(
        new_waits(std::slice::from_ref(&a), &mut seen, started()).len(),
        1
    );
    let gone = AgentInfo {
        open: false,
        ..a.clone()
    };
    assert!(new_waits(&[gone], &mut seen, started()).is_empty());
    assert!(new_waits(&[], &mut seen, started()).is_empty());
    assert!(
        new_waits(&[a], &mut seen, started()).is_empty(),
        "same wait after flicker"
    );
}

#[test]
fn codex_wait_noticed_without_open() {
    let codex = AgentInfo {
        open: false,
        tool: AgentTool::Codex,
        home_dir: PathBuf::from("/h/.codex"),
        ..new_wait(now())
    };
    assert_eq!(new_waits(&[codex], &mut HashSet::new(), started()).len(), 1);
    let claude = AgentInfo {
        open: false,
        ..new_wait(now())
    };
    assert!(new_waits(&[claude], &mut HashSet::new(), started()).is_empty());
}
