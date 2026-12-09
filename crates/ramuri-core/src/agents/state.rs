//! Hook events and the merge of hooks with the transcript view into an
//! agent's final state. Pure: the service feeds it files and clock values.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde_json::Value;
use time::OffsetDateTime;

use super::transcript::{pending_input, question_wait, TranscriptState, TranscriptView};
use super::{AgentState, AgentWait, MAY_NEED_YOU_AFTER, STALE_AFTER};

/// What a hook reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookKind {
    PromptSubmit,
    Permission {
        message: String,
    },
    /// `PreToolUse`: a tool call is about to run. Claude Code writes the
    /// call to the transcript only once it resolves, so while a dialog is
    /// open this is the only place that names the tool or the question.
    ToolStart {
        tool: String,
        input: String,
        /// Set for AskUserQuestion.
        question: Option<AgentWait>,
    },
    /// A permission prompt for the tool of the preceding [`HookKind::ToolStart`]
    /// (made by [`merge_hook`]; Claude Code's own message names no tool).
    ToolPermission {
        tool: String,
        input: String,
    },
    ToolDone,
    Stop,
    SessionEnd,
    Other,
}

/// One parsed hook drop file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookEvent {
    pub session_id: String,
    pub cwd: Option<PathBuf>,
    /// The session's transcript; tells which Claude dir it belongs to.
    pub transcript_path: Option<PathBuf>,
    pub kind: HookKind,
    /// When the hook ran.
    pub at: OffsetDateTime,
    /// The subagent the hook ran for (`agent_id`), when Claude Code sends one.
    pub agent_id: Option<String>,
    /// The process that ran the hook (Codex: `$PPID` from the file name).
    pub pid: Option<u32>,
}

/// Parses a drop file (the hook's stdin JSON). `at` is the file's mtime.
/// `None` for invalid JSON or a missing session id.
pub fn parse_hook_file(bytes: &[u8], at: OffsetDateTime) -> Option<HookEvent> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let str_of = |key: &str| v.get(key).and_then(Value::as_str);
    let session_id = str_of("session_id").filter(|s| !s.is_empty())?.to_string();
    let kind = match str_of("hook_event_name").unwrap_or_default() {
        "UserPromptSubmit" => HookKind::PromptSubmit,
        "PreToolUse" => {
            let tool = str_of("tool_name").unwrap_or_default();
            let input = v.get("tool_input").unwrap_or(&Value::Null);
            HookKind::ToolStart {
                tool: tool.to_string(),
                input: pending_input(tool, input),
                question: question_wait(tool, input),
            }
        }
        "PostToolUse" => HookKind::ToolDone,
        "Stop" => HookKind::Stop,
        "SessionEnd" => HookKind::SessionEnd,
        "Notification" => {
            let message = str_of("message").unwrap_or_default();
            let is_permission = match str_of("notification_type") {
                Some(t) => t == "permission_prompt",
                None => message.contains("permission"),
            };
            if is_permission {
                HookKind::Permission {
                    message: message.to_string(),
                }
            } else {
                HookKind::Other
            }
        }
        _ => HookKind::Other,
    };
    Some(HookEvent {
        session_id,
        cwd: str_of("cwd").filter(|s| !s.is_empty()).map(PathBuf::from),
        transcript_path: str_of("transcript_path")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from),
        kind,
        at,
        agent_id: str_of("agent_id")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        pid: None,
    })
}

/// Parses a Codex drop file (the hook's stdin JSON). `at` is the file's
/// mtime, `pid` the process named in the file name. `PermissionRequest`
/// names its tool, `Interrupt` ends the turn like `Stop`; `SessionStart`
/// is [`HookKind::Other`] (it only carries the pid). `None` for invalid
/// JSON or a missing session id.
pub fn parse_codex_hook_file(
    bytes: &[u8],
    at: OffsetDateTime,
    pid: Option<u32>,
) -> Option<HookEvent> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let str_of = |key: &str| v.get(key).and_then(Value::as_str);
    let session_id = str_of("session_id").filter(|s| !s.is_empty())?.to_string();
    let tool = str_of("tool_name").unwrap_or_default();
    let input = v.get("tool_input").unwrap_or(&Value::Null);
    let kind = match str_of("hook_event_name").unwrap_or_default() {
        "UserPromptSubmit" => HookKind::PromptSubmit,
        "PreToolUse" => HookKind::ToolStart {
            tool: tool.to_string(),
            input: pending_input(tool, input),
            question: None,
        },
        "PermissionRequest" => HookKind::ToolPermission {
            tool: tool.to_string(),
            input: pending_input(tool, input),
        },
        "PostToolUse" => HookKind::ToolDone,
        "Stop" | "Interrupt" => HookKind::Stop,
        "SessionEnd" => HookKind::SessionEnd,
        _ => HookKind::Other,
    };
    Some(HookEvent {
        session_id,
        cwd: str_of("cwd").filter(|s| !s.is_empty()).map(PathBuf::from),
        transcript_path: str_of("transcript_path")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from),
        kind,
        at,
        agent_id: str_of("agent_id")
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        pid,
    })
}

/// The session's state-bearing hook once `ev` (newer than `prev`, never
/// [`HookKind::Other`]) arrives. While the main session (no `agent_id`)
/// waits on you (a question from a [`HookKind::ToolStart`] or a permission
/// prompt), a subagent's tool hooks keep that wait; a subagent's permission
/// prompt still replaces it. The generic permission prompt a question
/// dialog fires keeps the question. A main permission prompt after another
/// main tool start becomes [`HookKind::ToolPermission`] for that tool.
pub fn merge_hook(prev: Option<&HookEvent>, ev: HookEvent) -> HookEvent {
    let Some(prev) = prev.filter(|p| p.agent_id.is_none()) else {
        return ev;
    };
    let main_waits = matches!(
        prev.kind,
        HookKind::ToolStart {
            question: Some(_),
            ..
        } | HookKind::Permission { .. }
            | HookKind::ToolPermission { .. }
    );
    let subagent_tool =
        ev.agent_id.is_some() && matches!(ev.kind, HookKind::ToolStart { .. } | HookKind::ToolDone);
    if main_waits && subagent_tool {
        return prev.clone();
    }
    let main_permission = matches!(ev.kind, HookKind::Permission { .. }) && ev.agent_id.is_none();
    match &prev.kind {
        HookKind::ToolStart {
            question: Some(_), ..
        } if main_permission => prev.clone(),
        HookKind::ToolStart {
            tool,
            input,
            question: None,
        } if main_permission => HookEvent {
            kind: HookKind::ToolPermission {
                tool: tool.clone(),
                input: input.clone(),
            },
            ..ev
        },
        _ => ev,
    }
}

/// Final state of one session.
#[derive(Clone, Debug, PartialEq)]
pub struct Derived {
    pub state: AgentState,
    pub wait: Option<AgentWait>,
    pub may_need_you: bool,
    pub closed: bool,
    pub stale: bool,
    pub state_since: OffsetDateTime,
    /// Pending background subagents; 0 when closed.
    pub background_agents: u32,
    /// Pending background commands; 0 when closed.
    pub background_commands: u32,
    /// Working only because background subagents still run (its own turn ended).
    pub waiting_for_background: bool,
}

/// What the service knows of a session's background subagents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Background {
    /// Still running (see [`pending_background`]).
    pub pending: u32,
    /// Background commands still running (see [`pending_commands`]).
    pub commands: u32,
    /// Newest mtime of the session's subagent files.
    pub last_file_at: Option<OffsetDateTime>,
}

/// Background subagents of the transcript that still run: not finished
/// (per their `meta.json`), once the session was closed launched after that
/// (closing Claude Code ends them), and with a sign of life (launch or
/// newest file mtime in `file_at`, by agent id) within [`STALE_AFTER`] of
/// `now`, so one killed without a notification stops counting. A launch
/// without a time counts only while the session was never closed and no
/// file of it is stale.
pub fn pending_background(
    view: &TranscriptView,
    finished: &HashSet<String>,
    closed_at: Option<OffsetDateTime>,
    file_at: &HashMap<String, OffsetDateTime>,
    now: OffsetDateTime,
) -> u32 {
    let after_close = |launched: Option<OffsetDateTime>| match closed_at {
        None => true,
        Some(c) => launched.is_some_and(|l| l > c),
    };
    let alive = |id: &str, launched: Option<OffsetDateTime>| {
        let last = launched.max(file_at.get(id).copied());
        last.is_none_or(|l| l + STALE_AFTER > now)
    };
    view.background
        .iter()
        .filter(|b| {
            !finished.contains(&b.agent_id)
                && after_close(b.launched_at)
                && alive(&b.agent_id, b.launched_at)
        })
        .count() as u32
}

/// Background commands of the transcript that still run: once the session
/// was closed launched after that, and with a sign of life (launch or newest
/// output file mtime in `file_at`, by task id) within [`STALE_AFTER`] of
/// `now`, like [`pending_background`].
pub fn pending_commands(
    view: &TranscriptView,
    closed_at: Option<OffsetDateTime>,
    file_at: &HashMap<String, OffsetDateTime>,
    now: OffsetDateTime,
) -> u32 {
    view.background_commands
        .iter()
        .filter(|c| match closed_at {
            None => true,
            Some(closed) => c.launched_at.is_some_and(|l| l > closed),
        })
        .filter(|c| {
            let last = c.launched_at.max(file_at.get(&c.task_id).copied());
            last.is_none_or(|l| l + STALE_AFTER > now)
        })
        .count() as u32
}

/// Merges the transcript view with the newest state-bearing hook event of
/// the session (`last_hook`; an [`HookKind::Other`] there is ignored).
/// `last_hook_at` is the time of the newest hook of any kind, used only to
/// keep a working session from going stale. `hooks_active`: hooks are
/// installed and this session sent at least one hook event (sessions started
/// before Install never do). A done session with pending `background`
/// subagents is working (since its turn ended); their files count as activity
/// for the stale rule. `None` when the transcript is empty and no hook
/// counts.
pub fn derive(
    view: &TranscriptView,
    last_hook: Option<&HookEvent>,
    last_hook_at: Option<OffsetDateTime>,
    closed_at: Option<OffsetDateTime>,
    background: Background,
    hooks_active: bool,
    now: OffsetDateTime,
) -> Option<Derived> {
    let newer_than_entry = |t: OffsetDateTime| view.last_entry_at.is_none_or(|e| t > e);
    // A hook counts only while no transcript entry is newer than it.
    // A tool or stop hook never hides a pending question: the transcript owns
    // that state (a `wrap_up` question is asked by a turn that has ended).
    // Nor does the session's own permission hook while no other tool waits:
    // in the terminal Claude Code shows AskUserQuestion through its
    // permission dialog and fires a generic `permission_prompt` for it.
    // A subagent's prompt (it carries `agent_id`) still wins.
    let asks_question = view.state == TranscriptState::AsksQuestion;
    let hook = last_hook.filter(|h| {
        h.kind != HookKind::Other
            && newer_than_entry(h.at)
            && !(matches!(
                h.kind,
                HookKind::ToolDone | HookKind::Stop | HookKind::ToolStart { question: None, .. }
            ) && asks_question)
            && !(matches!(h.kind, HookKind::Permission { .. })
                && asks_question
                && view.pending_tool.is_none()
                && h.agent_id.is_none())
    });

    // closed_at stays sticky until a newer entry or prompt hook.
    let reopened = |c: OffsetDateTime| {
        view.last_entry_at.is_some_and(|e| e > c)
            || hook.is_some_and(|h| h.kind == HookKind::PromptSubmit && h.at > c)
    };
    let sticky_closed = closed_at.filter(|c| !reopened(*c));
    if let Some(c) = sticky_closed {
        return Some(done(c, true));
    }

    let transcript_since = || view.state_since.or(view.last_entry_at).unwrap_or(now);
    let transcript_working = view.state == TranscriptState::Working;

    let (mut state, wait, since) = match hook.map(|h| (&h.kind, h.at)) {
        Some((HookKind::Permission { message }, at)) => {
            let (tool, input) = view
                .pending_tool
                .clone()
                .unwrap_or_else(|| ("Tool".to_string(), message.clone()));
            (
                AgentState::NeedsPermission,
                Some(AgentWait::Permission { tool, input }),
                at,
            )
        }
        Some((HookKind::ToolPermission { tool, input }, at)) => (
            AgentState::NeedsPermission,
            Some(AgentWait::Permission {
                tool: tool.clone(),
                input: input.clone(),
            }),
            at,
        ),
        Some((
            HookKind::ToolStart {
                question: Some(q), ..
            },
            at,
        )) => (AgentState::AsksQuestion, Some(q.clone()), at),
        Some((HookKind::PromptSubmit | HookKind::ToolDone | HookKind::ToolStart { .. }, at)) => {
            let since = if transcript_working {
                transcript_since()
            } else {
                at
            };
            (AgentState::Working, None, since)
        }
        Some((HookKind::Stop, at)) => (AgentState::Done, None, at),
        Some((HookKind::SessionEnd, at)) => return Some(done(at, true)),
        Some((HookKind::Other, _)) | None => match view.state {
            TranscriptState::Empty => return None,
            TranscriptState::Working => (AgentState::Working, None, transcript_since()),
            TranscriptState::AsksQuestion => (
                AgentState::AsksQuestion,
                view.question.clone(),
                view.pending_since.unwrap_or_else(transcript_since),
            ),
            TranscriptState::Done => (AgentState::Done, None, transcript_since()),
        },
    };

    let waiting_for_background =
        state == AgentState::Done && background.pending + background.commands > 0;
    if waiting_for_background {
        state = AgentState::Working;
    }

    if state == AgentState::Working {
        let last_activity = [
            view.last_entry_at,
            last_hook.map(|h| h.at),
            last_hook_at,
            background.last_file_at,
        ]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(since);
        if last_activity + STALE_AFTER <= now {
            return Some(Derived {
                stale: true,
                background_agents: background.pending,
                background_commands: background.commands,
                ..done(last_activity, false)
            });
        }
    }

    let may_need_you = !hooks_active
        && state == AgentState::Working
        && view
            .pending_since
            .is_some_and(|p| p + MAY_NEED_YOU_AFTER <= now);
    Some(Derived {
        state,
        wait,
        may_need_you,
        closed: false,
        stale: false,
        state_since: since,
        background_agents: background.pending,
        background_commands: background.commands,
        waiting_for_background,
    })
}

fn done(since: OffsetDateTime, closed: bool) -> Derived {
    Derived {
        state: AgentState::Done,
        wait: None,
        may_need_you: false,
        closed,
        stale: false,
        state_since: since,
        background_agents: 0,
        background_commands: 0,
        waiting_for_background: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    #[test]
    fn codex_permission_request_maps_to_tool_permission() {
        let json = serde_json::json!({
            "session_id": "t1", "transcript_path": null, "cwd": "/w/repo",
            "hook_event_name": "PermissionRequest", "turn_id": "u1",
            "tool_name": "Bash", "tool_input": {"command": "rm -rf build"}
        });
        let ev = parse_codex_hook_file(json.to_string().as_bytes(), at(), Some(42)).unwrap();
        assert_eq!(ev.session_id, "t1");
        assert_eq!(ev.transcript_path, None);
        assert_eq!(ev.cwd, Some(PathBuf::from("/w/repo")));
        assert_eq!(ev.pid, Some(42));
        assert_eq!(
            ev.kind,
            HookKind::ToolPermission {
                tool: "Bash".into(),
                input: pending_input("Bash", &serde_json::json!({"command": "rm -rf build"})),
            }
        );
    }

    #[test]
    fn codex_interrupt_is_stop() {
        for name in ["Interrupt", "Stop"] {
            let json = serde_json::json!({"session_id": "t1", "hook_event_name": name});
            let ev = parse_codex_hook_file(json.to_string().as_bytes(), at(), None).unwrap();
            assert_eq!(ev.kind, HookKind::Stop, "{name}");
        }
        let kind = |name: &str| {
            let json = serde_json::json!({"session_id": "t1", "hook_event_name": name,
                "tool_name": "exec_command", "tool_input": {"cmd": "ls"}});
            parse_codex_hook_file(json.to_string().as_bytes(), at(), None).map(|e| e.kind)
        };
        assert_eq!(kind("UserPromptSubmit"), Some(HookKind::PromptSubmit));
        assert!(matches!(
            kind("PreToolUse"),
            Some(HookKind::ToolStart { question: None, .. })
        ));
        assert_eq!(kind("PostToolUse"), Some(HookKind::ToolDone));
        assert_eq!(kind("SessionEnd"), Some(HookKind::SessionEnd));
        assert_eq!(kind("Notification"), Some(HookKind::Other));
    }

    #[test]
    fn codex_session_start_is_other_with_pid() {
        let json = serde_json::json!({"session_id": "t1", "hook_event_name": "SessionStart",
            "agent_id": "a1"});
        let ev = parse_codex_hook_file(json.to_string().as_bytes(), at(), Some(7)).unwrap();
        assert_eq!(ev.kind, HookKind::Other);
        assert_eq!(ev.pid, Some(7));
        assert_eq!(ev.at, at());
        assert_eq!(ev.agent_id.as_deref(), Some("a1"));
        assert!(parse_codex_hook_file(b"{\"hook_event_name\":\"Stop\"}", at(), None).is_none());
        assert!(parse_codex_hook_file(b"not json", at(), None).is_none());
    }
}
