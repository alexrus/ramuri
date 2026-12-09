use std::path::{Path, PathBuf};

use ramuri_core::agents::codex_transcript::CodexTracker;
use ramuri_core::agents::transcript::TranscriptState;
use ramuri_core::agents::{AgentWait, FileTouched, SubagentState};

const PARENT: &str = "00000000-0000-4000-8000-000000000001";
const CHILD: &str = "00000000-0000-4000-8000-000000000002";

fn load(text: &str) -> CodexTracker {
    let mut t = CodexTracker::new();
    for line in text.lines() {
        t.apply_line(line);
    }
    t
}

fn fixture(name: &str) -> CodexTracker {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/agents/codex")
        .join(name);
    load(&std::fs::read_to_string(path).unwrap())
}

#[test]
fn paginated_done() {
    let t = fixture("paginated_done.jsonl");
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.session_id.as_deref(), Some(PARENT));
    assert_eq!(v.title.as_deref(), Some("fix the build"));
    assert_eq!(v.cwd, Some(PathBuf::from("/w/repo")));
    assert_eq!(v.entrypoint.as_deref(), Some("codex_cli_rs"));
    assert_eq!(v.model.as_deref(), Some("gpt-test"));
    assert_eq!(v.permission_mode.as_deref(), Some("on-request"));
    assert_eq!(v.context_tokens, Some(21455));
    assert_eq!(v.context_window, Some(475000));
    assert!(v.context_window.is_some());
    assert_eq!(v.pending_tool, None);
    assert_eq!(v.cache_expires_at, None);
    assert_eq!(v.cache_ttl_secs, None);

    let meta = t.meta().unwrap();
    assert_eq!(meta.id, PARENT);
    assert_eq!(meta.source.as_deref(), Some("cli"));
    assert!(!meta.internal);

    let d = t.detail("s1");
    assert_eq!(d.session_id, "s1");
    assert_eq!(d.prompt.as_deref(), Some("fix the build"));
    assert_eq!(d.last_message.as_deref(), Some("The build passes now."));
    assert!(d.subagents.is_empty());
    assert_eq!(d.host, None);
    let stats = d.stats.unwrap();
    assert_eq!(stats.input_tokens, 21455 - 14720);
    assert_eq!(stats.cache_read_tokens, 14720);
    assert_eq!(stats.output_tokens, 85);
    assert_eq!(stats.turns, 1);
    assert!(!stats.partial);
}

#[test]
fn paginated_working() {
    let v = fixture("paginated_working.jsonl").view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.title.as_deref(), Some("fix the build"));
}

#[test]
fn interrupted() {
    let t = fixture("interrupted.jsonl");
    assert_eq!(t.view().state, TranscriptState::Done);
    assert_eq!(t.view().pending_tool, None);
    let d = t.detail("s1");
    assert_eq!(d.prompt.as_deref(), Some("now run the tests"));
    assert_eq!(d.last_message.as_deref(), Some("Running the tests."));
    assert!(d.activity.iter().all(|a| !a.pending));
}

#[test]
fn question() {
    let v = fixture("question.jsonl").view();
    assert_eq!(v.state, TranscriptState::AsksQuestion);
    assert_eq!(
        v.question,
        Some(AgentWait::Question {
            question: "Which database should I use?".to_string(),
            options: vec!["Postgres".to_string(), "SQLite".to_string()],
        })
    );
    assert_eq!(v.pending_tool, None);
}

#[test]
fn async_question_waits_after_turn_ends() {
    let v = fixture("question_async.jsonl").view();
    assert_eq!(v.state, TranscriptState::AsksQuestion);
    assert_eq!(
        v.question,
        Some(AgentWait::Question {
            question: "Which database should I use?".to_string(),
            options: vec!["Postgres".to_string(), "SQLite".to_string()],
        })
    );
    assert_eq!(v.pending_tool, None);
}

#[test]
fn async_question_answered_by_next_user_message() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agents/codex");
    let text = std::fs::read_to_string(dir.join("question_async.jsonl")).unwrap()
        + &std::fs::read_to_string(dir.join("question_async_answered.tail")).unwrap();
    let v = load(&text).view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.question, None);
}

#[test]
fn pending_tool() {
    let t = fixture("pending_tool.jsonl");
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Working);
    let (name, input) = v.pending_tool.unwrap();
    assert_eq!(name, "exec_command");
    assert_eq!(input, "cargo build");
    assert!(v.pending_since.is_some());
    let texts: Vec<(String, bool)> = t
        .detail("s1")
        .activity
        .into_iter()
        .map(|a| (a.text, a.pending))
        .collect();
    assert_eq!(
        texts,
        vec![
            ("git status".to_string(), false),
            ("cargo build".to_string(), true),
            ("update_plan".to_string(), true),
        ]
    );
}

#[test]
fn apply_patch() {
    let d = fixture("apply_patch.jsonl").detail("s1");
    assert_eq!(
        d.files_changed,
        vec![FileTouched {
            path: "src/a.rs".to_string(),
            added: 2,
            removed: 1,
        }]
    );
    assert_eq!(d.activity[0].text, "Edit src/a.rs");
    assert_eq!(d.last_message.as_deref(), Some("Renamed it."));
}

#[test]
fn legacy_turn() {
    let legacy = fixture("legacy_turn.jsonl").view();
    let paginated = fixture("paginated_done.jsonl").view();
    assert_eq!(legacy.state, TranscriptState::Done);
    assert_eq!(legacy.state, paginated.state);
    assert_eq!(legacy.title, paginated.title);
    assert_eq!(legacy.git_branch.as_deref(), Some("main"));
    assert_eq!(legacy.context_tokens, Some(9000));
    assert_eq!(legacy.context_window, Some(272000));
}

#[test]
fn legacy_turn_has_one_activity_line_per_reply() {
    let d = fixture("legacy_turn.jsonl").detail("s1");
    assert_eq!(d.activity.len(), 1);
    assert_eq!(d.activity[0].text, "The build passes now.");
    assert_eq!(d.prompt.as_deref(), Some("fix the build"));
}

#[test]
fn guardian() {
    let t = fixture("guardian.jsonl");
    let meta = t.meta().unwrap();
    assert!(meta.internal);
    assert_eq!(meta.parent_thread_id.as_deref(), Some(PARENT));
    assert_eq!(meta.source, None);
}

#[test]
fn child_spawn() {
    let t = fixture("child_spawn.jsonl");
    let meta = t.meta().unwrap();
    assert_eq!(meta.id, CHILD);
    assert_eq!(meta.parent_thread_id.as_deref(), Some(PARENT));
    assert_eq!(meta.nickname.as_deref(), Some("Ada"));
    assert_eq!(meta.role.as_deref(), Some("explorer"));
    assert!(!meta.internal);
    let info = t.subagent_info();
    assert_eq!(info.state, SubagentState::Done);
    assert_eq!(info.agent_id, CHILD);
    assert_eq!(info.description.as_deref(), Some("Ada"));
    assert_eq!(info.agent_type.as_deref(), Some("explorer"));
    assert_eq!(info.model.as_deref(), Some("gpt-test"));
    assert_eq!(info.steps, 1);
    assert_eq!(info.step_times.len(), 1);
    assert!(info.started_at.is_some());
    assert!(info.finished_at.is_some());
    assert_eq!(info.current, None);
    assert_eq!(info.recent.len(), 1);
    assert_eq!(info.recent[0].text, "rg config");
}

#[test]
fn child_running_until_turn_completes() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agents/codex/child_spawn.jsonl"),
    )
    .unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let t = load(&lines[..lines.len() - 1].join("\n"));
    let info = t.subagent_info();
    assert_eq!(info.state, SubagentState::Running);
    assert_eq!(info.finished_at, None);
}

#[test]
fn unknown_lines_are_ignored() {
    let mut t = fixture("paginated_done.jsonl");
    let view = t.view();
    let detail = t.detail("s1");
    t.apply_line(r#"{"type":"brand_new","payload":{}}"#);
    t.apply_line(r#"{"type":"event_msg","payload":{"type":"brand_new"}}"#);
    t.apply_line("not json");
    assert_eq!(t.view(), view);
    assert_eq!(t.detail("s1"), detail);
}

#[test]
fn empty_before_first_turn() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents/codex/paginated_done.jsonl"),
    )
    .unwrap();
    let t = load(text.lines().next().unwrap());
    assert_eq!(t.view().state, TranscriptState::Empty);
    assert_eq!(t.view().title, None);
    assert!(t.detail("s1").stats.is_none());
}

#[test]
fn index_title_wins() {
    let mut t = fixture("paginated_done.jsonl");
    t.set_index_title(Some("Named".to_string()));
    assert_eq!(t.view().title.as_deref(), Some("Named"));
    t.set_index_title(None);
    assert_eq!(t.view().title.as_deref(), Some("fix the build"));
}

#[test]
fn partial_marks_stats() {
    let mut t = CodexTracker::new();
    t.set_partial();
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents/codex/paginated_done.jsonl"),
    )
    .unwrap();
    for line in text.lines() {
        t.apply_line(line);
    }
    assert!(t.detail("s1").stats.unwrap().partial);
}

#[test]
fn desktop_exec_activity() {
    let t = fixture("desktop_exec.jsonl");
    assert_eq!(t.view().state, TranscriptState::Done);
    assert_eq!(t.view().entrypoint.as_deref(), Some("codex_work_desktop"));
    let texts: Vec<(String, bool)> = t
        .detail("s1")
        .activity
        .into_iter()
        .map(|a| (a.text, a.pending))
        .collect();
    assert_eq!(
        texts,
        vec![
            ("cargo build".to_string(), false),
            ("search".to_string(), false),
            ("git status".to_string(), false),
            ("The build passes.".to_string(), false),
        ]
    );
    assert!(t.detail("s1").files_changed.is_empty());
}

#[test]
fn desktop_exec_pending_call_hidden_from_activity() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents/codex/desktop_exec.jsonl"),
    )
    .unwrap();
    let head: Vec<&str> = text.lines().take(5).collect();
    let t = load(&head.join("\n"));
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.pending_tool.map(|p| p.0).as_deref(), Some("exec"));
    assert!(t.detail("s1").activity.is_empty());
}

/// `paginated_done.jsonl` lines `from..to`, as a tail window read them.
fn partial_tail(from: usize, to: usize) -> CodexTracker {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/agents/codex/paginated_done.jsonl"),
    )
    .unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let mut t = CodexTracker::new();
    t.set_partial();
    t.apply_line(lines[0]);
    for line in &lines[from..to] {
        t.apply_line(line);
    }
    t
}

#[test]
fn partial_tail_mid_turn_is_working() {
    // From the reply on, without `token_count` / `task_complete`: no `task_started`.
    let t = partial_tail(9, 12);
    assert_eq!(t.view().state, TranscriptState::Working);
    assert_eq!(t.view().cwd, Some(PathBuf::from("/w/repo")));
}

#[test]
fn partial_tail_ending_with_task_complete_is_done() {
    let t = partial_tail(9, 15);
    assert_eq!(t.view().state, TranscriptState::Done);
}
