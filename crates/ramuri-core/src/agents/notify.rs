//! Agent notices: waiting agents about to lose a 1 h prompt cache, and
//! agents that just started waiting; each once per wait. Pure: the service
//! feeds it the derived list and the clock.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use super::{AgentInfo, AgentState, AgentTool, AgentWait, SUMMARY_MAX_CHARS};

/// Only sessions with this cache TTL are notified.
pub const NOTIFY_TTL_SECS: u32 = 3600;
/// A notice is due once this much cache (or less) is left.
pub const NOTIFY_CACHE_LEFT: Duration = Duration::minutes(10);

/// One wait of one session: `(session_id, state_since)`.
pub type WaitKey = (String, OffsetDateTime);

/// A waiting agent whose prompt cache is about to go cold.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CacheNotice {
    pub session_id: String,
    pub title: String,
    pub wait: Option<AgentWait>,
    /// Cache time left, rounded up to whole minutes.
    pub minutes_left: u32,
}

/// Claude sessions count only while their process runs; a Codex session's
/// `open` comes only from hooks, so it counts without it (a wait older than
/// the service start is never noticed by [`new_waits`]).
fn is_waiting(a: &AgentInfo) -> bool {
    (a.open || a.tool == AgentTool::Codex)
        && !a.closed
        && !a.hidden
        && matches!(
            a.state,
            AgentState::NeedsPermission | AgentState::AsksQuestion
        )
}

fn key(a: &AgentInfo) -> WaitKey {
    (a.session_id.clone(), a.state_since)
}

/// Notices due at `now`. Drops from `notified` the waits that ended, then
/// records each wait it returns a notice for, so a wait is noticed once.
pub fn due_notices(
    agents: &[AgentInfo],
    notified: &mut HashSet<WaitKey>,
    now: OffsetDateTime,
) -> Vec<CacheNotice> {
    let live: HashSet<WaitKey> = agents.iter().filter(|a| is_waiting(a)).map(key).collect();
    notified.retain(|k| live.contains(k));
    let mut out = Vec::new();
    for a in agents.iter().filter(|a| is_waiting(a)) {
        if a.cache_ttl_secs != Some(NOTIFY_TTL_SECS) {
            continue;
        }
        let Some(expires) = a.cache_expires_at else {
            continue;
        };
        let left = expires - now;
        if left <= Duration::ZERO || left > NOTIFY_CACHE_LEFT {
            continue;
        }
        if !notified.insert(key(a)) {
            continue;
        }
        let secs = left.whole_seconds();
        out.push(CacheNotice {
            session_id: a.session_id.clone(),
            title: a.title.clone(),
            wait: a.wait.clone(),
            minutes_left: ((secs + 59) / 60) as u32,
        });
    }
    out
}

/// One-line notification body, at most [`SUMMARY_MAX_CHARS`] characters.
pub fn notice_body(n: &CacheNotice) -> String {
    let head = format!("Cache expires in {}m", n.minutes_left);
    let text = match &n.wait {
        Some(AgentWait::Question { question, .. }) => {
            format!("{head} · needs your attention: {question}")
        }
        Some(AgentWait::Permission { tool, .. }) => format!("{head} · needs permission: {tool}"),
        None => head,
    };
    one_line(&text)
}

/// `text` on one line, at most [`SUMMARY_MAX_CHARS`] characters.
fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= SUMMARY_MAX_CHARS {
        return line;
    }
    let mut cut: String = line.chars().take(SUMMARY_MAX_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// An agent that just started waiting on the user (question or permission).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaitNotice {
    pub session_id: String,
    pub title: String,
    pub wait: Option<AgentWait>,
}

/// Waits that are new since the last call. Every live wait is recorded in
/// `seen`, so each wait is noticed once; waits that began before
/// `started_at` are recorded without a notice. A wait is forgotten only once
/// its session is listed in another state or with another `state_since`, so
/// a session briefly missing, closed or hidden is not noticed twice.
pub fn new_waits(
    agents: &[AgentInfo],
    seen: &mut HashSet<WaitKey>,
    started_at: OffsetDateTime,
) -> Vec<WaitNotice> {
    seen.retain(|(id, since)| {
        agents.iter().filter(|a| &a.session_id == id).all(|a| {
            a.state_since == *since
                && matches!(
                    a.state,
                    AgentState::NeedsPermission | AgentState::AsksQuestion
                )
        })
    });
    agents
        .iter()
        .filter(|a| is_waiting(a) && seen.insert(key(a)) && a.state_since >= started_at)
        .map(|a| WaitNotice {
            session_id: a.session_id.clone(),
            title: a.title.clone(),
            wait: a.wait.clone(),
        })
        .collect()
}

/// One-line notification body for a new wait.
pub fn wait_body(n: &WaitNotice) -> String {
    let text = match &n.wait {
        Some(AgentWait::Question { question, .. }) => format!("Needs your attention: {question}"),
        Some(AgentWait::Permission { tool, .. }) => format!("Needs permission: {tool}"),
        None => "Needs your attention".to_string(),
    };
    one_line(&text)
}
