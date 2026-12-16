//! Subagent files Claude Code writes next to a session: `agent-<id>.meta.json`
//! and the `agent-<id>.jsonl` transcript. Pure parsing, no I/O.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::transcript::{tool_target, tool_text, SubagentLaunch, TranscriptView};
use super::{AgentEvent, AgentEventKind, SubagentInfo, SubagentState, STALE_AFTER};

/// Finished steps kept in [`SubagentSummary::recent`].
pub const RECENT_STEPS: usize = 3;
/// Most start times kept in [`SubagentSummary::step_times`].
const STEP_TIMES_LIMIT: usize = 200;

/// What `agent-<id>.meta.json` says about a subagent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentMeta {
    pub agent_type: Option<String>,
    pub description: Option<String>,
    pub model: Option<String>,
    /// The launching `tool_use` id in the parent transcript.
    pub tool_use_id: Option<String>,
    /// `requestShape == "background"`; `None` when the shape is absent.
    pub background: Option<bool>,
    pub finished: bool,
}

/// Parses a meta file; `None` when it is no JSON object.
pub fn parse_meta(bytes: &[u8]) -> Option<SubagentMeta> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    if !v.is_object() {
        return None;
    }
    let text = |k: &str| v[k].as_str().map(str::to_string);
    Some(SubagentMeta {
        agent_type: text("agentType"),
        description: text("description"),
        model: text("model"),
        tool_use_id: text("toolUseId"),
        background: v["requestShape"].as_str().map(|s| s == "background"),
        finished: v["finished"].as_bool().unwrap_or(false),
    })
}

/// Progress of one subagent, derived from its transcript.
#[derive(Default, Clone)]
pub struct SubagentSummary {
    pub first_at: Option<OffsetDateTime>,
    pub last_at: Option<OffsetDateTime>,
    /// Tool uses seen.
    pub steps: u32,
    /// Start of every step, oldest first, at most 200.
    pub step_times: Vec<OffsetDateTime>,
    /// Newest step still awaiting its result.
    pub current: Option<AgentEvent>,
    /// Finished steps, newest first, at most [`RECENT_STEPS`].
    pub recent: Vec<AgentEvent>,
    /// Pending steps (tool use id, event), oldest first; `current` is the last.
    pending: Vec<(String, AgentEvent)>,
    /// Every tool use id seen, to drop streamed repeats.
    seen: Vec<String>,
}

impl SubagentSummary {
    /// Feeds one transcript line; lines that do not parse are ignored.
    pub fn apply_line(&mut self, line: &str) {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let at = entry["timestamp"]
            .as_str()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok());
        if let Some(at) = at {
            self.first_at.get_or_insert(at);
            self.last_at = Some(at);
        }
        let Some(blocks) = entry["message"]["content"].as_array() else {
            return;
        };
        match entry["type"].as_str() {
            Some("assistant") => {
                let at = at.unwrap_or(OffsetDateTime::UNIX_EPOCH);
                for b in blocks.iter().filter(|b| b["type"] == "tool_use") {
                    self.add_tool(b, at);
                }
            }
            Some("user") => {
                for id in blocks
                    .iter()
                    .filter(|b| b["type"] == "tool_result")
                    .filter_map(|b| b["tool_use_id"].as_str())
                {
                    self.close_tool(id);
                }
            }
            _ => {}
        }
        self.current = self.pending.last().map(|(_, e)| e.clone());
    }

    fn add_tool(&mut self, block: &Value, at: OffsetDateTime) {
        let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
            return;
        };
        if self.seen.iter().any(|s| s == id) {
            return;
        }
        self.seen.push(id.to_string());
        self.steps += 1;
        self.step_times.push(at);
        if self.step_times.len() > STEP_TIMES_LIMIT {
            self.step_times.remove(0);
        }
        self.pending.push((
            id.to_string(),
            AgentEvent {
                at,
                kind: AgentEventKind::Tool,
                text: tool_text(name, &block["input"]),
                pending: true,
                tool: Some(name.to_string()),
                target: tool_target(name, &block["input"]),
            },
        ));
    }

    fn close_tool(&mut self, id: &str) {
        let Some(i) = self.pending.iter().position(|(p, _)| p == id) else {
            return;
        };
        let (_, mut event) = self.pending.remove(i);
        event.pending = false;
        self.recent.insert(0, event);
        self.recent.truncate(RECENT_STEPS);
    }
}

/// What the subagent files of one agent id say.
#[derive(Clone)]
pub struct SubagentFiles {
    pub meta: Option<SubagentMeta>,
    pub summary: SubagentSummary,
    /// Newest mtime of its meta and transcript files.
    pub file_at: Option<OffsetDateTime>,
}

/// Joins the subagent files with what the parent transcript knows into one
/// entry per subagent: running and needs-permission first (newest start
/// first), then the rest by finish time, newest first.
pub fn merge_subagents(
    view: &TranscriptView,
    files: &HashMap<String, SubagentFiles>,
    closed_at: Option<OffsetDateTime>,
    permission_agent: Option<&str>,
    now: OffsetDateTime,
) -> Vec<SubagentInfo> {
    let mut ids: Vec<&str> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let all = files
        .keys()
        .map(String::as_str)
        .chain(view.background.iter().map(|b| b.agent_id.as_str()))
        .chain(view.ended_background.iter().map(|e| e.agent_id.as_str()));
    for id in all {
        if seen.insert(id) {
            ids.push(id);
        }
    }

    let mut out: Vec<SubagentInfo> = ids
        .into_iter()
        .map(|id| {
            let f = files.get(id);
            let bg = view.background.iter().find(|b| b.agent_id == id);
            let ended = view.ended_background.iter().find(|e| e.agent_id == id);
            let meta = f.and_then(|f| f.meta.as_ref());
            let launched = bg
                .and_then(|b| b.launched_at)
                .or_else(|| ended.and_then(|e| e.launched_at));
            // What the parent transcript knew at launch; `meta.json` wins.
            let launch = bg.map(|b| &b.launch).or(ended.map(|e| &e.launch));
            // A foreground launch still awaiting its result is never silent.
            let fg_pending = meta
                .and_then(|m| m.tool_use_id.as_deref())
                .is_some_and(|t| view.foreground.iter().any(|fg| fg.tool_use_id == t));
            let summary = f.map(|f| &f.summary);
            let first_at = summary.and_then(|s| s.first_at);
            let last_at = summary.and_then(|s| s.last_at);
            let file_at = f.and_then(|f| f.file_at);
            let started_at = first_at.or(launched);
            let newest = [launched, file_at, last_at].into_iter().flatten().max();
            let state = state_of(
                ended.map(|e| e.status.as_str()),
                meta.is_some_and(|m| {
                    m.finished
                        || (m.background == Some(false)
                            && m.tool_use_id.as_deref().is_some_and(|t| {
                                !view.foreground.iter().any(|fg| fg.tool_use_id == t)
                            }))
                }),
                closed_at,
                started_at,
                newest.filter(|_| !fg_pending),
                permission_agent == Some(id),
                now,
            );
            let field = |m: fn(&SubagentMeta) -> &Option<String>,
                         l: fn(&SubagentLaunch) -> &Option<String>| {
                meta.and_then(|x| m(x).clone())
                    .or_else(|| launch.and_then(|x| l(x).clone()))
            };
            SubagentInfo {
                agent_id: id.to_string(),
                description: field(|m| &m.description, |l| &l.description),
                agent_type: field(|m| &m.agent_type, |l| &l.agent_type),
                model: field(|m| &m.model, |l| &l.model),
                background: meta
                    .and_then(|m| m.background)
                    .or((bg.is_some() || ended.is_some()).then_some(true)),
                state,
                started_at,
                finished_at: (!live_state(state))
                    .then(|| ended.and_then(|e| e.ended_at).or(last_at))
                    .flatten(),
                steps: summary.map_or(0, |s| s.steps),
                last_step_at: summary.and_then(|s| s.step_times.last().copied()),
                current: summary.and_then(|s| s.current.clone()),
                recent: summary.map_or_else(Vec::new, |s| s.recent.clone()),
                step_times: summary.map_or_else(Vec::new, |s| s.step_times.clone()),
            }
        })
        .collect();

    let claimed: HashSet<&str> = files
        .values()
        .filter_map(|f| f.meta.as_ref()?.tool_use_id.as_deref())
        .collect();
    for fg in view
        .foreground
        .iter()
        .filter(|fg| !claimed.contains(fg.tool_use_id.as_str()))
    {
        // Pending by definition: only a session close stops it, never silence.
        let state = state_of(
            None,
            false,
            closed_at,
            Some(fg.started_at),
            None,
            permission_agent == Some(fg.tool_use_id.as_str()),
            now,
        );
        out.push(SubagentInfo {
            agent_id: fg.tool_use_id.clone(),
            description: fg.description.clone(),
            agent_type: fg.agent_type.clone(),
            model: fg.model.clone(),
            background: Some(false),
            state,
            started_at: Some(fg.started_at),
            finished_at: None,
            steps: 0,
            last_step_at: None,
            current: None,
            recent: Vec::new(),
            step_times: Vec::new(),
        });
    }

    let live = |s: &SubagentInfo| live_state(s.state);
    out.sort_by(|a, b| {
        match (live(a), live(b)) {
            (true, true) => b.started_at.cmp(&a.started_at),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (false, false) => b.finished_at.cmp(&a.finished_at),
        }
        .then_with(|| a.agent_id.cmp(&b.agent_id))
    });
    out
}

/// Running or waiting for permission: still shown as a live card.
fn live_state(state: SubagentState) -> bool {
    matches!(
        state,
        SubagentState::Running | SubagentState::NeedsPermission
    )
}

fn state_of(
    ended_status: Option<&str>,
    meta_finished: bool,
    closed_at: Option<OffsetDateTime>,
    started_at: Option<OffsetDateTime>,
    newest: Option<OffsetDateTime>,
    needs_permission: bool,
    now: OffsetDateTime,
) -> SubagentState {
    // The notification status: `completed`, `failed` / `error`, else it was
    // stopped (killed, cancelled, ...).
    match ended_status {
        Some("completed") => return SubagentState::Done,
        Some("failed" | "error") => return SubagentState::Failed,
        Some(_) => return SubagentState::Stopped,
        None => {}
    }
    if meta_finished {
        return SubagentState::Done;
    }
    // Waiting for permission may last any time: never stopped by silence.
    if needs_permission {
        return SubagentState::NeedsPermission;
    }
    let closed = closed_at.is_some_and(|c| started_at.is_none_or(|s| c > s));
    let silent = newest.is_some_and(|n| n + STALE_AFTER <= now);
    if closed || silent {
        SubagentState::Stopped
    } else {
        SubagentState::Running
    }
}
