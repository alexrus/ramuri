//! Claude Code transcript parser: turns JSONL lines into derived session
//! state. Pure: no I/O, so the tail reader and tests feed it lines.

use std::path::PathBuf;

use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use super::{
    AgentDetail, AgentEvent, AgentEventKind, AgentWait, FileTouched, SessionStats, ACTIVITY_LIMIT,
    DEFAULT_CACHE_TTL_SECS, SUMMARY_MAX_CHARS, TARGET_MAX_CHARS, TITLE_MAX_CHARS,
};

const ASK_USER_QUESTION: &str = "AskUserQuestion";
/// Desktop-app tool that ends a turn with a "next step" box; its `ask` is a
/// question the user still has to answer once the turn is over.
const WRAP_UP: &str = "mcp__ccd_turn__wrap_up";
/// Text Claude Code writes as a user entry when the user interrupts.
const INTERRUPT_MARKER: &str = "[Request interrupted by user";
/// Output of a local slash command (`/model`, `/cost`): it gets no assistant
/// reply, so it ends the turn like an interrupt.
const LOCAL_COMMAND_OUTPUT: [&str; 2] = ["<local-command-stdout>", "<local-command-stderr>"];
/// Note Claude Code writes before local command output; never a prompt.
const LOCAL_COMMAND_CAVEAT: &str = "<local-command-caveat>";
/// Message Claude Code sends when a background task (a subagent, a command)
/// ends; it wakes the agent but is no prompt.
const TASK_NOTIFICATION: &str = "<task-notification>";
/// Tool that launches a subagent: `Agent`, called `Task` by older Claude Code.
const AGENT_TOOLS: [&str; 2] = ["Agent", "Task"];

/// State derived from the transcript alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptState {
    Empty,
    Working,
    AsksQuestion,
    Done,
}

/// Everything the transcript says about a session right now.
#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptView {
    pub session_id: Option<String>,
    pub cwd: Option<PathBuf>,
    /// Latest custom title, else the first prompt cut to one line.
    pub title: Option<String>,
    pub entrypoint: Option<String>,
    pub git_branch: Option<String>,
    pub state: TranscriptState,
    /// Last top-level user/assistant entry.
    pub last_entry_at: Option<OffsetDateTime>,
    pub state_since: Option<OffsetDateTime>,
    /// (tool name, one-line input) of the oldest pending non-question tool.
    pub pending_tool: Option<(String, String)>,
    pub pending_since: Option<OffsetDateTime>,
    /// `Question` variant when the state is `AsksQuestion`.
    pub question: Option<AgentWait>,
    pub cache_expires_at: Option<OffsetDateTime>,
    pub cache_ttl_secs: Option<u32>,
    /// Background subagents launched and not finished yet, launch order.
    pub background: Vec<BackgroundAgent>,
    /// Background subagents that ended, end order; kept for the session.
    pub ended_background: Vec<EndedBackground>,
    /// Background commands (a `Bash` run in, or moved to, the background)
    /// not ended yet, launch order.
    pub background_commands: Vec<BackgroundCommand>,
    /// Foreground `Agent` tool uses still awaiting a result, start order.
    pub foreground: Vec<ForegroundAgent>,
    /// Model of the latest main-chain assistant message (`<synthetic>` skipped).
    pub model: Option<String>,
    /// Latest `permissionMode` on a user entry.
    pub permission_mode: Option<String>,
    /// Input + cache tokens of the latest counted assistant message.
    pub context_tokens: Option<u64>,
    /// Window of the model (see [`model_window`]), 1M once the context went over 200k.
    pub context_window: Option<u64>,
}

/// Context size above which a session must run with the 1M window.
const DEFAULT_CONTEXT_WINDOW: u64 = 200_000;
const LARGE_CONTEXT_WINDOW: u64 = 1_000_000;

/// Context window of a model id: 200k for Claude 3 and Claude 4 up to 4.5, 1M for 4.6 and
/// later (Opus, Sonnet, Haiku 5.5, Fable, Mythos). Ids without `claude-` count as 200k.
/// shortcut: hardcoded from the model table, revisit when a new model ships with another window.
fn model_window(model: &str) -> u64 {
    let Some(at) = model.find("claude-") else {
        return DEFAULT_CONTEXT_WINDOW;
    };
    let mut parts = model[at + "claude-".len()..].split('-');
    let family = parts.next().unwrap_or("");
    // Claude 3 ids put the version first (`claude-3-5-sonnet-…`).
    if family.parse::<u32>().is_ok() {
        return DEFAULT_CONTEXT_WINDOW;
    }
    let major: Option<u32> = parts.next().and_then(|p| p.parse().ok());
    // A date suffix (`claude-opus-4-20250514`) is not a minor version.
    let minor: u32 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .filter(|m| *m < 100)
        .unwrap_or(0);
    match major {
        Some(m) if m < 4 => DEFAULT_CONTEXT_WINDOW,
        Some(4) if minor <= 5 => DEFAULT_CONTEXT_WINDOW,
        Some(_) => LARGE_CONTEXT_WINDOW,
        None => DEFAULT_CONTEXT_WINDOW,
    }
}

/// Token sums of one or more API messages.
#[derive(Clone, Copy, Debug, Default)]
struct Totals {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

impl Totals {
    fn from_usage(usage: &Value) -> Self {
        let n = |k: &str| usage[k].as_u64().unwrap_or(0);
        Totals {
            input: n("input_tokens"),
            output: n("output_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
        }
    }

    fn add(self, o: Totals) -> Self {
        Totals {
            input: self.input + o.input,
            output: self.output + o.output,
            cache_read: self.cache_read + o.cache_read,
            cache_write: self.cache_write + o.cache_write,
        }
    }
}

/// What the parent transcript says about a subagent at its launch: the
/// `Agent` tool use input and its async `toolUseResult`. Used when the
/// subagent has no `meta.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubagentLaunch {
    pub description: Option<String>,
    pub agent_type: Option<String>,
    pub model: Option<String>,
}

/// A subagent launched in the background (`Agent` tool with an async
/// result). It outlives turns: only a `<task-notification>` naming it ends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundAgent {
    pub agent_id: String,
    /// The launching `tool_use` id.
    pub tool_use_id: Option<String>,
    pub launched_at: Option<OffsetDateTime>,
    pub launch: SubagentLaunch,
}

/// A command running in the background: a tool result whose `toolUseResult`
/// has a `backgroundTaskId`. Like a background subagent, only a
/// `<task-notification>` naming it ends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundCommand {
    pub task_id: String,
    /// The launching `tool_use` id.
    pub tool_use_id: Option<String>,
    pub launched_at: Option<OffsetDateTime>,
    /// File the command's output goes to, from the tool result text; its
    /// mtime is the command's sign of life.
    pub output: Option<PathBuf>,
}

/// A background subagent that a `<task-notification>` ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedBackground {
    pub agent_id: String,
    pub tool_use_id: Option<String>,
    pub launched_at: Option<OffsetDateTime>,
    /// Trimmed `<status>` of the notification; `completed` when absent.
    pub status: String,
    pub ended_at: Option<OffsetDateTime>,
    pub launch: SubagentLaunch,
}

/// An `Agent` tool use without a result yet. An async launch gets its
/// result at once, so it only shows up as a [`BackgroundAgent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForegroundAgent {
    pub tool_use_id: String,
    pub description: Option<String>,
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub started_at: OffsetDateTime,
}

struct PendingTool {
    id: String,
    name: String,
    input: String,
    at: OffsetDateTime,
    question: Option<AgentWait>,
    /// Set for `Agent` tool uses.
    launch: Option<ForegroundAgent>,
}

struct ActivityEntry {
    event: AgentEvent,
    /// Message id and full text, for text events (streamed lines merge).
    text: Option<(String, String)>,
    /// `tool_use` id, for tool events.
    tool_id: Option<String>,
}

/// Parses one session's transcript line by line.
pub struct SessionTracker {
    session_id: Option<String>,
    cwd: Option<PathBuf>,
    custom_title: Option<String>,
    first_prompt: Option<String>,
    /// Full text and time of the first prompt read (`first_prompt` is its title).
    opening: Option<(String, Option<OffsetDateTime>)>,
    entrypoint: Option<String>,
    git_branch: Option<String>,
    last_entry_at: Option<OffsetDateTime>,
    state_since: Option<OffsetDateTime>,
    cache_expires_at: Option<OffsetDateTime>,
    cache_ttl_secs: Option<u32>,
    last_prompt: Option<String>,
    // Current turn.
    prompt: Option<String>,
    prompt_at: Option<OffsetDateTime>,
    pending: Vec<PendingTool>,
    activity: Vec<ActivityEntry>,
    /// An event of this turn was pushed out of `activity`.
    activity_dropped: bool,
    files: Vec<FileTouched>,
    last_message: Option<String>,
    /// Id of the latest assistant message and its decided stop reason.
    message_id: Option<String>,
    stop_reason: Option<String>,
    /// Question of a `wrap_up` call in this turn; shown once the turn ends.
    handoff: Option<AgentWait>,
    has_entries: bool,
    /// Pending background subagents; never cleared by a prompt or interrupt.
    background: Vec<BackgroundAgent>,
    /// Ended background subagents; never cleared, like `background`.
    ended_background: Vec<EndedBackground>,
    /// Pending background commands; never cleared by a prompt or interrupt.
    background_commands: Vec<BackgroundCommand>,
    model: Option<String>,
    permission_mode: Option<String>,
    context_tokens: Option<u64>,
    max_context: u64,
    started_at: Option<OffsetDateTime>,
    turns: u32,
    partial: bool,
    /// Id of the message `current` belongs to; unlike `message_id`, never
    /// reset by a prompt, so a message is never counted twice.
    usage_id: Option<String>,
    /// Usage of messages before `usage_id`.
    committed: Totals,
    /// Latest usage of the `usage_id` message (later entries replace it).
    current: Totals,
}

impl Default for SessionTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionTracker {
    pub fn new() -> Self {
        Self {
            session_id: None,
            cwd: None,
            custom_title: None,
            first_prompt: None,
            opening: None,
            entrypoint: None,
            git_branch: None,
            last_entry_at: None,
            state_since: None,
            cache_expires_at: None,
            cache_ttl_secs: None,
            last_prompt: None,
            prompt: None,
            prompt_at: None,
            pending: Vec::new(),
            activity: Vec::new(),
            activity_dropped: false,
            files: Vec::new(),
            last_message: None,
            message_id: None,
            stop_reason: None,
            handoff: None,
            has_entries: false,
            background: Vec::new(),
            ended_background: Vec::new(),
            background_commands: Vec::new(),
            model: None,
            permission_mode: None,
            context_tokens: None,
            max_context: 0,
            started_at: None,
            turns: 0,
            partial: false,
            usage_id: None,
            committed: Totals::default(),
            current: Totals::default(),
        }
    }

    /// Marks the transcript as read from a tail window: stats are lower bounds.
    pub fn set_partial(&mut self) {
        self.partial = true;
    }

    /// Feeds one transcript line. Lines that do not parse (for example a
    /// partly written last line) are ignored.
    pub fn apply_line(&mut self, line: &str) {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            return;
        };
        match entry["type"].as_str() {
            Some("custom-title") => {
                if let Some(t) = entry["customTitle"].as_str() {
                    self.custom_title = Some(t.to_string());
                }
            }
            Some("last-prompt") => {
                if let Some(p) = entry["lastPrompt"].as_str() {
                    self.last_prompt = Some(p.to_string());
                }
            }
            Some("relocated") => {
                if let Some(c) = entry["relocatedCwd"].as_str() {
                    self.cwd = Some(PathBuf::from(c));
                }
            }
            Some("queue-operation") if !is_sidechain(&entry) => {
                if entry["operation"].as_str() == Some("enqueue") {
                    if let Some(text) = entry["content"].as_str() {
                        self.close_background(text, entry_time(&entry));
                    }
                }
            }
            Some("attachment") if !is_sidechain(&entry) => {
                let a = &entry["attachment"];
                if a["type"].as_str() == Some("queued_command") {
                    if let Some(text) = a["prompt"].as_str() {
                        self.close_background(text, entry_time(&entry));
                    }
                }
            }
            Some("system") if !is_sidechain(&entry) => {
                if entry["subtype"].as_str() == Some("compact_boundary") {
                    self.compacted(&entry["compactMetadata"]);
                }
            }
            Some(kind @ ("user" | "assistant")) if !is_sidechain(&entry) => {
                if kind == "user" && is_task_notification(&entry) {
                    // Ends the subagent it names; no prompt and no state
                    // change: Claude Code may write it after the turn ended
                    // and start no turn for it. A reply makes it working.
                    if let Some(text) = user_text(&entry["message"]["content"]) {
                        self.close_background(&text, entry_time(&entry));
                    }
                    return;
                }
                if kind == "user" && is_ignored_user(&entry) {
                    return;
                }
                let before = self.state();
                self.top_level(kind == "user", &entry);
                if self.state() != before {
                    self.state_since = self.last_entry_at;
                }
            }
            _ => {}
        }
    }

    fn top_level(&mut self, is_user: bool, entry: &Value) {
        let at = entry_time(entry);
        if at.is_some() {
            self.last_entry_at = at;
            if self.started_at.is_none() {
                self.started_at = at;
            }
        }
        self.has_entries = true;
        if is_user {
            if let Some(m) = entry["permissionMode"].as_str() {
                self.permission_mode = Some(m.to_string());
            }
        }
        if let Some(s) = entry["sessionId"].as_str() {
            self.session_id = Some(s.to_string());
        }
        if let Some(s) = entry["cwd"].as_str() {
            self.cwd = Some(PathBuf::from(s));
        }
        if let Some(s) = entry["gitBranch"].as_str() {
            self.git_branch = Some(s.to_string());
        }
        if let Some(s) = entry["entrypoint"].as_str() {
            self.entrypoint = Some(s.to_string());
        }
        let message = &entry["message"];
        if is_user {
            self.launch_background(entry, at);
            self.user_entry(&message["content"], at);
        } else {
            self.assistant_entry(message, at);
        }
    }

    fn user_entry(&mut self, content: &Value, at: Option<OffsetDateTime>) {
        if let Some(blocks) = content.as_array() {
            for b in blocks {
                if b["type"].as_str() == Some("tool_result") {
                    if let Some(id) = b["tool_use_id"].as_str() {
                        self.close_tool(id);
                    }
                }
            }
        }
        let Some(prompt) = user_text(content) else {
            return;
        };
        let head = prompt.trim_start();
        if head.starts_with(INTERRUPT_MARKER)
            || LOCAL_COMMAND_OUTPUT.iter().any(|m| head.starts_with(m))
        {
            // Interrupted by the user, or a local command answered: the
            // turn ends, what happened stays.
            self.pending.clear();
            for a in &mut self.activity {
                a.event.pending = false;
            }
            self.message_id = None;
            self.stop_reason = Some("end_turn".to_string());
            self.handoff = None;
            return;
        }
        // A real prompt starts a new turn.
        self.turns += 1;
        self.pending.clear();
        self.activity.clear();
        self.activity_dropped = false;
        self.files.clear();
        self.last_message = None;
        self.message_id = None;
        self.stop_reason = None;
        self.handoff = None;
        self.last_prompt = None;
        self.prompt_at = at;
        if self.first_prompt.is_none() {
            self.first_prompt = title_of(&prompt);
        }
        if self.opening.is_none() {
            self.opening = Some((prompt.clone(), at));
        }
        self.prompt = Some(prompt);
    }

    /// Records a background subagent launch: a tool result whose
    /// `toolUseResult` is async and names the agent.
    fn launch_background(&mut self, entry: &Value, at: Option<OffsetDateTime>) {
        let result = &entry["toolUseResult"];
        if let Some(task_id) = result["backgroundTaskId"].as_str() {
            self.launch_command(entry, task_id, at);
            return;
        }
        if result["isAsync"].as_bool() != Some(true) {
            return;
        }
        let Some(agent_id) = result["agentId"].as_str() else {
            return;
        };
        if self.background.iter().any(|b| b.agent_id == agent_id) {
            return;
        }
        let tool_use_id = entry["message"]["content"].as_array().and_then(|blocks| {
            blocks
                .iter()
                .find(|b| b["type"].as_str() == Some("tool_result"))
                .and_then(|b| b["tool_use_id"].as_str())
                .map(str::to_string)
        });
        // The tool use is still pending here: its result is this entry.
        let input = tool_use_id
            .as_deref()
            .and_then(|id| self.pending.iter().find(|p| p.id == id))
            .and_then(|p| p.launch.as_ref());
        let text = |k: &str| result[k].as_str().map(str::to_string);
        let launch = SubagentLaunch {
            description: input
                .and_then(|l| l.description.clone())
                .or_else(|| text("description")),
            agent_type: input.and_then(|l| l.agent_type.clone()),
            model: text("resolvedModel").or_else(|| input.and_then(|l| l.model.clone())),
        };
        self.background.push(BackgroundAgent {
            agent_id: agent_id.to_string(),
            tool_use_id,
            launched_at: at,
            launch,
        });
    }

    /// Records a background command launch (see [`BackgroundCommand`]).
    fn launch_command(&mut self, entry: &Value, task_id: &str, at: Option<OffsetDateTime>) {
        if self
            .background_commands
            .iter()
            .any(|c| c.task_id == task_id)
        {
            return;
        }
        let result = entry["message"]["content"].as_array().and_then(|blocks| {
            blocks
                .iter()
                .find(|b| b["type"].as_str() == Some("tool_result"))
        });
        let tool_use_id = result
            .and_then(|b| b["tool_use_id"].as_str())
            .map(str::to_string);
        let output = result
            .and_then(|b| user_text(&b["content"]))
            .as_deref()
            .and_then(output_path);
        self.background_commands.push(BackgroundCommand {
            task_id: task_id.to_string(),
            tool_use_id,
            launched_at: at,
            output,
        });
    }

    /// Ends the background subagent a `<task-notification>` names, by
    /// `<task-id>` (agent id) or `<tool-use-id>`; any other text, or one
    /// naming neither, ends nothing.
    fn close_background(&mut self, text: &str, at: Option<OffsetDateTime>) {
        if !text.contains(TASK_NOTIFICATION) {
            return;
        }
        let task_id = tag_text(text, "task-id").map(str::trim);
        let tool_use_id = tag_text(text, "tool-use-id").map(str::trim);
        let status = tag_text(text, "status")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("completed");
        let (ended, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.background)
            .into_iter()
            .partition(|b| {
                Some(b.agent_id.as_str()) == task_id
                    || (b.tool_use_id.is_some() && b.tool_use_id.as_deref() == tool_use_id)
            });
        self.background = kept;
        self.background_commands.retain(|c| {
            Some(c.task_id.as_str()) != task_id
                && !(c.tool_use_id.is_some() && c.tool_use_id.as_deref() == tool_use_id)
        });
        self.ended_background
            .extend(ended.into_iter().map(|b| EndedBackground {
                agent_id: b.agent_id,
                tool_use_id: b.tool_use_id,
                launched_at: b.launched_at,
                status: status.to_string(),
                ended_at: at,
                launch: b.launch,
            }));
    }

    fn close_tool(&mut self, id: &str) {
        self.pending.retain(|p| p.id != id);
        for a in &mut self.activity {
            if a.tool_id.as_deref() == Some(id) {
                a.event.pending = false;
            }
        }
    }

    fn assistant_entry(&mut self, message: &Value, at: Option<OffsetDateTime>) {
        let id = message["id"].as_str().unwrap_or_default().to_string();
        if self.message_id.as_deref() != Some(id.as_str()) {
            self.stop_reason = None;
            self.message_id = Some(id.clone());
        }
        if let Some(sr) = message["stop_reason"].as_str() {
            self.stop_reason = Some(sr.to_string());
        }
        self.cache_from_usage(&message["usage"], at);
        self.session_usage(&id, message);
        let at = at.unwrap_or(OffsetDateTime::UNIX_EPOCH);
        let Some(blocks) = message["content"].as_array() else {
            return;
        };
        for b in blocks {
            match b["type"].as_str() {
                Some("text") => {
                    if let Some(t) = b["text"].as_str() {
                        self.add_text(&id, t, at);
                    }
                }
                Some("tool_use") => self.add_tool(b, at),
                _ => {}
            }
        }
    }

    fn add_text(&mut self, msg_id: &str, text: &str, at: OffsetDateTime) {
        if text.trim().is_empty() {
            return;
        }
        if let Some(last) = self.activity.last_mut() {
            if let Some((id, full)) = &mut last.text {
                if id == msg_id {
                    full.push('\n');
                    full.push_str(text);
                    last.event.text = one_line(full, SUMMARY_MAX_CHARS);
                    self.last_message = Some(full.clone());
                    return;
                }
            }
        }
        self.last_message = Some(text.to_string());
        self.push_activity(ActivityEntry {
            event: AgentEvent {
                at,
                kind: AgentEventKind::Text,
                text: one_line(text, SUMMARY_MAX_CHARS),
                pending: false,
                tool: None,
                target: None,
            },
            text: Some((msg_id.to_string(), text.to_string())),
            tool_id: None,
        });
    }

    fn add_tool(&mut self, block: &Value, at: OffsetDateTime) {
        let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
            return;
        };
        if self.pending.iter().any(|p| p.id == id) {
            return;
        }
        let input = &block["input"];
        self.track_files(name, input);
        if name == WRAP_UP {
            if let Some(q) = handoff_of(input) {
                self.handoff = Some(q);
            }
        }
        let question = question_wait(name, input);
        self.pending.push(PendingTool {
            id: id.to_string(),
            name: name.to_string(),
            input: pending_input(name, input),
            at,
            question,
            launch: AGENT_TOOLS.contains(&name).then(|| ForegroundAgent {
                tool_use_id: id.to_string(),
                description: input["description"].as_str().map(str::to_string),
                agent_type: input["subagent_type"].as_str().map(str::to_string),
                model: input["model"].as_str().map(str::to_string),
                started_at: at,
            }),
        });
        self.push_activity(ActivityEntry {
            event: AgentEvent {
                at,
                kind: AgentEventKind::Tool,
                text: tool_text(name, input),
                pending: true,
                tool: Some(name.to_string()),
                target: tool_target(name, input),
            },
            text: None,
            tool_id: Some(id.to_string()),
        });
    }

    fn push_activity(&mut self, entry: ActivityEntry) {
        self.activity.push(entry);
        if self.activity.len() > ACTIVITY_LIMIT {
            self.activity.remove(0);
            self.activity_dropped = true;
        }
    }

    fn track_files(&mut self, name: &str, input: &Value) {
        let Some(path) = input["file_path"].as_str() else {
            return;
        };
        let (added, removed) = match name {
            "Edit" => edit_counts(input),
            "MultiEdit" => input["edits"]
                .as_array()
                .map(|edits| {
                    edits.iter().fold((0, 0), |(a, r), e| {
                        let (ea, er) = edit_counts(e);
                        (a + ea, r + er)
                    })
                })
                .unwrap_or((0, 0)),
            "Write" => (count_lines(input["content"].as_str()), 0),
            _ => return,
        };
        match self.files.iter_mut().find(|f| f.path == path) {
            Some(f) => {
                f.added += added;
                f.removed += removed;
            }
            None => self.files.push(FileTouched {
                path: path.to_string(),
                added,
                removed,
            }),
        }
    }

    /// After a compaction the context holds `postTokens`; unknown until the
    /// next reply when the entry does not say. `preTokens` still counts for
    /// the window inference.
    fn compacted(&mut self, meta: &Value) {
        if let Some(pre) = meta["preTokens"].as_u64() {
            self.max_context = self.max_context.max(pre);
        }
        self.context_tokens = meta["postTokens"].as_u64();
    }

    /// Model, context fill and token totals from one assistant entry.
    fn session_usage(&mut self, id: &str, message: &Value) {
        let model = message["model"].as_str();
        if model == Some("<synthetic>") {
            return;
        }
        if let Some(m) = model {
            self.model = Some(m.to_string());
        }
        let usage = &message["usage"];
        if !usage.is_object() {
            return;
        }
        if self.usage_id.as_deref() != Some(id) {
            self.committed = self.committed.add(self.current);
            self.usage_id = Some(id.to_string());
        }
        self.current = Totals::from_usage(usage);
        let used = self.current.input + self.current.cache_read + self.current.cache_write;
        self.context_tokens = Some(used);
        self.max_context = self.max_context.max(used);
    }

    fn cache_from_usage(&mut self, usage: &Value, at: Option<OffsetDateTime>) {
        let Some(at) = at else { return };
        if !usage.is_object() {
            return;
        }
        let created = &usage["cache_creation"];
        let ttl = if created["ephemeral_1h_input_tokens"].as_u64().unwrap_or(0) > 0 {
            3600
        } else if created["ephemeral_5m_input_tokens"].as_u64().unwrap_or(0) > 0 {
            300
        } else {
            self.cache_ttl_secs.unwrap_or(DEFAULT_CACHE_TTL_SECS)
        };
        self.cache_ttl_secs = Some(ttl);
        self.cache_expires_at = Some(at + Duration::seconds(ttl as i64));
    }

    fn state(&self) -> TranscriptState {
        if !self.has_entries {
            TranscriptState::Empty
        } else if self.pending.iter().any(|p| p.question.is_some()) {
            TranscriptState::AsksQuestion
        } else if !self.pending.is_empty() {
            TranscriptState::Working
        } else if self.stop_reason.as_deref() == Some("end_turn") {
            if self.handoff.is_some() {
                TranscriptState::AsksQuestion
            } else {
                TranscriptState::Done
            }
        } else {
            TranscriptState::Working
        }
    }

    pub fn view(&self) -> TranscriptView {
        let state = self.state();
        let pending = self.pending.iter().find(|p| p.question.is_none());
        let title = self
            .custom_title
            .clone()
            .or_else(|| self.first_prompt.clone());
        TranscriptView {
            session_id: self.session_id.clone(),
            cwd: self.cwd.clone(),
            title,
            entrypoint: self.entrypoint.clone(),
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
            cache_expires_at: self.cache_expires_at,
            cache_ttl_secs: self.cache_ttl_secs,
            background: self.background.clone(),
            ended_background: self.ended_background.clone(),
            background_commands: self.background_commands.clone(),
            foreground: self
                .pending
                .iter()
                .filter_map(|p| p.launch.clone())
                .collect(),
            model: self.model.clone(),
            permission_mode: self.permission_mode.clone(),
            context_tokens: self.context_tokens,
            context_window: self.context_tokens.map(|_| {
                if self.max_context > DEFAULT_CONTEXT_WINDOW {
                    LARGE_CONTEXT_WINDOW
                } else {
                    self.model
                        .as_deref()
                        .map_or(DEFAULT_CONTEXT_WINDOW, model_window)
                }
            }),
        }
    }

    /// Pending background commands (as in [`TranscriptView::background_commands`]).
    pub fn background_commands(&self) -> &[BackgroundCommand] {
        &self.background_commands
    }

    /// Pending background subagents (as in [`TranscriptView::background`]).
    pub fn background(&self) -> &[BackgroundAgent] {
        &self.background
    }

    pub fn detail(&self, session_id: &str) -> AgentDetail {
        // A tail window starts mid session: its first prompt is not the session's.
        let opening = self.opening.as_ref().filter(|_| !self.partial);
        AgentDetail {
            session_id: session_id.to_string(),
            first_prompt: opening.map(|(text, _)| typed_prompt(text)),
            first_prompt_at: opening.and_then(|(_, at)| *at),
            prompt: self
                .last_prompt
                .as_deref()
                .or(self.prompt.as_deref())
                .map(typed_prompt),
            prompt_at: self.prompt_at,
            activity: self.activity.iter().map(|a| a.event.clone()).collect(),
            // A tail read that never saw the prompt lost the start of the turn.
            activity_dropped: self.activity_dropped || (self.partial && self.prompt.is_none()),
            last_message: self.last_message.clone(),
            files_changed: self.files.clone(),
            subagents: Vec::new(),
            host: None,
            stats: self.usage_id.as_ref().map(|_| {
                let t = self.committed.add(self.current);
                SessionStats {
                    input_tokens: t.input,
                    output_tokens: t.output,
                    cache_read_tokens: t.cache_read,
                    cache_write_tokens: t.cache_write,
                    started_at: self.started_at,
                    turns: self.turns,
                    partial: self.partial,
                }
            }),
        }
    }
}

/// The path after "Output is being written to: " up to its `.output`.
fn output_path(text: &str) -> Option<PathBuf> {
    const MARK: &str = "Output is being written to: ";
    const EXT: &str = ".output";
    let rest = &text[text.find(MARK)? + MARK.len()..];
    let end = rest.find(EXT)? + EXT.len();
    Some(PathBuf::from(&rest[..end]))
}

fn entry_time(entry: &Value) -> Option<OffsetDateTime> {
    entry["timestamp"]
        .as_str()
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
}

/// Text of a user entry: the string content, else its text blocks joined.
fn user_text(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str() {
        return Some(s.to_string());
    }
    let texts: Vec<&str> = content
        .as_array()?
        .iter()
        .filter(|b| b["type"].as_str() == Some("text"))
        .filter_map(|b| b["text"].as_str())
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

fn is_sidechain(entry: &Value) -> bool {
    entry["isSidechain"].as_bool() == Some(true)
}

/// A user entry Claude Code wrote for a `<task-notification>`: by its
/// origin, else by its text.
fn is_task_notification(entry: &Value) -> bool {
    entry["origin"]["kind"].as_str() == Some("task-notification")
        || user_text(&entry["message"]["content"])
            .is_some_and(|t| t.trim_start().starts_with(TASK_NOTIFICATION))
}

/// User entries that are no prompt and never change state or title: meta
/// entries, compact summaries and local command caveats.
fn is_ignored_user(entry: &Value) -> bool {
    entry["isMeta"].as_bool() == Some(true)
        || entry["isCompactSummary"].as_bool() == Some(true)
        || user_text(&entry["message"]["content"])
            .is_some_and(|t| t.trim_start().starts_with(LOCAL_COMMAND_CAVEAT))
}

/// Title from a prompt: the command name of a slash command prompt
/// (`<command-name>/review</command-name>`), else its first line. `None`
/// when that is empty.
fn title_of(prompt: &str) -> Option<String> {
    let head = prompt.trim_start();
    let line = if head.starts_with("<command-") {
        tag_text(head, "command-name")
            .unwrap_or_default()
            .to_string()
    } else {
        first_line(prompt, TITLE_MAX_CHARS)
    };
    let line: String = line.trim().chars().take(TITLE_MAX_CHARS).collect();
    (!line.is_empty()).then_some(line)
}

/// A prompt as the user typed it: a slash command, stored as `<command-…>`
/// tags, becomes `/name args`; any other prompt stays as it is.
fn typed_prompt(prompt: &str) -> String {
    let name = if prompt.trim_start().starts_with("<command-") {
        tag_text(prompt, "command-name")
    } else {
        None
    };
    match name {
        Some(name) => format!(
            "{} {}",
            name.trim(),
            tag_text(prompt, "command-args").unwrap_or_default().trim()
        )
        .trim()
        .to_string(),
        None => prompt.to_string(),
    }
}

/// Text inside the first `<tag>…</tag>` of `s`.
pub(crate) fn tag_text<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let start = s.find(&open)? + open.len();
    let end = s[start..].find(&format!("</{tag}>"))? + start;
    Some(&s[start..end])
}

/// Question of an AskUserQuestion call; `None` for any other tool.
pub(crate) fn question_wait(name: &str, input: &Value) -> Option<AgentWait> {
    (name == ASK_USER_QUESTION).then(|| question_of(input))
}

/// One-line main argument of a pending tool call.
pub(crate) fn pending_input(name: &str, input: &Value) -> String {
    one_line(&input_summary(name, input), SUMMARY_MAX_CHARS)
}

fn question_of(input: &Value) -> AgentWait {
    let q = &input["questions"][0];
    AgentWait::Question {
        question: q["question"].as_str().unwrap_or_default().to_string(),
        options: q["options"]
            .as_array()
            .map(|o| {
                o.iter()
                    .filter_map(|o| o["label"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// Question of a `wrap_up` call: its non-empty `ask`, with each action's
/// label (or app action name) as the options.
fn handoff_of(input: &Value) -> Option<AgentWait> {
    let ask = input["ask"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let options = input["actions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|o| o["label"].as_str().or_else(|| o["action"].as_str()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some(AgentWait::Question {
        question: ask.to_string(),
        options,
    })
}

fn edit_counts(input: &Value) -> (u32, u32) {
    (
        count_lines(input["new_string"].as_str()),
        count_lines(input["old_string"].as_str()),
    )
}

fn count_lines(s: Option<&str>) -> u32 {
    s.map_or(0, |s| s.lines().count() as u32)
}

/// Main argument of a tool call, for the pending-tool hint.
fn input_summary(name: &str, input: &Value) -> String {
    let key = match name {
        "Bash" => "command",
        "Read" | "Edit" | "MultiEdit" | "Write" => "file_path",
        _ => return String::new(),
    };
    input[key].as_str().unwrap_or_default().to_string()
}

/// What a tool works on, for the panel; `None` when the argument is missing
/// or empty. Kept as is (newlines too) and cut at [`TARGET_MAX_CHARS`].
pub(crate) fn tool_target(name: &str, input: &Value) -> Option<String> {
    let key = match name {
        "Read" | "Edit" | "MultiEdit" | "Write" => "file_path",
        "NotebookEdit" => "notebook_path",
        "Bash" => "command",
        "Grep" | "Glob" => "pattern",
        "WebSearch" => "query",
        "WebFetch" => "url",
        "Agent" | "Task" => "description",
        _ => return None,
    };
    let s = input[key].as_str().filter(|s| !s.is_empty())?;
    Some(s.chars().take(TARGET_MAX_CHARS).collect())
}

pub(crate) fn tool_text(name: &str, input: &Value) -> String {
    let arg = input_summary(name, input);
    let text = match name {
        "Bash" => format!("Running {arg}"),
        "Read" => format!("Read {arg}"),
        "Edit" | "MultiEdit" => format!("Edited {arg}"),
        "Write" => format!("Created {arg}"),
        _ => name.to_string(),
    };
    one_line(&text, SUMMARY_MAX_CHARS)
}

/// Collapses whitespace and cuts to `max` characters.
fn one_line(s: &str, max: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

/// First non-empty line, cut to `max` characters.
fn first_line(s: &str, max: usize) -> String {
    let line = s.lines().map(str::trim).find(|l| !l.is_empty());
    line.unwrap_or_default().chars().take(max).collect()
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn model_window_by_id() {
        for id in [
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
            "claude-opus-4-6",
            "claude-sonnet-4-6",
            "claude-fable-5-2",
            "us.anthropic.claude-opus-4-8-v1",
        ] {
            assert_eq!(model_window(id), LARGE_CONTEXT_WINDOW, "{id}");
        }
        for id in [
            "claude-haiku-4-5",
            "claude-sonnet-4-5-20250929",
            "claude-opus-4-20250514",
            "claude-3-5-sonnet-20241022",
            "<synthetic>",
            "gpt-x",
        ] {
            assert_eq!(model_window(id), DEFAULT_CONTEXT_WINDOW, "{id}");
        }
    }
}
