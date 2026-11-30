//! Subagent files Claude Code writes next to a session: `agent-<id>.meta.json`
//! and the `agent-<id>.jsonl` transcript. Pure parsing, no I/O.

use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::transcript::tool_text;
use super::{AgentEvent, AgentEventKind};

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
