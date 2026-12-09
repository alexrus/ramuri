use std::collections::{HashMap, HashSet};

use ramuri_core::agents::state::{
    derive, merge_hook, parse_hook_file, pending_background, pending_commands, Background, Derived,
    HookEvent, HookKind,
};
use ramuri_core::agents::transcript::{
    BackgroundAgent, BackgroundCommand, TranscriptState, TranscriptView,
};
use ramuri_core::agents::{AgentState, AgentWait, STALE_AFTER};
use time::{Duration, OffsetDateTime};

fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn at(secs: i64) -> OffsetDateTime {
    t0() + Duration::seconds(secs)
}

fn view(state: TranscriptState, last_entry: Option<i64>) -> TranscriptView {
    TranscriptView {
        session_id: Some("s1".into()),
        cwd: None,
        title: None,
        entrypoint: None,
        git_branch: None,
        state,
        last_entry_at: last_entry.map(at),
        state_since: last_entry.map(at),
        pending_tool: None,
        pending_since: None,
        question: None,
        cache_expires_at: None,
        cache_ttl_secs: None,
        background: vec![],
        ended_background: vec![],
        background_commands: vec![],
        foreground: vec![],
        model: None,
        permission_mode: None,
        context_tokens: None,
        context_window: None,
    }
}

fn hook(kind: HookKind, secs: i64) -> HookEvent {
    HookEvent {
        session_id: "s1".into(),
        cwd: None,
        transcript_path: None,
        kind,
        at: at(secs),
        agent_id: None,
        pid: None,
    }
}

fn permission(secs: i64) -> HookEvent {
    hook(
        HookKind::Permission {
            message: "Claude needs your permission to use Bash".into(),
        },
        secs,
    )
}

#[test]
fn parse_permission_notification() {
    let json = br#"{"hook_event_name":"Notification","session_id":"s1","cwd":"/tmp/x","transcript_path":"/t.jsonl","notification_type":"permission_prompt","message":"needs ok"}"#;
    let ev = parse_hook_file(json, at(5)).unwrap();
    assert_eq!(ev.session_id, "s1");
    assert_eq!(ev.cwd.as_deref(), Some(std::path::Path::new("/tmp/x")));
    assert_eq!(
        ev.kind,
        HookKind::Permission {
            message: "needs ok".into()
        }
    );
    assert_eq!(ev.at, at(5));
    assert_eq!(ev.agent_id, None);
}

#[test]
fn parse_permission_agent_id() {
    let json = br#"{"hook_event_name":"Notification","session_id":"s1","notification_type":"permission_prompt","message":"m","agent_id":"a1"}"#;
    let ev = parse_hook_file(json, at(5)).unwrap();
    assert_eq!(ev.agent_id.as_deref(), Some("a1"));
}

#[test]
fn parse_notification_message_fallback() {
    let json = br#"{"hook_event_name":"Notification","session_id":"s1","message":"Claude needs your permission to use Bash"}"#;
    let ev = parse_hook_file(json, at(5)).unwrap();
    assert!(matches!(ev.kind, HookKind::Permission { .. }));
    let idle = br#"{"hook_event_name":"Notification","session_id":"s1","notification_type":"idle_prompt","message":"waiting"}"#;
    assert_eq!(parse_hook_file(idle, at(5)).unwrap().kind, HookKind::Other);
}

#[test]
fn parse_other_events() {
    let p = |name: &str| {
        let json = format!(r#"{{"hook_event_name":"{name}","session_id":"s1"}}"#);
        parse_hook_file(json.as_bytes(), at(1)).unwrap().kind
    };
    assert_eq!(p("UserPromptSubmit"), HookKind::PromptSubmit);
    assert_eq!(p("PostToolUse"), HookKind::ToolDone);
    assert_eq!(p("Stop"), HookKind::Stop);
    assert_eq!(p("SessionEnd"), HookKind::SessionEnd);
    assert_eq!(p("PreCompact"), HookKind::Other);
}

#[test]
fn parse_garbage_is_none() {
    assert!(parse_hook_file(b"not json", at(1)).is_none());
    assert!(parse_hook_file(br#"{"hook_event_name":"Stop"}"#, at(1)).is_none());
    assert!(parse_hook_file(br#"{"hook_event_name":"Stop","session_id":""}"#, at(1)).is_none());
}

#[test]
fn transcript_entry_after_permission_clears_it() {
    let v = view(TranscriptState::Working, Some(20));
    let d = derive(
        &v,
        Some(&permission(10)),
        None,
        None,
        Background::default(),
        true,
        at(25),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert_eq!(d.wait, None);
}

#[test]
fn permission_newer_than_transcript_wins() {
    let mut v = view(TranscriptState::Working, Some(20));
    v.pending_tool = Some((
        "Bash".into(),
        "stripe listen --forward-to localhost:8080/api/webhooks/stripe".into(),
    ));
    v.pending_since = Some(at(20));
    let d = derive(
        &v,
        Some(&permission(30)),
        None,
        None,
        Background::default(),
        true,
        at(35),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::NeedsPermission);
    assert_eq!(
        d.wait,
        Some(AgentWait::Permission {
            tool: "Bash".into(),
            input: "stripe listen --forward-to localhost:8080/api/webhooks/stripe".into()
        })
    );
    assert_eq!(d.state_since, at(30));
    assert!(!d.stale);
}

#[test]
fn permission_without_pending_tool_uses_message() {
    let v = view(TranscriptState::Working, Some(20));
    let d = derive(
        &v,
        Some(&permission(30)),
        None,
        None,
        Background::default(),
        true,
        at(35),
    )
    .unwrap();
    assert_eq!(
        d.wait,
        Some(AgentWait::Permission {
            tool: "Tool".into(),
            input: "Claude needs your permission to use Bash".into()
        })
    );
}

#[test]
fn old_permission_replayed_on_startup_is_overridden() {
    let now = at(3 * 3600);
    let old = now - Duration::minutes(40);
    let ev = HookEvent {
        session_id: "s1".into(),
        cwd: None,
        transcript_path: None,
        kind: HookKind::Permission {
            message: "m".into(),
        },
        at: old,
        agent_id: None,
        pid: None,
    };
    let mut v = view(TranscriptState::Done, None);
    v.last_entry_at = Some(old + Duration::minutes(5));
    v.state_since = v.last_entry_at;
    let d = derive(&v, Some(&ev), None, None, Background::default(), true, now).unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert_eq!(d.wait, None);
}

fn long_tool(pending_for: i64, hooks: bool) -> bool {
    let mut v = view(TranscriptState::Working, Some(100));
    v.pending_tool = Some(("Bash".into(), "sleep 60".into()));
    v.pending_since = Some(at(100));
    let d = derive(
        &v,
        None,
        None,
        None,
        Background::default(),
        hooks,
        at(100 + pending_for),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Working);
    d.may_need_you
}

#[test]
fn long_tool_without_hooks_is_working_with_hint() {
    assert!(long_tool(16, false));
    assert!(!long_tool(14, false));
}

#[test]
fn long_tool_with_hooks_has_no_hint() {
    assert!(!long_tool(16, true));
}

#[test]
fn stale_after_30_min() {
    let v = view(TranscriptState::Working, Some(0));
    let d = derive(
        &v,
        None,
        None,
        None,
        Background::default(),
        false,
        at(31 * 60),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert!(d.stale);
    let d = derive(
        &v,
        None,
        None,
        None,
        Background::default(),
        false,
        at(29 * 60),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert!(!d.stale);
    // A recent hook event keeps it alive.
    let h = hook(HookKind::ToolDone, 30 * 60);
    let d = derive(
        &v,
        Some(&h),
        None,
        None,
        Background::default(),
        true,
        at(31 * 60),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Working);
}

#[test]
fn waiting_states_never_go_stale() {
    let v = view(TranscriptState::Working, Some(0));
    let d = derive(
        &v,
        Some(&permission(10)),
        None,
        None,
        Background::default(),
        true,
        at(5 * 3600),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::NeedsPermission);
    assert!(!d.stale);
}

#[test]
fn session_end_closes_until_new_prompt() {
    let v = view(TranscriptState::Done, Some(40));
    let end = hook(HookKind::SessionEnd, 50);
    let d = derive(
        &v,
        Some(&end),
        None,
        None,
        Background::default(),
        true,
        at(60),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert!(d.closed);
    assert_eq!(d.state_since, at(50));
    // Sticky via closed_at while nothing newer exists.
    let d = derive(
        &v,
        None,
        None,
        Some(at(50)),
        Background::default(),
        true,
        at(70),
    )
    .unwrap();
    assert!(d.closed);
    assert_eq!(d.state, AgentState::Done);
    // A newer transcript entry reopens it.
    let v2 = view(TranscriptState::Working, Some(60));
    let d = derive(
        &v2,
        Some(&end),
        None,
        Some(at(50)),
        Background::default(),
        true,
        at(65),
    )
    .unwrap();
    assert!(!d.closed);
    assert_eq!(d.state, AgentState::Working);
    // A newer PromptSubmit hook reopens it too.
    let p = hook(HookKind::PromptSubmit, 55);
    let d = derive(
        &v,
        Some(&p),
        None,
        Some(at(50)),
        Background::default(),
        true,
        at(56),
    )
    .unwrap();
    assert!(!d.closed);
    assert_eq!(d.state, AgentState::Working);
}

#[test]
fn asks_question_from_transcript_without_hooks() {
    let mut v = view(TranscriptState::AsksQuestion, Some(20));
    v.pending_since = Some(at(18));
    v.state_since = Some(at(18));
    v.question = Some(AgentWait::Question {
        question: "Which?".into(),
        options: vec!["A".into(), "B".into()],
    });
    let d = derive(&v, None, None, None, Background::default(), false, at(30)).unwrap();
    assert_eq!(d.state, AgentState::AsksQuestion);
    assert_eq!(d.wait, v.question);
    assert!(!d.may_need_you);
}

#[test]
fn prompt_hook_keeps_turn_start_when_transcript_working() {
    let mut v = view(TranscriptState::Working, Some(10));
    v.state_since = Some(at(5));
    let h = hook(HookKind::ToolDone, 20);
    let d = derive(
        &v,
        Some(&h),
        None,
        None,
        Background::default(),
        true,
        at(21),
    )
    .unwrap();
    assert_eq!(d.state_since, at(5));
    let v = view(TranscriptState::Done, Some(10));
    let h = hook(HookKind::PromptSubmit, 20);
    let d = derive(
        &v,
        Some(&h),
        None,
        None,
        Background::default(),
        true,
        at(21),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert_eq!(d.state_since, at(20));
}

#[test]
fn stop_hook_is_done() {
    let v = view(TranscriptState::Working, Some(10));
    let h = hook(HookKind::Stop, 20);
    let d = derive(
        &v,
        Some(&h),
        None,
        None,
        Background::default(),
        true,
        at(21),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert_eq!(d.state_since, at(20));
    assert!(!d.closed);
}

#[test]
fn empty_without_hook_is_none() {
    let v = view(TranscriptState::Empty, None);
    assert!(derive(&v, None, None, None, Background::default(), true, at(1)).is_none());
    let other = hook(HookKind::Other, 1);
    assert!(derive(
        &v,
        Some(&other),
        None,
        None,
        Background::default(),
        true,
        at(2)
    )
    .is_none());
    let p = hook(HookKind::PromptSubmit, 1);
    assert!(derive(&v, Some(&p), None, None, Background::default(), true, at(2)).is_some());
}

#[test]
fn tool_done_hook_does_not_hide_question() {
    let mut v = view(TranscriptState::AsksQuestion, Some(20));
    v.pending_since = Some(at(18));
    v.state_since = Some(at(18));
    v.question = Some(AgentWait::Question {
        question: "Which?".into(),
        options: vec!["A".into()],
    });
    let h = hook(HookKind::ToolDone, 30);
    let d = derive(
        &v,
        Some(&h),
        None,
        None,
        Background::default(),
        true,
        at(35),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::AsksQuestion);
    assert_eq!(d.wait, v.question);
    assert_eq!(d.state_since, at(18));
}

/// The question view of `tool_done_hook_does_not_hide_question`.
fn question_view() -> TranscriptView {
    let mut v = view(TranscriptState::AsksQuestion, Some(20));
    v.pending_since = Some(at(18));
    v.state_since = Some(at(18));
    v.question = Some(AgentWait::Question {
        question: "Which?".into(),
        options: vec!["A".into()],
    });
    v
}

fn derive_with(v: &TranscriptView, h: &HookEvent) -> Derived {
    derive(v, Some(h), None, None, Background::default(), true, at(35)).unwrap()
}

#[test]
fn generic_permission_hook_does_not_hide_question() {
    // In the terminal, Claude Code shows AskUserQuestion through its
    // permission dialog and fires this generic hook a few seconds later.
    let v = question_view();
    let h = hook(
        HookKind::Permission {
            message: "Claude needs your permission".into(),
        },
        30,
    );
    let d = derive_with(&v, &h);
    assert_eq!(d.state, AgentState::AsksQuestion);
    assert_eq!(d.wait, v.question);
    assert_eq!(d.state_since, at(18));
}

#[test]
fn permission_with_pending_tool_beats_question() {
    let mut v = question_view();
    v.pending_tool = Some(("Bash".into(), "ls".into()));
    let d = derive_with(&v, &permission(30));
    assert_eq!(d.state, AgentState::NeedsPermission);
    assert_eq!(
        d.wait,
        Some(AgentWait::Permission {
            tool: "Bash".into(),
            input: "ls".into()
        })
    );
}

#[test]
fn subagent_permission_beats_question() {
    let v = question_view();
    let mut h = permission(30);
    h.agent_id = Some("a1".into());
    assert_eq!(derive_with(&v, &h).state, AgentState::NeedsPermission);
}

#[test]
fn other_hook_after_permission_keeps_needs_permission() {
    let v = view(TranscriptState::Working, Some(5));
    // Newest hook of any kind is an `Other` at t=20; the state-bearing one
    // stays the permission prompt at t=10.
    let d = derive(
        &v,
        Some(&permission(10)),
        Some(at(20)),
        None,
        Background::default(),
        true,
        at(25),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::NeedsPermission);
    // An `Other` handed in as the state hook never decides the state.
    let other = hook(HookKind::Other, 20);
    let d = derive(
        &v,
        Some(&other),
        Some(at(20)),
        None,
        Background::default(),
        true,
        at(25),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Working);
}

#[test]
fn any_hook_activity_keeps_working_agent_alive() {
    let v = view(TranscriptState::Working, Some(0));
    let d = derive(
        &v,
        None,
        Some(at(30 * 60)),
        None,
        Background::default(),
        true,
        at(31 * 60),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert!(!d.stale);
}

// Background subagents (spec 2026-11-29).

fn pending(n: u32) -> Background {
    Background {
        pending: n,
        commands: 0,
        last_file_at: None,
    }
}

#[test]
fn done_with_pending_background_is_working() {
    let v = view(TranscriptState::Done, Some(10));
    let d = derive(&v, None, None, None, pending(1), true, at(20)).unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert_eq!(d.state_since, at(10));
    assert!(d.waiting_for_background);
    assert_eq!(d.background_agents, 1);
    assert!(!d.may_need_you);
}

#[test]
fn stop_hook_with_pending_background_is_working() {
    let v = view(TranscriptState::Working, Some(5));
    let h = hook(HookKind::Stop, 10);
    let d = derive(&v, Some(&h), Some(at(10)), None, pending(2), true, at(20)).unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert_eq!(d.state_since, at(10));
    assert!(d.waiting_for_background);
    assert_eq!(d.background_agents, 2);
}

#[test]
fn permission_wins_over_background() {
    let v = view(TranscriptState::Working, Some(5));
    let d = derive(
        &v,
        Some(&permission(10)),
        None,
        None,
        pending(1),
        true,
        at(20),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::NeedsPermission);
    assert!(!d.waiting_for_background);
    assert_eq!(d.background_agents, 1);
}

#[test]
fn working_turn_with_background_is_not_waiting_for_it() {
    let v = view(TranscriptState::Working, Some(5));
    let d = derive(&v, None, None, None, pending(1), true, at(20)).unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert!(!d.waiting_for_background);
    assert_eq!(d.background_agents, 1);
}

#[test]
fn closed_with_pending_background_is_done() {
    let v = view(TranscriptState::Done, Some(10));
    let d = derive(&v, None, None, Some(at(15)), pending(1), true, at(20)).unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert!(d.closed);
    assert_eq!(d.background_agents, 0);
    assert!(!d.waiting_for_background);
}

#[test]
fn session_end_hook_with_pending_background_is_done() {
    let v = view(TranscriptState::Done, Some(10));
    let h = hook(HookKind::SessionEnd, 15);
    let d = derive(&v, Some(&h), Some(at(15)), None, pending(1), true, at(20)).unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert!(d.closed);
    assert_eq!(d.background_agents, 0);
}

#[test]
fn stale_background_without_activity_is_done_no_activity() {
    let v = view(TranscriptState::Done, Some(0));
    let bg = Background {
        pending: 1,
        commands: 0,
        last_file_at: Some(at(60)),
    };
    let d = derive(&v, None, None, None, bg, true, at(60) + STALE_AFTER).unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert!(d.stale);
    assert!(!d.waiting_for_background);
}

#[test]
fn fresh_subagent_file_keeps_working() {
    let v = view(TranscriptState::Done, Some(0));
    let bg = Background {
        pending: 1,
        commands: 0,
        last_file_at: Some(at(1900)),
    };
    let d = derive(&v, None, None, None, bg, true, at(2000)).unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert!(!d.stale);
    assert!(d.waiting_for_background);
}

#[test]
fn no_background_done_stays_done() {
    let v = view(TranscriptState::Done, Some(10));
    let d = derive(&v, None, None, None, pending(0), true, at(20)).unwrap();
    assert_eq!(d.state, AgentState::Done);
    assert_eq!(d.background_agents, 0);
    assert!(!d.waiting_for_background);
}

fn bg(id: &str, launched: Option<i64>) -> BackgroundAgent {
    BackgroundAgent {
        agent_id: id.into(),
        tool_use_id: None,
        launched_at: launched.map(at),
        launch: Default::default(),
    }
}

#[test]
fn pending_background_ignores_finished_and_launches_before_close() {
    let mut v = view(TranscriptState::Done, Some(25));
    v.background = vec![bg("a1", Some(5)), bg("a2", Some(20))];
    let none = HashSet::new();
    let a1: HashSet<String> = ["a1".to_string()].into();
    assert_eq!(
        pending_background(&v, &none, None, &HashMap::new(), at(40)),
        2
    );
    assert_eq!(
        pending_background(&v, &a1, None, &HashMap::new(), at(40)),
        1
    );
    assert_eq!(
        pending_background(&v, &none, Some(at(10)), &HashMap::new(), at(40)),
        1
    );
    assert_eq!(
        pending_background(&v, &none, Some(at(30)), &HashMap::new(), at(40)),
        0
    );
    v.background.push(bg("a3", None));
    assert_eq!(
        pending_background(&v, &none, None, &HashMap::new(), at(40)),
        3
    );
    assert_eq!(
        pending_background(&v, &none, Some(at(30)), &HashMap::new(), at(40)),
        0
    );
}

#[test]
fn pending_background_drops_subagent_silent_for_stale_after() {
    let mut v = view(TranscriptState::Done, Some(0));
    v.background = vec![bg("a1", Some(0)), bg("a2", Some(0))];
    let none = HashSet::new();
    let late = at(0) + STALE_AFTER;
    // No file ever seen: launch time is the last sign of life.
    assert_eq!(
        pending_background(
            &v,
            &none,
            None,
            &HashMap::new(),
            late - Duration::seconds(1)
        ),
        2
    );
    assert_eq!(
        pending_background(&v, &none, None, &HashMap::new(), late),
        0
    );
    // A recent file write keeps that subagent alone pending.
    let files: HashMap<String, OffsetDateTime> = [("a2".to_string(), at(100))].into();
    assert_eq!(pending_background(&v, &none, None, &files, late), 1);
    assert_eq!(
        pending_background(&v, &none, None, &files, at(100) + STALE_AFTER),
        0
    );
}

#[test]
fn stop_hook_does_not_hide_question() {
    let mut v = view(TranscriptState::AsksQuestion, Some(20));
    v.question = Some(AgentWait::Question {
        question: "Approve?".into(),
        options: vec!["Yes".into()],
    });
    let h = hook(HookKind::Stop, 30);
    let d = derive(
        &v,
        Some(&h),
        None,
        None,
        Background::default(),
        true,
        at(35),
    )
    .unwrap();
    assert_eq!(d.state, AgentState::AsksQuestion);
    assert_eq!(d.wait, v.question);
}

// Background commands.

fn cmd(id: &str, launched: Option<i64>) -> BackgroundCommand {
    BackgroundCommand {
        task_id: id.into(),
        tool_use_id: None,
        launched_at: launched.map(at),
        output: None,
    }
}

#[test]
fn done_with_pending_command_is_working() {
    let v = view(TranscriptState::Done, Some(10));
    let bg = Background {
        pending: 0,
        commands: 1,
        last_file_at: None,
    };
    let d = derive(&v, None, None, None, bg, true, at(20)).unwrap();
    assert_eq!(d.state, AgentState::Working);
    assert!(d.waiting_for_background);
    assert_eq!(d.background_commands, 1);
    assert_eq!(d.background_agents, 0);
}

#[test]
fn pending_commands_follow_close_and_output_activity() {
    let mut v = view(TranscriptState::Done, Some(25));
    v.background_commands = vec![cmd("c1", Some(5)), cmd("c2", Some(20))];
    let none = HashMap::new();
    assert_eq!(pending_commands(&v, None, &none, at(40)), 2);
    assert_eq!(pending_commands(&v, Some(at(10)), &none, at(40)), 1);
    let late = at(5) + STALE_AFTER + Duration::seconds(1);
    assert_eq!(pending_commands(&v, None, &none, late), 1, "c1 went quiet");
    let fresh: HashMap<String, OffsetDateTime> = [("c1".to_string(), late)].into();
    assert_eq!(
        pending_commands(&v, None, &fresh, late),
        2,
        "c1 still writes"
    );
}

// --- PreToolUse: Claude Code writes a pending tool_use to the transcript
// only once the tool resolves, so the hook is the only live source.

fn color_question() -> AgentWait {
    AgentWait::Question {
        question: "Ce culoare?".into(),
        options: vec!["Rosu".into(), "Albastru".into()],
    }
}

fn tool_start(tool: &str, input: &str, question: Option<AgentWait>, secs: i64) -> HookEvent {
    hook(
        HookKind::ToolStart {
            tool: tool.into(),
            input: input.into(),
            question,
        },
        secs,
    )
}

fn generic_permission(secs: i64) -> HookEvent {
    hook(
        HookKind::Permission {
            message: "Claude needs your permission".into(),
        },
        secs,
    )
}

#[test]
fn parse_pre_tool_use_question() {
    let json = br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Ce culoare?","header":"Culoare","options":[{"label":"Rosu"},{"label":"Albastru"}]}]}}"#;
    let ev = parse_hook_file(json, at(5)).unwrap();
    assert_eq!(
        ev.kind,
        HookKind::ToolStart {
            tool: "AskUserQuestion".into(),
            input: String::new(),
            question: Some(color_question()),
        }
    );
}

#[test]
fn parse_pre_tool_use_bash() {
    let json = br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Bash","tool_input":{"command":"ls -la"}}"#;
    let ev = parse_hook_file(json, at(5)).unwrap();
    assert_eq!(
        ev.kind,
        HookKind::ToolStart {
            tool: "Bash".into(),
            input: "ls -la".into(),
            question: None,
        }
    );
}

#[test]
fn merge_keeps_question_on_generic_permission() {
    let q = tool_start("AskUserQuestion", "", Some(color_question()), 22);
    assert_eq!(merge_hook(Some(&q), generic_permission(28)), q);
}

#[test]
fn merge_names_tool_on_permission() {
    let bash = tool_start("Bash", "ls -la", None, 22);
    let merged = merge_hook(Some(&bash), generic_permission(28));
    assert_eq!(
        merged.kind,
        HookKind::ToolPermission {
            tool: "Bash".into(),
            input: "ls -la".into(),
        }
    );
    assert_eq!(merged.at, at(28));
}

#[test]
fn merge_subagent_hooks_keep_question() {
    let q = tool_start("AskUserQuestion", "", Some(color_question()), 22);
    let mut done = hook(HookKind::ToolDone, 25);
    done.agent_id = Some("a1".into());
    assert_eq!(merge_hook(Some(&q), done), q);
    let mut start = tool_start("Read", "/x", None, 26);
    start.agent_id = Some("a1".into());
    assert_eq!(merge_hook(Some(&q), start), q);
    // A subagent's own permission prompt still shows.
    let mut perm = permission(27);
    perm.agent_id = Some("a1".into());
    assert_eq!(merge_hook(Some(&q), perm.clone()), perm);
}

#[test]
fn merge_prompt_replaces_question() {
    let q = tool_start("AskUserQuestion", "", Some(color_question()), 22);
    let prompt = hook(HookKind::PromptSubmit, 30);
    assert_eq!(merge_hook(Some(&q), prompt.clone()), prompt);
    let done = hook(HookKind::ToolDone, 31);
    assert_eq!(merge_hook(Some(&q), done.clone()), done);
}

#[test]
fn tool_start_question_asks() {
    // Transcript ends at the user prompt (t=20); the question is only in the hook.
    let v = view(TranscriptState::Working, Some(20));
    let h = tool_start("AskUserQuestion", "", Some(color_question()), 22);
    let d = derive_with(&v, &h);
    assert_eq!(d.state, AgentState::AsksQuestion);
    assert_eq!(d.wait, Some(color_question()));
    assert_eq!(d.state_since, at(22));
}

#[test]
fn tool_start_without_question_is_working() {
    let v = view(TranscriptState::Working, Some(20));
    let d = derive_with(&v, &tool_start("Bash", "ls -la", None, 22));
    assert_eq!(d.state, AgentState::Working);
}

#[test]
fn tool_permission_names_tool() {
    let v = view(TranscriptState::Working, Some(20));
    let h = hook(
        HookKind::ToolPermission {
            tool: "Bash".into(),
            input: "ls -la".into(),
        },
        28,
    );
    let d = derive_with(&v, &h);
    assert_eq!(d.state, AgentState::NeedsPermission);
    assert_eq!(
        d.wait,
        Some(AgentWait::Permission {
            tool: "Bash".into(),
            input: "ls -la".into()
        })
    );
    assert_eq!(d.state_since, at(28));
}

#[test]
fn subagent_tool_start_does_not_hide_transcript_question() {
    let v = question_view();
    let mut h = tool_start("Bash", "make", None, 30);
    h.agent_id = Some("a1".into());
    let d = derive_with(&v, &h);
    assert_eq!(d.state, AgentState::AsksQuestion);
    assert_eq!(d.wait, v.question);
    assert_eq!(d.state_since, at(18));
}

#[test]
fn merge_subagent_hooks_keep_main_permission() {
    let named = hook(
        HookKind::ToolPermission {
            tool: "Bash".into(),
            input: "ls -la".into(),
        },
        22,
    );
    for prev in [named, generic_permission(22)] {
        let mut start = tool_start("Read", "/x", None, 25);
        start.agent_id = Some("a1".into());
        assert_eq!(merge_hook(Some(&prev), start), prev);
        let mut done = hook(HookKind::ToolDone, 26);
        done.agent_id = Some("a1".into());
        assert_eq!(merge_hook(Some(&prev), done), prev);
        // The main session's own tool finishing clears it.
        let done = hook(HookKind::ToolDone, 27);
        assert_eq!(merge_hook(Some(&prev), done.clone()), done);
    }
}
