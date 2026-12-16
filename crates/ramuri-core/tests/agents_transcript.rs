use std::path::{Path, PathBuf};

use ramuri_core::agents::transcript::{
    BackgroundAgent, BackgroundCommand, SessionTracker, SubagentLaunch, TranscriptState,
};
use ramuri_core::agents::{AgentEventKind, AgentWait, FileTouched};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

fn load(text: &str) -> SessionTracker {
    let mut t = SessionTracker::new();
    for line in text.lines() {
        t.apply_line(line);
    }
    t
}

fn fixture(name: &str) -> SessionTracker {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/agents")
        .join(name);
    load(&std::fs::read_to_string(path).unwrap())
}

fn ts(s: &str) -> OffsetDateTime {
    OffsetDateTime::parse(s, &Rfc3339).unwrap()
}

fn user(at: &str, text: &str) -> String {
    serde_json::json!({"type":"user","timestamp":at,"message":{"role":"user","content":text}})
        .to_string()
}

fn result(at: &str, id: &str) -> String {
    serde_json::json!({"type":"user","timestamp":at,"message":{"role":"user",
        "content":[{"type":"tool_result","tool_use_id":id,"content":"ok"}]}})
    .to_string()
}

fn assistant(at: &str, msg: &str, stop: Option<&str>, blocks: serde_json::Value) -> String {
    serde_json::json!({"type":"assistant","timestamp":at,"message":{"id":msg,"role":"assistant",
        "stop_reason":stop,"content":blocks}})
    .to_string()
}

fn tool(id: &str, name: &str, input: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"type":"tool_use","id":id,"name":name,"input":input})
}

#[test]
fn empty_file_is_empty() {
    let t = load("");
    assert_eq!(t.view().state, TranscriptState::Empty);
}

#[test]
fn prompt_then_pending_bash_is_working() {
    let v = fixture("working.jsonl").view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(
        v.pending_tool,
        Some(("Bash".to_string(), "npm test -- checkout".to_string()))
    );
    assert_eq!(v.pending_since, Some(ts("2026-11-20T10:00:05Z")));
    assert_eq!(v.session_id.as_deref(), Some("s-1"));
    assert_eq!(v.cwd, Some(PathBuf::from("/work/shop")));
    assert_eq!(v.git_branch.as_deref(), Some("fix/checkout"));
    assert_eq!(v.entrypoint.as_deref(), Some("cli"));
    assert_eq!(v.state_since, Some(ts("2026-11-20T10:00:00Z")));
    assert_eq!(v.last_entry_at, Some(ts("2026-11-20T10:00:05Z")));
}

#[test]
fn end_turn_is_done() {
    let t = fixture("done.jsonl");
    assert_eq!(t.view().state, TranscriptState::Done);
    assert_eq!(t.view().state_since, Some(ts("2026-11-20T10:00:10Z")));
    let d = t.detail("s-1");
    assert_eq!(
        d.last_message.as_deref(),
        Some("The expiry test is stricter now.")
    );
    assert_eq!(d.prompt.as_deref(), Some("Make the expiry test stricter"));
    assert_eq!(
        d.files_changed,
        vec![FileTouched {
            path: "tests/cart/expiry.test.ts".into(),
            added: 6,
            removed: 2
        }]
    );
}

#[test]
fn pending_ask_user_question() {
    let v = fixture("question.jsonl").view();
    assert_eq!(v.state, TranscriptState::AsksQuestion);
    assert_eq!(v.pending_tool, None);
    assert_eq!(
        v.question,
        Some(AgentWait::Question {
            question: "Where should sessions be stored?".into(),
            options: vec![
                "Database table".into(),
                "Redis".into(),
                "Signed cookie".into()
            ],
        })
    );
}

#[test]
fn parallel_tools_partial_results_stay_working() {
    let mut t = fixture("parallel_tools.jsonl");
    assert_eq!(t.view().state, TranscriptState::Working);
    assert_eq!(
        t.view().pending_tool,
        Some(("Read".to_string(), "src/b.ts".to_string()))
    );
    t.apply_line(&result("2026-11-20T10:00:07Z", "toolu_b"));
    assert_eq!(t.view().state, TranscriptState::Working);
    assert_eq!(t.view().pending_tool, None);
    t.apply_line(&assistant(
        "2026-11-20T10:00:09Z",
        "msg_2",
        Some("end_turn"),
        serde_json::json!([{"type":"text","text":"Done looking."}]),
    ));
    assert_eq!(t.view().state, TranscriptState::Done);
}

#[test]
fn streamed_lines_merge_by_message_id() {
    let t = fixture("streamed.jsonl");
    assert_eq!(t.view().state, TranscriptState::Done);
    let d = t.detail("s-1");
    let texts: Vec<_> = d
        .activity
        .iter()
        .filter(|e| e.kind == AgentEventKind::Text)
        .collect();
    assert_eq!(texts.len(), 1);
    assert!(texts[0].text.contains("The cart expires after a day."));
    assert!(texts[0].text.contains("Items are removed lazily."));
    assert_eq!(d.activity.len(), 1);
}

#[test]
fn null_stop_reason_alone_does_not_finish() {
    let mut t = fixture("streamed.jsonl");
    t.apply_line(&user("2026-11-20T10:01:00Z", "More"));
    t.apply_line(&assistant(
        "2026-11-20T10:01:02Z",
        "msg_9",
        None,
        serde_json::json!([{"type":"text","text":"Thinking aloud"}]),
    ));
    assert_eq!(t.view().state, TranscriptState::Working);
}

#[test]
fn sidechain_lines_ignored() {
    let t = fixture("sidechain.jsonl");
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.pending_tool, None);
    assert_eq!(v.last_entry_at, Some(ts("2026-11-20T10:00:05Z")));
    assert_eq!(t.detail("s-1").activity.len(), 1);
}

#[test]
fn custom_title_wins_over_prompt() {
    let mut t = fixture("done.jsonl");
    t.apply_line(r#"{"type":"custom-title","customTitle":"Strict expiry","sessionId":"s-1"}"#);
    assert_eq!(t.view().title.as_deref(), Some("Strict expiry"));
    t.apply_line(r#"{"type":"custom-title","customTitle":"Newer title","sessionId":"s-1"}"#);
    assert_eq!(t.view().title.as_deref(), Some("Newer title"));
}

#[test]
fn title_falls_back_to_first_prompt_one_line() {
    let mut t = load(&user(
        "2026-11-20T10:00:00Z",
        "First line of prompt\nsecond line",
    ));
    t.apply_line(&user("2026-11-20T10:05:00Z", "Another prompt"));
    assert_eq!(t.view().title.as_deref(), Some("First line of prompt"));
    let long = load(&user("2026-11-20T10:00:00Z", &"x".repeat(300)));
    assert_eq!(long.view().title.unwrap().chars().count(), 120);
}

#[test]
fn relocated_sets_cwd() {
    let mut t = fixture("done.jsonl");
    t.apply_line(r#"{"type":"relocated","relocatedCwd":"/work/shop-moved"}"#);
    assert_eq!(t.view().cwd, Some(PathBuf::from("/work/shop-moved")));
}

#[test]
fn cache_ttl_from_1h_creation() {
    let v = fixture("cache_1h.jsonl").view();
    assert_eq!(v.cache_ttl_secs, Some(3600));
    assert_eq!(
        v.cache_expires_at,
        Some(ts("2026-11-20T10:00:05Z") + Duration::hours(1))
    );
}

#[test]
fn cache_read_only_reuses_last_ttl() {
    let v = fixture("cache_read_only.jsonl").view();
    assert_eq!(v.cache_ttl_secs, Some(3600));
    assert_eq!(
        v.cache_expires_at,
        Some(ts("2026-11-20T10:10:05Z") + Duration::hours(1))
    );
}

#[test]
fn cache_defaults_to_5m() {
    let mut t = SessionTracker::new();
    t.apply_line(
        r#"{"type":"assistant","timestamp":"2026-11-20T10:00:05Z","message":{"id":"m","stop_reason":"end_turn","content":[],"usage":{"cache_read_input_tokens":9,"cache_creation":{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":0}}}}"#,
    );
    let v = t.view();
    assert_eq!(v.cache_ttl_secs, Some(300));
    assert_eq!(
        v.cache_expires_at,
        Some(ts("2026-11-20T10:00:05Z") + Duration::minutes(5))
    );
}

#[test]
fn cache_none_without_usage() {
    let v = fixture("question.jsonl").view();
    assert_eq!(v.cache_ttl_secs, None);
    assert_eq!(v.cache_expires_at, None);
}

#[test]
fn activity_capped_at_200_and_flagged() {
    let mut t = SessionTracker::new();
    t.apply_line(&user("2026-11-20T10:00:00Z", "Go"));
    for i in 0..205 {
        t.apply_line(&assistant(
            "2026-11-20T10:00:05Z",
            &format!("msg_{i}"),
            Some("tool_use"),
            serde_json::json!([tool(
                &format!("t{i}"),
                "Bash",
                serde_json::json!({"command": format!("echo {i}")})
            )]),
        ));
        t.apply_line(&result("2026-11-20T10:00:06Z", &format!("t{i}")));
    }
    let d = t.detail("s");
    assert_eq!(d.activity.len(), 200);
    assert_eq!(d.activity[0].text, "Running echo 5");
    assert_eq!(d.activity[199].text, "Running echo 204");
    assert!(d.activity.iter().all(|e| !e.pending));
    assert!(d.activity_dropped);
    t.apply_line(&user("2026-11-20T10:05:00Z", "Next"));
    assert!(!t.detail("s").activity_dropped);
}

#[test]
fn tail_without_prompt_counts_as_dropped() {
    let mut t = SessionTracker::new();
    t.set_partial();
    t.apply_line(&assistant(
        "2026-11-20T10:00:05Z",
        "m",
        None,
        serde_json::json!([{"type":"text","text":"Mid turn"}]),
    ));
    assert!(t.detail("s").activity_dropped);
    t.apply_line(&user("2026-11-20T10:05:00Z", "Next"));
    assert!(!t.detail("s").activity_dropped);
}

#[test]
fn tool_events_carry_name_and_target() {
    let cases = [
        (
            "Read",
            serde_json::json!({"file_path":"/w/a.rs"}),
            Some("/w/a.rs"),
        ),
        (
            "Edit",
            serde_json::json!({"file_path":"/w/b.rs"}),
            Some("/w/b.rs"),
        ),
        (
            "MultiEdit",
            serde_json::json!({"file_path":"/w/b.rs"}),
            Some("/w/b.rs"),
        ),
        (
            "Write",
            serde_json::json!({"file_path":"/w/c.rs"}),
            Some("/w/c.rs"),
        ),
        (
            "NotebookEdit",
            serde_json::json!({"notebook_path":"/w/n.ipynb"}),
            Some("/w/n.ipynb"),
        ),
        (
            "Bash",
            serde_json::json!({"command":"npm test"}),
            Some("npm test"),
        ),
        ("Grep", serde_json::json!({"pattern":"foo"}), Some("foo")),
        (
            "Glob",
            serde_json::json!({"pattern":"**/*.rs"}),
            Some("**/*.rs"),
        ),
        (
            "WebSearch",
            serde_json::json!({"query":"svelte"}),
            Some("svelte"),
        ),
        (
            "WebFetch",
            serde_json::json!({"url":"https://a.b"}),
            Some("https://a.b"),
        ),
        (
            "Agent",
            serde_json::json!({"description":"Find callers"}),
            Some("Find callers"),
        ),
        (
            "Task",
            serde_json::json!({"description":"Find callers"}),
            Some("Find callers"),
        ),
        ("TodoWrite", serde_json::json!({}), None),
        ("Bash", serde_json::json!({"command":""}), None),
    ];
    for (name, input, want) in cases {
        let mut t = SessionTracker::new();
        t.apply_line(&user("2026-11-20T10:00:00Z", "Go"));
        t.apply_line(&assistant(
            "2026-11-20T10:00:05Z",
            "m",
            Some("tool_use"),
            serde_json::json!([tool("a", name, input)]),
        ));
        let e = t.detail("s").activity[0].clone();
        assert_eq!(e.tool.as_deref(), Some(name));
        assert_eq!(e.target.as_deref(), want, "{name}");
    }
}

#[test]
fn long_target_is_cut() {
    let mut t = SessionTracker::new();
    t.apply_line(&user("2026-11-20T10:00:00Z", "Go"));
    t.apply_line(&assistant(
        "2026-11-20T10:00:05Z",
        "m",
        None,
        serde_json::json!([
            {"type":"text","text":"Hi"},
            tool("a", "Bash", serde_json::json!({"command": "x".repeat(5000)}))
        ]),
    ));
    let a = t.detail("s").activity;
    assert_eq!(a[0].tool, None);
    assert_eq!(a[0].target, None);
    assert_eq!(a[1].target.as_ref().unwrap().chars().count(), 1000);
}

#[test]
fn tool_summaries() {
    let mut t = SessionTracker::new();
    t.apply_line(&user("2026-11-20T10:00:00Z", "Go"));
    t.apply_line(&assistant(
        "2026-11-20T10:00:05Z",
        "m",
        Some("tool_use"),
        serde_json::json!([
            tool("a", "Read", serde_json::json!({"file_path":"a.rs"})),
            tool(
                "b",
                "Edit",
                serde_json::json!({"file_path":"b.rs","old_string":"x","new_string":"y\nz"})
            ),
            tool(
                "c",
                "MultiEdit",
                serde_json::json!({"file_path":"c.rs","edits":[
                {"old_string":"1","new_string":"1\n2"},{"old_string":"a\nb","new_string":"c"}]})
            ),
            tool(
                "d",
                "Write",
                serde_json::json!({"file_path":"d.rs","content":"l1\nl2\nl3"})
            ),
            tool("e", "Grep", serde_json::json!({"pattern":"foo"})),
            tool(
                "f",
                "Bash",
                serde_json::json!({"command": format!("echo {}", "y".repeat(300))})
            ),
        ]),
    ));
    let d = t.detail("s");
    let texts: Vec<_> = d.activity.iter().map(|e| e.text.clone()).collect();
    assert_eq!(
        &texts[..5],
        [
            "Read a.rs",
            "Edited b.rs",
            "Edited c.rs",
            "Created d.rs",
            "Grep"
        ]
    );
    assert_eq!(texts[5].chars().count(), 160);
    assert!(d.activity.iter().all(|e| e.pending));
    assert_eq!(
        d.files_changed,
        vec![
            FileTouched {
                path: "b.rs".into(),
                added: 2,
                removed: 1
            },
            FileTouched {
                path: "c.rs".into(),
                added: 3,
                removed: 3
            },
            FileTouched {
                path: "d.rs".into(),
                added: 3,
                removed: 0
            },
        ]
    );
}

#[test]
fn detail_keeps_the_first_prompt_in_full() {
    let mut t = load(&user("2026-11-20T10:00:00Z", "Build the cart\nwith tests"));
    t.apply_line(&user("2026-11-20T10:05:00Z", "Now fix the colors"));
    let d = t.detail("s");
    assert_eq!(
        d.first_prompt.as_deref(),
        Some("Build the cart\nwith tests")
    );
    assert_eq!(d.first_prompt_at, Some(ts("2026-11-20T10:00:00Z")));
    assert_eq!(d.prompt.as_deref(), Some("Now fix the colors"));
}

#[test]
fn slash_command_prompts_read_as_typed() {
    let mut t = load(&user(
        "2026-11-20T10:00:00Z",
        "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>PR 12\nbe strict</command-args>",
    ));
    let d = t.detail("s");
    assert_eq!(d.first_prompt.as_deref(), Some("/review PR 12\nbe strict"));
    assert_eq!(d.prompt.as_deref(), Some("/review PR 12\nbe strict"));
    for text in [
        "<command-name>/init</command-name>\n<command-message>init</command-message>\n<command-args></command-args>",
        "<command-name>/init</command-name>",
    ] {
        t.apply_line(&user("2026-11-20T10:05:00Z", text));
        assert_eq!(t.detail("s").prompt.as_deref(), Some("/init"));
    }
    // Tags quoted inside a normal message stay.
    let quoted = "it shows <command-name>/x</command-name>";
    t.apply_line(&user("2026-11-20T10:06:00Z", quoted));
    assert_eq!(t.detail("s").prompt.as_deref(), Some(quoted));
}

#[test]
fn tail_window_has_no_first_prompt() {
    let mut t = SessionTracker::new();
    t.set_partial();
    t.apply_line(&user("2026-11-20T10:05:00Z", "Now fix the colors"));
    let d = t.detail("s");
    assert_eq!(d.first_prompt, None);
    assert_eq!(d.first_prompt_at, None);
    assert_eq!(d.prompt.as_deref(), Some("Now fix the colors"));
}

#[test]
fn new_prompt_resets_turn() {
    let mut t = fixture("done.jsonl");
    t.apply_line(&user("2026-11-20T10:05:00Z", "Next task"));
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.state_since, Some(ts("2026-11-20T10:05:00Z")));
    let d = t.detail("s-1");
    assert!(d.activity.is_empty());
    assert!(d.files_changed.is_empty());
    assert_eq!(d.last_message, None);
    assert_eq!(d.prompt.as_deref(), Some("Next task"));
    assert_eq!(d.prompt_at, Some(ts("2026-11-20T10:05:00Z")));
}

#[test]
fn partial_last_line_is_ignored() {
    let mut t = fixture("working.jsonl");
    t.apply_line(
        "{\"type\":\"assistant\",\"message\":{\"id\":\"msg_9\",\"stop_reason\":\"end_turn\"",
    );
    t.apply_line("not json at all");
    assert_eq!(t.view().state, TranscriptState::Working);
}

#[test]
fn interrupt_ends_turn_as_done() {
    let t = fixture("interrupted.jsonl");
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.pending_tool, None);
    assert_eq!(v.state_since, Some(ts("2026-11-20T10:00:30Z")));
    let d = t.detail("s-1");
    assert_eq!(d.prompt.as_deref(), Some("Run the long job"));
    assert_eq!(d.activity.len(), 1);
    assert_eq!(d.activity[0].text, "Running sleep 600");
}

#[test]
fn interrupt_without_tool_result_clears_pending() {
    let mut t = fixture("working.jsonl");
    t.apply_line(&user(
        "2026-11-20T10:00:30Z",
        "[Request interrupted by user]",
    ));
    assert_eq!(t.view().state, TranscriptState::Done);
    assert_eq!(t.view().pending_tool, None);
}

#[test]
fn prompt_after_interrupt_starts_new_turn() {
    let mut t = fixture("interrupted.jsonl");
    t.apply_line(&user("2026-11-20T10:01:00Z", "Try again"));
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.state_since, Some(ts("2026-11-20T10:01:00Z")));
    assert!(t.detail("s-1").activity.is_empty());
}

fn user_with(at: &str, text: &str, extra: serde_json::Value) -> String {
    let mut v = serde_json::json!({"type":"user","timestamp":at,
        "message":{"role":"user","content":text}});
    for (k, val) in extra.as_object().unwrap() {
        v[k] = val.clone();
    }
    v.to_string()
}

const MODEL_COMMAND: &str =
    "<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args></command-args>";

#[test]
fn local_command_output_ends_turn_as_done() {
    let mut t = fixture("done.jsonl");
    t.apply_line(&user_with(
        "2026-11-20T10:05:00Z",
        "<local-command-caveat>Caveat: generated by local commands.</local-command-caveat>",
        serde_json::json!({"isMeta": true}),
    ));
    t.apply_line(&user("2026-11-20T10:05:00Z", MODEL_COMMAND));
    assert_eq!(t.view().state, TranscriptState::Working);
    t.apply_line(&user(
        "2026-11-20T10:05:01Z",
        "<local-command-stdout>Set model to opus</local-command-stdout>",
    ));
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.state_since, Some(ts("2026-11-20T10:05:01Z")));
    assert_eq!(v.pending_tool, None);
}

#[test]
fn local_command_stderr_ends_turn_and_keeps_activity() {
    let mut t = fixture("working.jsonl");
    t.apply_line(&user(
        "2026-11-20T10:00:30Z",
        "<local-command-stderr>Error: unknown model</local-command-stderr>",
    ));
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.pending_tool, None);
    let d = t.detail("s-1");
    assert!(!d.activity.is_empty());
    assert!(d.activity.iter().all(|a| !a.pending));
}

#[test]
fn caveat_and_compact_summary_do_not_change_state_or_title() {
    let mut t = fixture("done.jsonl");
    let before = t.view();
    t.apply_line(&user(
        "2026-11-20T10:06:00Z",
        "<local-command-caveat>Caveat: the messages below were generated by the user.</local-command-caveat>",
    ));
    t.apply_line(&user_with(
        "2026-11-20T10:07:00Z",
        "This session is being continued from a previous conversation.",
        serde_json::json!({"isCompactSummary": true}),
    ));
    t.apply_line(&user_with(
        "2026-11-20T10:08:00Z",
        "Base directory for this skill: /x",
        serde_json::json!({"isMeta": true}),
    ));
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.state_since, before.state_since);
    assert_eq!(v.title, before.title);
    assert_eq!(
        t.detail("s-1").prompt.as_deref(),
        Some("Make the expiry test stricter")
    );

    // As first entries they never become the title.
    let mut t = load(&user(
        "2026-11-20T10:00:00Z",
        "<local-command-caveat>Caveat</local-command-caveat>",
    ));
    t.apply_line(&user_with(
        "2026-11-20T10:00:01Z",
        "Summary of earlier work",
        serde_json::json!({"isCompactSummary": true}),
    ));
    assert_eq!(t.view().state, TranscriptState::Empty);
    assert_eq!(t.view().title, None);
    t.apply_line(&user("2026-11-20T10:00:02Z", "Real prompt"));
    assert_eq!(t.view().title.as_deref(), Some("Real prompt"));
}

#[test]
fn command_prompt_title_is_command_name() {
    let t = load(&user(
        "2026-11-20T10:00:00Z",
        "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>PR 12</command-args>",
    ));
    assert_eq!(t.view().state, TranscriptState::Working);
    assert_eq!(t.view().title.as_deref(), Some("/review"));
    let t = load(&user("2026-11-20T10:00:00Z", MODEL_COMMAND));
    assert_eq!(t.view().title.as_deref(), Some("/model"));
}

#[test]
fn whitespace_only_first_prompt_is_no_title() {
    let mut t = load(&user("2026-11-20T10:00:00Z", "  \n\t \n"));
    assert_eq!(t.view().title, None);
    t.apply_line(&user("2026-11-20T10:00:05Z", "Actual task"));
    assert_eq!(t.view().title.as_deref(), Some("Actual task"));
}

// Background subagents (spec 2026-11-29).

fn bg_ids(t: &SessionTracker) -> Vec<String> {
    t.view()
        .background
        .into_iter()
        .map(|b| b.agent_id)
        .collect()
}

const NOTE_A1: &str = "<task-notification>\n<task-id>a1</task-id>\n<tool-use-id>toolu_bg1</tool-use-id>\n<status>completed</status>\n</task-notification>";

#[test]
fn background_launch_then_end_turn_is_done_with_one_pending() {
    let v = fixture("bg_launched.jsonl").view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.pending_tool, None);
    assert_eq!(
        v.background,
        vec![BackgroundAgent {
            agent_id: "a1".into(),
            tool_use_id: Some("toolu_bg1".into()),
            launched_at: Some(ts("2026-11-20T10:00:03Z")),
            launch: SubagentLaunch {
                description: Some("Scan".into()),
                agent_type: Some("general-purpose".into()),
                model: None,
            },
        }]
    );
}

#[test]
fn notification_user_entry_closes_without_waking() {
    // Claude Code may write the notification after the turn ended and start
    // no turn for it: it changes no state, only the assistant reply does.
    let t = fixture("bg_notified.jsonl");
    let v = t.view();
    assert!(v.background.is_empty());
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.state_since, Some(ts("2026-11-20T10:00:05Z")));
    assert_eq!(v.last_entry_at, Some(ts("2026-11-20T10:00:05Z")));
    assert_eq!(v.title.as_deref(), Some("Scan the repo"));
    let d = t.detail("s-bg");
    assert_eq!(d.prompt.as_deref(), Some("Scan the repo"));
    assert_eq!(d.prompt_at, Some(ts("2026-11-20T10:00:00Z")));
    let texts: Vec<_> = d.activity.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["Agent", "Scanning in the background."]);
    assert_eq!(
        d.last_message.as_deref(),
        Some("Scanning in the background.")
    );
}

#[test]
fn assistant_reply_after_notification_resumes_same_turn() {
    let mut t = fixture("bg_notified.jsonl");
    t.apply_line(&assistant(
        "2026-11-20T10:00:23Z",
        "msg_3",
        Some("tool_use"),
        serde_json::json!([tool(
            "toolu_r",
            "Read",
            serde_json::json!({"file_path":"out.md"})
        )]),
    ));
    let v = t.view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.state_since, Some(ts("2026-11-20T10:00:23Z")));
    let d = t.detail("s-bg");
    assert_eq!(d.prompt.as_deref(), Some("Scan the repo"));
    let texts: Vec<_> = d.activity.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(
        texts,
        ["Agent", "Scanning in the background.", "Read out.md"]
    );
}

#[test]
fn queue_enqueue_closes_pending() {
    let t = fixture("bg_queue_enqueue.jsonl");
    assert!(bg_ids(&t).is_empty());
    assert_eq!(t.view().state, TranscriptState::Done);
    assert_eq!(t.view().last_entry_at, Some(ts("2026-11-20T10:00:05Z")));
}

#[test]
fn queued_command_attachment_closes_pending() {
    let t = fixture("bg_queued_attachment.jsonl");
    assert!(bg_ids(&t).is_empty());
    assert_eq!(t.view().state, TranscriptState::Working);
}

#[test]
fn two_launches_one_finished_by_tool_use_id() {
    let t = fixture("bg_two_one_done.jsonl");
    assert_eq!(bg_ids(&t), ["a2"]);
    assert_eq!(t.view().state, TranscriptState::Done);
}

#[test]
fn notification_without_ids_closes_nothing() {
    let t = fixture("bg_notice_no_ids.jsonl");
    assert_eq!(bg_ids(&t), ["a1"]);
    assert_eq!(t.view().state, TranscriptState::Done);
    assert_eq!(t.detail("s-bg").prompt.as_deref(), Some("Scan the repo"));
}

#[test]
fn new_prompt_keeps_background_pending() {
    let t = fixture("bg_new_prompt.jsonl");
    assert_eq!(bg_ids(&t), ["a1"]);
    assert_eq!(
        t.detail("s-bg").prompt.as_deref(),
        Some("Also check the docs")
    );
}

#[test]
fn notification_closes_even_when_meta() {
    let mut t = fixture("bg_launched.jsonl");
    t.apply_line(
        &serde_json::json!({"type":"user","isMeta":true,"timestamp":"2026-11-20T10:00:30Z",
            "origin":{"kind":"task-notification"},"message":{"role":"user","content":NOTE_A1}})
        .to_string(),
    );
    assert!(bg_ids(&t).is_empty());
    assert_eq!(t.detail("s-bg").prompt.as_deref(), Some("Scan the repo"));
}

#[test]
fn notification_text_without_origin_is_no_prompt() {
    let mut t = fixture("bg_launched.jsonl");
    t.apply_line(&user("2026-11-20T10:00:30Z", NOTE_A1));
    assert!(bg_ids(&t).is_empty());
    assert_eq!(t.view().state, TranscriptState::Done);
    assert_eq!(t.view().title.as_deref(), Some("Scan the repo"));
    assert_eq!(t.detail("s-bg").prompt.as_deref(), Some("Scan the repo"));
}

#[test]
fn sidechain_notification_closes_nothing() {
    let mut t = fixture("bg_launched.jsonl");
    t.apply_line(
        &serde_json::json!({"type":"queue-operation","operation":"enqueue","isSidechain":true,
            "timestamp":"2026-11-20T10:00:30Z","content":NOTE_A1})
        .to_string(),
    );
    t.apply_line(
        &serde_json::json!({"type":"attachment","isSidechain":true,"timestamp":"2026-11-20T10:00:31Z",
            "attachment":{"type":"queued_command","prompt":NOTE_A1}})
        .to_string(),
    );
    assert_eq!(bg_ids(&t), ["a1"]);
}

#[test]
fn queue_operation_other_than_enqueue_closes_nothing() {
    let mut t = fixture("bg_launched.jsonl");
    t.apply_line(
        &serde_json::json!({"type":"queue-operation","operation":"remove",
            "timestamp":"2026-11-20T10:00:30Z","content":NOTE_A1})
        .to_string(),
    );
    assert_eq!(bg_ids(&t), ["a1"]);
}

#[test]
fn sync_agent_result_is_not_background() {
    let mut t = load("");
    t.apply_line(&user("2026-11-20T10:00:00Z", "Go"));
    t.apply_line(&assistant(
        "2026-11-20T10:00:01Z",
        "msg_1",
        Some("tool_use"),
        serde_json::json!([tool("toolu_s", "Agent", serde_json::json!({"prompt":"x"}))]),
    ));
    t.apply_line(
        &serde_json::json!({"type":"user","timestamp":"2026-11-20T10:00:09Z",
            "toolUseResult":{"status":"completed","agentId":"s1"},
            "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_s","content":"ok"}]}})
        .to_string(),
    );
    assert!(bg_ids(&t).is_empty());
}

#[test]
fn interrupt_keeps_background_pending() {
    let mut t = fixture("bg_launched.jsonl");
    t.apply_line(&user(
        "2026-11-20T10:00:30Z",
        "[Request interrupted by user]",
    ));
    assert_eq!(bg_ids(&t), ["a1"]);
}

#[test]
fn relaunch_line_does_not_duplicate() {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agents/bg_launched.jsonl"),
    )
    .unwrap();
    let launch = text.lines().nth(2).unwrap();
    let mut t = load(&text);
    t.apply_line(launch);
    assert_eq!(bg_ids(&t), ["a1"]);
}

const WRAP_UP: &str = "mcp__ccd_turn__wrap_up";

fn wrap_up_turn(input: serde_json::Value) -> Vec<String> {
    vec![
        user("2026-01-01T00:00:00Z", "do it"),
        assistant(
            "2026-01-01T00:00:01Z",
            "m1",
            Some("tool_use"),
            serde_json::json!([tool("w1", WRAP_UP, input)]),
        ),
        result("2026-01-01T00:00:02Z", "w1"),
        assistant(
            "2026-01-01T00:00:03Z",
            "m2",
            Some("end_turn"),
            serde_json::json!([{"type":"text","text":"Done."}]),
        ),
    ]
}

#[test]
fn wrap_up_with_ask_is_question() {
    let lines = wrap_up_turn(serde_json::json!({
        "recap": "r",
        "ask": "Approve?",
        "actions": [{"label": "Yes"}, {"action": "commit"}]
    }));
    let v = load(&lines.join("\n")).view();
    assert_eq!(v.state, TranscriptState::AsksQuestion);
    assert_eq!(
        v.question,
        Some(AgentWait::Question {
            question: "Approve?".into(),
            options: vec!["Yes".into(), "commit".into()],
        })
    );
}

#[test]
fn wrap_up_without_ask_is_done() {
    let lines = wrap_up_turn(serde_json::json!({"recap": "r"}));
    let v = load(&lines.join("\n")).view();
    assert_eq!(v.state, TranscriptState::Done);
    assert_eq!(v.question, None);
    let lines = wrap_up_turn(serde_json::json!({"recap": "r", "ask": "  "}));
    assert_eq!(load(&lines.join("\n")).view().state, TranscriptState::Done);
}

#[test]
fn wrap_up_then_more_work_is_working() {
    let mut lines = wrap_up_turn(serde_json::json!({"recap": "r", "ask": "Approve?"}));
    lines.truncate(3);
    lines.push(assistant(
        "2026-01-01T00:00:03Z",
        "m2",
        Some("tool_use"),
        serde_json::json!([tool("b1", "Bash", serde_json::json!({"command": "ls"}))]),
    ));
    let v = load(&lines.join("\n")).view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.question, None);
}

#[test]
fn new_prompt_clears_wrap_up_question() {
    let mut lines = wrap_up_turn(serde_json::json!({"recap": "r", "ask": "Approve?"}));
    lines.push(user("2026-01-01T00:00:10Z", "yes"));
    let v = load(&lines.join("\n")).view();
    assert_eq!(v.state, TranscriptState::Working);
    assert_eq!(v.question, None);
}

#[test]
fn ended_background_keeps_status() {
    let v = fixture("bg_failed.jsonl").view();
    assert!(v.background.is_empty());
    assert_eq!(v.ended_background.len(), 1);
    assert_eq!(v.ended_background[0].agent_id, "a1");
    assert_eq!(v.ended_background[0].status, "failed");
    assert!(v.ended_background[0].ended_at.is_some());
}

#[test]
fn notified_background_is_completed() {
    let v = fixture("bg_notified.jsonl").view();
    assert_eq!(v.ended_background[0].status, "completed");
}

#[test]
fn foreground_agent_pending_listed() {
    let v = fixture("fg_pending.jsonl").view();
    assert_eq!(v.foreground.len(), 1);
    let f = &v.foreground[0];
    assert_eq!(
        (
            f.tool_use_id.as_str(),
            f.description.as_deref(),
            f.agent_type.as_deref(),
            f.model.as_deref()
        ),
        (
            "t1",
            Some("Find call sites"),
            Some("Explore"),
            Some("haiku")
        )
    );
}

#[test]
fn foreground_agent_gone_after_result() {
    let mut text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agents/fg_pending.jsonl"),
    )
    .unwrap();
    text.push_str(&result("2026-11-20T10:00:09.000Z", "t1"));
    assert!(load(&text).view().foreground.is_empty());
}

#[test]
fn async_launch_is_not_foreground() {
    assert!(fixture("bg_launched.jsonl").view().foreground.is_empty());
}

#[test]
fn task_tool_is_foreground_agent() {
    // Older Claude Code names the subagent tool `Task`.
    let v = fixture("fg_pending_task.jsonl").view();
    assert_eq!(v.foreground.len(), 1);
    let f = &v.foreground[0];
    assert_eq!(f.tool_use_id, "t1");
    assert_eq!(f.description.as_deref(), Some("Find call sites"));
    assert_eq!(f.agent_type.as_deref(), Some("Explore"));
}

/// An async launch of `a1` from tool use `toolu_l` with `input`, whose
/// `toolUseResult` carries `extra`.
fn launch_lines(input: serde_json::Value, extra: serde_json::Value) -> SessionTracker {
    let mut t = load("");
    t.apply_line(&user("2026-11-20T10:00:00Z", "Go"));
    t.apply_line(&assistant(
        "2026-11-20T10:00:01Z",
        "msg_1",
        Some("tool_use"),
        serde_json::json!([tool("toolu_l", "Agent", input)]),
    ));
    let mut result = serde_json::json!({"isAsync":true,"status":"async_launched","agentId":"a1"});
    for (k, v) in extra.as_object().unwrap() {
        result[k] = v.clone();
    }
    t.apply_line(
        &serde_json::json!({"type":"user","timestamp":"2026-11-20T10:00:02Z",
            "toolUseResult": result,
            "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_l","content":"ok"}]}})
        .to_string(),
    );
    t
}

#[test]
fn background_launch_keeps_tool_input() {
    let t = launch_lines(
        serde_json::json!({"description":"Scan","subagent_type":"Explore","model":"haiku","prompt":"x"}),
        serde_json::json!({}),
    );
    assert_eq!(
        t.view().background[0].launch,
        SubagentLaunch {
            description: Some("Scan".into()),
            agent_type: Some("Explore".into()),
            model: Some("haiku".into()),
        }
    );
}

#[test]
fn background_launch_falls_back_to_tool_use_result() {
    // No input fields: the async result's description and resolved model.
    let t = launch_lines(
        serde_json::json!({"prompt":"x"}),
        serde_json::json!({"description":"From result","resolvedModel":"claude-haiku"}),
    );
    let l = &t.view().background[0].launch;
    assert_eq!(l.description.as_deref(), Some("From result"));
    assert_eq!(l.agent_type, None);
    assert_eq!(l.model.as_deref(), Some("claude-haiku"));
}

#[test]
fn ended_background_keeps_launch() {
    let v = fixture("bg_notified.jsonl").view();
    assert_eq!(
        v.ended_background[0].launch.description.as_deref(),
        Some("Scan")
    );
    assert_eq!(
        v.ended_background[0].launch.agent_type.as_deref(),
        Some("general-purpose")
    );
}

/// A Bash tool use `toolu_c` whose result says it runs in the background as
/// `bash1`, writing to `/tmp/t/tasks/bash1.output`, then an end turn.
fn bg_command() -> SessionTracker {
    let mut t = load("");
    t.apply_line(&user("2026-11-20T10:00:00Z", "Run the tests"));
    t.apply_line(&assistant(
        "2026-11-20T10:00:01Z",
        "msg_1",
        Some("tool_use"),
        serde_json::json!([tool(
            "toolu_c",
            "Bash",
            serde_json::json!({"command":"cargo test","run_in_background":true})
        )]),
    ));
    t.apply_line(
        &serde_json::json!({"type":"user","timestamp":"2026-11-20T10:00:02Z",
            "toolUseResult": {"stdout":"","stderr":"","interrupted":false,"backgroundTaskId":"bash1"},
            "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_c",
                "content":"Command running in background with ID: bash1. Output is being written to: /tmp/t/tasks/bash1.output. You will be notified when it completes."}]}})
        .to_string(),
    );
    t.apply_line(&assistant(
        "2026-11-20T10:00:03Z",
        "msg_2",
        Some("end_turn"),
        serde_json::json!([{"type":"text","text":"Waiting for the tests."}]),
    ));
    t
}

#[test]
fn background_command_is_pending_after_end_turn() {
    let v = bg_command().view();
    assert_eq!(v.state, TranscriptState::Done);
    assert!(v.background.is_empty(), "not a subagent");
    assert_eq!(
        v.background_commands,
        vec![BackgroundCommand {
            task_id: "bash1".into(),
            tool_use_id: Some("toolu_c".into()),
            launched_at: Some(ts("2026-11-20T10:00:02Z")),
            output: Some(PathBuf::from("/tmp/t/tasks/bash1.output")),
        }]
    );
}

#[test]
fn notification_ends_background_command() {
    let mut t = bg_command();
    t.apply_line(
        &serde_json::json!({"type":"queue-operation","operation":"enqueue",
            "timestamp":"2026-11-20T10:01:00Z",
            "content":"<task-notification>\n<task-id>bash1</task-id>\n<tool-use-id>toolu_c</tool-use-id>\n<status>completed</status>\n</task-notification>"})
        .to_string(),
    );
    assert!(t.view().background_commands.is_empty());
}

#[test]
fn command_moved_to_background_after_timeout_is_pending() {
    let mut t = load("");
    t.apply_line(&user("2026-11-20T10:00:00Z", "Build"));
    t.apply_line(&assistant(
        "2026-11-20T10:00:01Z",
        "msg_1",
        Some("tool_use"),
        serde_json::json!([tool(
            "toolu_t",
            "Bash",
            serde_json::json!({"command":"cargo build"})
        )]),
    ));
    t.apply_line(
        &serde_json::json!({"type":"user","timestamp":"2026-11-20T10:02:01Z",
            "toolUseResult": {"stdout":"partial","backgroundTaskId":"bash2","timedOutAfterMs":120000},
            "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_t","content":"partial"}]}})
        .to_string(),
    );
    let v = t.view();
    assert_eq!(v.background_commands.len(), 1);
    assert_eq!(v.background_commands[0].task_id, "bash2");
    assert_eq!(v.background_commands[0].output, None);
}

// --- session info (model, mode, context, token totals) ---

fn assistant_u(at: &str, msg: &str, model: &str, usage: serde_json::Value) -> String {
    serde_json::json!({"type":"assistant","timestamp":at,"message":{"id":msg,"role":"assistant",
        "model":model,"stop_reason":"end_turn","usage":usage,
        "content":[{"type":"text","text":"ok"}]}})
    .to_string()
}

fn user_mode(at: &str, text: &str, mode: &str) -> String {
    serde_json::json!({"type":"user","timestamp":at,"permissionMode":mode,
        "message":{"role":"user","content":text}})
    .to_string()
}

fn u(i: u64, cw: u64, cr: u64, o: u64) -> serde_json::Value {
    serde_json::json!({"input_tokens":i,"cache_creation_input_tokens":cw,
        "cache_read_input_tokens":cr,"output_tokens":o})
}

#[test]
fn session_info_reads_model_mode_and_context() {
    let t = load(
        &[
            user_mode("2026-12-05T10:00:00Z", "hi", "auto"),
            assistant_u(
                "2026-12-05T10:00:05Z",
                "m1",
                "claude-opus-5-5",
                u(10, 1000, 40_000, 50),
            ),
        ]
        .join("\n"),
    );
    let v = t.view();
    assert_eq!(v.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(v.permission_mode.as_deref(), Some("auto"));
    assert_eq!(v.context_tokens, Some(41_010));
    assert_eq!(v.context_window, Some(1_000_000));
}

#[test]
fn same_message_id_counts_once_with_latest_usage() {
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "hi"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-opus-5-5",
                u(1, 100, 1000, 5),
            ),
            assistant_u(
                "2026-12-05T10:00:02Z",
                "m1",
                "claude-opus-5-5",
                u(1, 100, 1000, 20),
            ),
            assistant_u(
                "2026-12-05T10:00:03Z",
                "m2",
                "claude-opus-5-5",
                u(2, 10, 1100, 7),
            ),
        ]
        .join("\n"),
    );
    let s = t.detail("s").stats.unwrap();
    assert_eq!((s.input_tokens, s.output_tokens), (3, 27));
    assert_eq!((s.cache_read_tokens, s.cache_write_tokens), (2100, 110));
    assert_eq!(s.turns, 1);
    assert_eq!(s.started_at, Some(ts("2026-12-05T10:00:00Z")));
    assert!(!s.partial);
}

#[test]
fn new_prompt_does_not_recount_previous_message() {
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-opus-5-5",
                u(1, 0, 0, 10),
            ),
            user("2026-12-05T10:01:00Z", "b"),
            assistant_u(
                "2026-12-05T10:01:01Z",
                "m2",
                "claude-opus-5-5",
                u(1, 0, 0, 10),
            ),
        ]
        .join("\n"),
    );
    let s = t.detail("s").stats.unwrap();
    assert_eq!((s.output_tokens, s.turns), (20, 2));
}

#[test]
fn synthetic_message_keeps_model_and_context() {
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-opus-5-5",
                u(1, 0, 5000, 10),
            ),
            assistant_u("2026-12-05T10:00:02Z", "m2", "<synthetic>", u(0, 0, 0, 0)),
        ]
        .join("\n"),
    );
    let v = t.view();
    assert_eq!(v.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(v.context_tokens, Some(5001));
}

#[test]
fn window_turns_1m_after_crossing_200k_and_stays() {
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-sonnet-4-5",
                u(1, 0, 210_000, 1),
            ),
            assistant_u(
                "2026-12-05T10:00:02Z",
                "m2",
                "claude-sonnet-4-5",
                u(1, 0, 20_000, 1),
            ),
        ]
        .join("\n"),
    );
    assert_eq!(t.view().context_window, Some(1_000_000));
    assert_eq!(t.view().context_tokens, Some(20_001));
}

#[test]
fn sidechain_usage_is_not_counted() {
    let mut side: serde_json::Value = serde_json::from_str(&assistant_u(
        "2026-12-05T10:00:02Z",
        "s1",
        "claude-haiku-5-5",
        u(1, 0, 0, 500),
    ))
    .unwrap();
    side["isSidechain"] = serde_json::json!(true);
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-opus-5-5",
                u(1, 0, 0, 10),
            ),
            side.to_string(),
        ]
        .join("\n"),
    );
    assert_eq!(t.detail("s").stats.unwrap().output_tokens, 10);
    assert_eq!(t.view().model.as_deref(), Some("claude-opus-5-5"));
}

#[test]
fn no_reply_means_no_info() {
    let t = load(&user("2026-12-05T10:00:00Z", "a"));
    let v = t.view();
    assert_eq!(
        (v.model, v.context_tokens, v.context_window),
        (None, None, None)
    );
    assert_eq!(t.detail("s").stats, None);
}

#[test]
fn set_partial_marks_stats() {
    let mut t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-opus-5-5",
                u(1, 0, 0, 10),
            ),
        ]
        .join("\n"),
    );
    t.set_partial();
    assert!(t.detail("s").stats.unwrap().partial);
}

fn compact(at: &str, meta: serde_json::Value) -> String {
    serde_json::json!({"type":"system","subtype":"compact_boundary","isSidechain":false,
        "timestamp":at,"compactMetadata":meta})
    .to_string()
}

#[test]
fn compact_boundary_sets_context_to_post_tokens() {
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-sonnet-4-5",
                u(1, 0, 184_000, 1),
            ),
            compact(
                "2026-12-05T10:05:00Z",
                serde_json::json!({"trigger":"manual","preTokens":184_001,"postTokens":27_346}),
            ),
        ]
        .join("\n"),
    );
    let v = t.view();
    assert_eq!(v.context_tokens, Some(27_346));
    assert_eq!(v.context_window, Some(200_000));
}

#[test]
fn compact_boundary_pre_tokens_over_200k_mean_1m_window() {
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            compact(
                "2026-12-05T10:05:00Z",
                serde_json::json!({"trigger":"auto","preTokens":447_420,"postTokens":27_346}),
            ),
            assistant_u(
                "2026-12-05T10:06:00Z",
                "m2",
                "claude-sonnet-4-5",
                u(1, 0, 30_000, 1),
            ),
        ]
        .join("\n"),
    );
    assert_eq!(t.view().context_window, Some(1_000_000));
}

#[test]
fn compact_boundary_without_post_tokens_hides_context() {
    let t = load(
        &[
            user("2026-12-05T10:00:00Z", "a"),
            assistant_u(
                "2026-12-05T10:00:01Z",
                "m1",
                "claude-opus-5-5",
                u(1, 0, 184_000, 1),
            ),
            compact(
                "2026-12-05T10:05:00Z",
                serde_json::json!({"trigger":"manual"}),
            ),
        ]
        .join("\n"),
    );
    let v = t.view();
    assert_eq!((v.context_tokens, v.context_window), (None, None));
    assert_eq!(v.model.as_deref(), Some("claude-opus-5-5"));
}
