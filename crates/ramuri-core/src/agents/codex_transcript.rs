//! Codex rollout parser: turns `sessions/**/rollout-*.jsonl` lines into the
//! same derived session state as the Claude Code parser. Pure: no I/O, so the
//! tail reader and tests feed it lines.
//!
//! Both history modes parse: `legacy` (text in `event_msg` `user_message` /
//! `agent_message`) and `paginated` (text in `event_msg` `item_completed`).
//! Text comes only from those events, never from `response_item` messages,
//! which both modes also write.

use std::path::PathBuf;

use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::subagents::RECENT_STEPS;
use super::transcript::{one_line, question_of, TranscriptState, TranscriptView};
use super::{
    AgentDetail, AgentEvent, AgentEventKind, AgentWait, FileTouched, SessionStats, SubagentInfo,
    SubagentState, ACTIVITY_LIMIT, SUMMARY_MAX_CHARS, TITLE_MAX_CHARS,
};

/// Tool the model calls to ask the user a question.
const REQUEST_USER_INPUT: &str = "request_user_input";
/// Non-blocking variant: it returns at once and the turn may end before the
/// answer, which arrives as the next user message.
const REQUEST_USER_INPUT_ASYNC: &str = "request_user_input_async";
const APPLY_PATCH: &str = "apply_patch";
/// Tools whose activity line is their command line.
const SHELL_TOOLS: [&str; 3] = ["shell", "exec_command", "shell_command"];
/// The desktop app's "code mode" tools: a script (`exec`) and its `wait`.
/// The commands they run show through `item_completed` items instead, so
/// these stay out of the activity (they still count as pending tools).
const HIDDEN_TOOLS: [&str; 2] = ["exec", "wait"];
/// `thread_source` values of threads Codex runs for itself.
const INTERNAL_THREAD_SOURCES: [&str; 2] = ["guardian_review", "memory_consolidation"];
/// `source.subagent` values of threads Codex runs for itself (`{other: …}` too).
const INTERNAL_SUBAGENTS: [&str; 3] = ["review", "compact", "memory_consolidation"];
/// Most start times kept in [`SubagentInfo::step_times`].
const STEP_TIMES_LIMIT: usize = 200;

/// What the `session_meta` line says about a thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodexMeta {
    pub id: String,
    pub cwd: Option<PathBuf>,
    pub originator: Option<String>,
    /// `"cli"`, `"vscode"`, …; `None` for object sources (subagents).
    pub source: Option<String>,
    pub parent_thread_id: Option<String>,
    /// `agent_nickname`.
    pub nickname: Option<String>,
    /// `agent_role`.
    pub role: Option<String>,
    /// Guardian, memory, review or compact thread: never listed.
    pub internal: bool,
}

/// A tool call without its output yet.
struct PendingCall {
    id: String,
    name: String,
    /// One-line main argument.
    input: String,
    at: OffsetDateTime,
    question: Option<AgentWait>,
    /// Its activity line, moved to `recent` once the output arrives.
    event: AgentEvent,
}

/// Token sums of `info.total_token_usage`.
#[derive(Clone, Copy, Debug, Default)]
struct Totals {
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
}

/// Parses one Codex rollout line by line.
#[derive(Default)]
pub struct CodexTracker {
    meta: Option<CodexMeta>,
    git_branch: Option<String>,
    index_title: Option<String>,
    first_prompt: Option<String>,
    /// Turns started and not completed or aborted yet.
    open_turns: Vec<String>,
    /// Some turn ended: `Done` once none is open.
    turn_ended: bool,
    last_turn_aborted: bool,
    ended_at: Option<OffsetDateTime>,
    last_entry_at: Option<OffsetDateTime>,
    state_since: Option<OffsetDateTime>,
    started_at: Option<OffsetDateTime>,
    // Current turn.
    prompt: Option<String>,
    prompt_at: Option<OffsetDateTime>,
    pending: Vec<PendingCall>,
    /// Question of a `request_user_input_async` call, open until the next user message.
    handoff: Option<AgentWait>,
    /// (call id for tool lines, event), oldest first, at most [`ACTIVITY_LIMIT`].
    activity: Vec<(Option<String>, AgentEvent)>,
    files: Vec<FileTouched>,
    last_message: Option<String>,
    // Whole thread.
    model: Option<String>,
    permission_mode: Option<String>,
    context_tokens: Option<u64>,
    context_window: Option<u64>,
    totals: Option<Totals>,
    turns: u32,
    partial: bool,
    /// A `task_started` was read.
    saw_task_started: bool,
    /// A turn line was read after the last turn end (or with none yet): a
    /// tail window that starts mid-turn is working, not empty.
    turn_activity: bool,
    steps: u32,
    step_times: Vec<OffsetDateTime>,
    /// Finished tool calls, newest first, at most [`RECENT_STEPS`].
    recent: Vec<AgentEvent>,
}

impl CodexTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks the rollout as read from a tail window: stats are lower bounds.
    pub fn set_partial(&mut self) {
        self.partial = true;
    }

    /// Feeds one rollout line. Lines that do not parse (for example a partly
    /// written last line) and unknown types are ignored.
    pub fn apply_line(&mut self, line: &str) {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let at = entry["timestamp"]
            .as_str()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok());
        let before = self.state();
        let payload = &entry["payload"];
        match entry["type"].as_str() {
            Some("session_meta") => self.session_meta(payload),
            Some("turn_context") => {
                if let Some(m) = payload["model"].as_str() {
                    self.model = Some(m.to_string());
                }
                if let Some(p) = payload["approval_policy"].as_str() {
                    self.permission_mode = Some(p.to_string());
                }
            }
            Some("response_item") => {
                self.turn_activity = true;
                self.response_item(payload, at);
            }
            Some("event_msg") => {
                if !matches!(
                    payload["type"].as_str(),
                    Some("token_count" | "task_complete" | "turn_aborted")
                ) {
                    self.turn_activity = true;
                }
                self.event(payload, at);
            }
            _ => return,
        }
        if at.is_some() {
            self.last_entry_at = at;
            self.started_at = self.started_at.or(at);
        }
        if self.state() != before {
            self.state_since = self.last_entry_at;
        }
    }

    fn session_meta(&mut self, p: &Value) {
        if self.meta.is_some() {
            return;
        }
        let Some(id) = p["id"].as_str() else {
            return;
        };
        let text = |v: &Value| v.as_str().map(str::to_string);
        let subagent = &p["source"]["subagent"];
        let spawn = &subagent["thread_spawn"];
        let internal = p["thread_source"]
            .as_str()
            .is_some_and(|s| INTERNAL_THREAD_SOURCES.contains(&s))
            || subagent
                .as_str()
                .is_some_and(|s| INTERNAL_SUBAGENTS.contains(&s))
            || subagent.get("other").is_some();
        self.git_branch = text(&p["git"]["branch"]);
        self.meta = Some(CodexMeta {
            id: id.to_string(),
            cwd: p["cwd"].as_str().map(PathBuf::from),
            originator: text(&p["originator"]),
            source: text(&p["source"]),
            parent_thread_id: text(&p["parent_thread_id"])
                .or_else(|| text(&spawn["parent_thread_id"])),
            nickname: text(&p["agent_nickname"]).or_else(|| text(&spawn["agent_nickname"])),
            role: text(&p["agent_role"]).or_else(|| text(&spawn["agent_role"])),
            internal,
        });
    }

    fn response_item(&mut self, p: &Value, at: Option<OffsetDateTime>) {
        match p["type"].as_str() {
            Some(kind @ ("function_call" | "custom_tool_call")) => {
                let (Some(id), Some(name)) = (p["call_id"].as_str(), p["name"].as_str()) else {
                    return;
                };
                // `function_call` arguments are a JSON string; a custom tool's
                // input is raw text (the patch for `apply_patch`).
                let input = if kind == "function_call" {
                    p["arguments"]
                        .as_str()
                        .and_then(|a| serde_json::from_str(a).ok())
                        .unwrap_or(Value::Null)
                } else {
                    p["input"].clone()
                };
                self.add_call(id, name, &input, at.unwrap_or(OffsetDateTime::UNIX_EPOCH));
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                if let Some(id) = p["call_id"].as_str() {
                    self.close_call(id);
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, p: &Value, at: Option<OffsetDateTime>) {
        match p["type"].as_str() {
            Some("task_started") => {
                self.saw_task_started = true;
                if let Some(id) = p["turn_id"].as_str() {
                    self.open_turns.push(id.to_string());
                }
                self.prompt = None;
                self.prompt_at = None;
                self.pending.clear();
                self.activity.clear();
                self.files.clear();
                self.last_message = None;
            }
            Some("task_complete") => {
                self.end_turn(p["turn_id"].as_str(), at, false);
                if let Some(m) = p["last_agent_message"].as_str() {
                    self.last_message = Some(m.to_string());
                }
            }
            Some("turn_aborted") => self.end_turn(p["turn_id"].as_str(), at, true),
            Some("user_message") => {
                if let Some(text) = p["message"].as_str() {
                    self.user_prompt(text, at);
                }
            }
            Some("agent_message") => {
                if let Some(text) = p["message"].as_str() {
                    self.agent_text(text, at);
                }
            }
            Some("item_completed") => {
                let item = &p["item"];
                match item["type"].as_str() {
                    Some("UserMessage") => {
                        if let Some(text) = item_text(item) {
                            self.user_prompt(&text, at);
                        }
                    }
                    Some("AgentMessage") => {
                        if let Some(text) = item_text(item) {
                            self.agent_text(&text, at);
                        }
                    }
                    Some("CommandExecution") => {
                        let cmd = command_line(item);
                        self.tool_line(&cmd, at);
                    }
                    Some("McpToolCall") => {
                        let name = ["tool", "name", "server"]
                            .iter()
                            .find_map(|k| item[*k].as_str().filter(|s| !s.trim().is_empty()))
                            .unwrap_or("MCP tool");
                        self.tool_line(name, at);
                    }
                    _ => {}
                }
            }
            Some("token_count") => self.token_count(&p["info"]),
            _ => {}
        }
    }

    fn end_turn(&mut self, turn_id: Option<&str>, at: Option<OffsetDateTime>, aborted: bool) {
        match turn_id {
            Some(id) => self.open_turns.retain(|t| t != id),
            None => self.open_turns.clear(),
        }
        self.turn_ended = true;
        self.turn_activity = false;
        self.last_turn_aborted = aborted;
        self.ended_at = at;
        if self.open_turns.is_empty() {
            // What happened stays; nothing waits any more.
            self.pending.clear();
            for (_, e) in &mut self.activity {
                e.pending = false;
            }
        }
    }

    fn user_prompt(&mut self, text: &str, at: Option<OffsetDateTime>) {
        self.turns += 1;
        if self.first_prompt.is_none() {
            let title = one_line(text, TITLE_MAX_CHARS);
            self.first_prompt = (!title.is_empty()).then_some(title);
        }
        self.prompt = Some(text.to_string());
        self.prompt_at = at;
        self.handoff = None;
    }

    fn agent_text(&mut self, text: &str, at: Option<OffsetDateTime>) {
        if text.trim().is_empty() {
            return;
        }
        self.last_message = Some(text.to_string());
        self.push_activity(
            None,
            AgentEvent {
                at: at.unwrap_or(OffsetDateTime::UNIX_EPOCH),
                kind: AgentEventKind::Text,
                text: one_line(text, SUMMARY_MAX_CHARS),
                pending: false,
            },
        );
    }

    /// A finished tool line (a desktop `item_completed` command or MCP call).
    fn tool_line(&mut self, text: &str, at: Option<OffsetDateTime>) {
        let text = one_line(text, SUMMARY_MAX_CHARS);
        if text.is_empty() {
            return;
        }
        self.push_activity(
            None,
            AgentEvent {
                at: at.unwrap_or(OffsetDateTime::UNIX_EPOCH),
                kind: AgentEventKind::Tool,
                text,
                pending: false,
            },
        );
    }

    fn add_call(&mut self, id: &str, name: &str, input: &Value, at: OffsetDateTime) {
        if self.pending.iter().any(|p| p.id == id) {
            return;
        }
        let paths = if name == APPLY_PATCH {
            self.track_patch(input)
        } else {
            Vec::new()
        };
        let (text, arg) = if SHELL_TOOLS.contains(&name) {
            let cmd = command_line(input);
            (cmd.clone(), cmd)
        } else if name == APPLY_PATCH {
            (format!("Edit {}", paths.join(", ")), paths.join(", "))
        } else {
            (name.to_string(), String::new())
        };
        let event = AgentEvent {
            at,
            kind: AgentEventKind::Tool,
            text: one_line(&text, SUMMARY_MAX_CHARS),
            pending: true,
        };
        if name == REQUEST_USER_INPUT_ASYNC {
            self.handoff = Some(question_of(input));
        }
        self.pending.push(PendingCall {
            id: id.to_string(),
            name: name.to_string(),
            input: one_line(&arg, SUMMARY_MAX_CHARS),
            at,
            question: (name == REQUEST_USER_INPUT).then(|| question_of(input)),
            event: event.clone(),
        });
        if !HIDDEN_TOOLS.contains(&name) {
            self.push_activity(Some(id.to_string()), event);
        }
        self.steps += 1;
        self.step_times.push(at);
        if self.step_times.len() > STEP_TIMES_LIMIT {
            self.step_times.remove(0);
        }
    }

    fn close_call(&mut self, id: &str) {
        if let Some(i) = self.pending.iter().position(|p| p.id == id) {
            let mut event = self.pending.remove(i).event;
            event.pending = false;
            self.recent.insert(0, event);
            self.recent.truncate(RECENT_STEPS);
        }
        for (call, e) in &mut self.activity {
            if call.as_deref() == Some(id) {
                e.pending = false;
            }
        }
    }

    fn push_activity(&mut self, call: Option<String>, event: AgentEvent) {
        self.activity.push((call, event));
        if self.activity.len() > ACTIVITY_LIMIT {
            self.activity.remove(0);
        }
    }

    /// Adds the files of an `apply_patch` input to the turn; returns their paths.
    fn track_patch(&mut self, input: &Value) -> Vec<String> {
        let Some(patch) = input.as_str().or_else(|| input["input"].as_str()) else {
            return Vec::new();
        };
        let touched = patch_files(patch);
        for t in &touched {
            match self.files.iter_mut().find(|f| f.path == t.path) {
                Some(f) => {
                    f.added += t.added;
                    f.removed += t.removed;
                }
                None => self.files.push(t.clone()),
            }
        }
        touched.into_iter().map(|t| t.path).collect()
    }

    fn token_count(&mut self, info: &Value) {
        if !info.is_object() {
            return;
        }
        if let Some(n) = info["last_token_usage"]["input_tokens"].as_u64() {
            self.context_tokens = Some(n);
        }
        if let Some(n) = info["model_context_window"].as_u64() {
            self.context_window = Some(n);
        }
        let total = &info["total_token_usage"];
        if total.is_object() {
            let n = |k: &str| total[k].as_u64().unwrap_or(0);
            self.totals = Some(Totals {
                input: n("input_tokens"),
                cached: n("cached_input_tokens"),
                cache_write: n("cache_write_input_tokens"),
                output: n("output_tokens"),
            });
        }
    }

    fn state(&self) -> TranscriptState {
        if self.pending.iter().any(|p| p.question.is_some()) || self.handoff.is_some() {
            TranscriptState::AsksQuestion
        } else if !self.open_turns.is_empty() || !self.pending.is_empty() {
            TranscriptState::Working
        } else if self.partial && !self.saw_task_started && self.turn_activity {
            // A tail window that starts mid-turn misses its `task_started`.
            TranscriptState::Working
        } else if self.turn_ended {
            TranscriptState::Done
        } else {
            TranscriptState::Empty
        }
    }

    /// The `session_meta` of the rollout, once read.
    pub fn meta(&self) -> Option<&CodexMeta> {
        self.meta.as_ref()
    }

    /// Latest `thread_name` of the thread in `session_index.jsonl`; wins over
    /// the first prompt as the title.
    pub fn set_index_title(&mut self, title: Option<String>) {
        self.index_title = title;
    }

    pub fn view(&self) -> TranscriptView {
        let state = self.state();
        let pending = self.pending.iter().find(|p| p.question.is_none());
        TranscriptView {
            session_id: self.meta.as_ref().map(|m| m.id.clone()),
            cwd: self.meta.as_ref().and_then(|m| m.cwd.clone()),
            title: self
                .index_title
                .clone()
                .or_else(|| self.first_prompt.clone()),
            entrypoint: self.meta.as_ref().and_then(|m| m.originator.clone()),
            git_branch: self.git_branch.clone(),
            state,
            last_entry_at: self.last_entry_at,
            state_since: self.state_since,
            pending_tool: pending.map(|p| (p.name.clone(), p.input.clone())),
            pending_since: pending.map(|p| p.at),
            question: if state == TranscriptState::AsksQuestion {
                self.pending
                    .iter()
                    .find_map(|p| p.question.clone())
                    .or_else(|| self.handoff.clone())
            } else {
                None
            },
            cache_expires_at: None,
            cache_ttl_secs: None,
            background: Vec::new(),
            ended_background: Vec::new(),
            background_commands: Vec::new(),
            foreground: Vec::new(),
            model: self.model.clone(),
            permission_mode: self.permission_mode.clone(),
            context_tokens: self.context_tokens,
            context_window: self.context_window,
        }
    }

    pub fn detail(&self, session_id: &str) -> AgentDetail {
        AgentDetail {
            session_id: session_id.to_string(),
            prompt: self.prompt.clone(),
            prompt_at: self.prompt_at,
            activity: self.activity.iter().map(|(_, e)| e.clone()).collect(),
            last_message: self.last_message.clone(),
            files_changed: self.files.clone(),
            subagents: Vec::new(),
            host: None,
            // Codex counts cached tokens inside `input_tokens`; Ramuri's
            // input total excludes cache reads, as for Claude Code.
            stats: self.totals.map(|t| SessionStats {
                input_tokens: t.input.saturating_sub(t.cached),
                output_tokens: t.output,
                cache_read_tokens: t.cached,
                cache_write_tokens: t.cache_write,
                started_at: self.started_at,
                turns: self.turns,
                partial: self.partial,
            }),
        }
    }

    /// This thread as a subagent of its parent: running until its last turn
    /// ends, named by its nickname.
    pub fn subagent_info(&self) -> SubagentInfo {
        let state = match self.state() {
            TranscriptState::Done if self.last_turn_aborted => SubagentState::Stopped,
            TranscriptState::Done => SubagentState::Done,
            _ => SubagentState::Running,
        };
        let meta = self.meta.as_ref();
        SubagentInfo {
            agent_id: meta.map(|m| m.id.clone()).unwrap_or_default(),
            description: meta.and_then(|m| m.nickname.clone()),
            agent_type: meta.and_then(|m| m.role.clone()),
            model: self.model.clone(),
            background: None,
            state,
            started_at: self.started_at,
            finished_at: (state != SubagentState::Running)
                .then_some(self.ended_at)
                .flatten(),
            steps: self.steps,
            last_step_at: self.step_times.last().copied(),
            current: self.pending.last().map(|p| p.event.clone()),
            recent: self.recent.clone(),
            step_times: self.step_times.clone(),
        }
    }
}

/// Text items of a paginated `UserMessage` / `AgentMessage` item, joined.
fn item_text(item: &Value) -> Option<String> {
    let texts: Vec<&str> = item["content"]
        .as_array()?
        .iter()
        .filter(|c| matches!(c["type"].as_str(), Some("text" | "Text")))
        .filter_map(|c| c["text"].as_str())
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// Command of a shell tool call: `command` or `cmd`, an array joined by
/// spaces or a string.
fn command_line(input: &Value) -> String {
    let cmd = if input["command"].is_null() {
        &input["cmd"]
    } else {
        &input["command"]
    };
    match cmd {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// Files of an `apply_patch` patch, by its `*** Add/Update/Delete File:`
/// headers, with the `+` / `-` body lines counted (`+++` / `---` excluded).
fn patch_files(patch: &str) -> Vec<FileTouched> {
    const HEADERS: [&str; 3] = ["*** Add File: ", "*** Update File: ", "*** Delete File: "];
    let mut files: Vec<FileTouched> = Vec::new();
    for line in patch.lines() {
        if let Some(path) = HEADERS.iter().find_map(|h| line.strip_prefix(h)) {
            files.push(FileTouched {
                path: path.trim().to_string(),
                added: 0,
                removed: 0,
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if line.starts_with('+') && !line.starts_with("+++") {
            file.added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            file.removed += 1;
        }
    }
    files
}
