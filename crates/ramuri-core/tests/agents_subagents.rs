use std::collections::HashMap;

use ramuri_core::agents::subagents::{
    merge_subagents, parse_meta, SubagentFiles, SubagentMeta, SubagentSummary, RECENT_STEPS,
};
use ramuri_core::agents::transcript::{
    EndedBackground, ForegroundAgent, TranscriptState, TranscriptView,
};
use ramuri_core::agents::{SubagentInfo, SubagentState, STALE_AFTER};
use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

fn ts(s: &str) -> OffsetDateTime {
    OffsetDateTime::parse(s, &Rfc3339).unwrap()
}

fn tool_use(at: &str, id: &str, file: &str) -> String {
    json!({"type":"assistant","isSidechain":true,"agentId":"a1","timestamp":at,
        "message":{"role":"assistant","id":"m","content":[
            {"type":"tool_use","id":id,"name":"Read","input":{"file_path":file}}]}})
    .to_string()
}

fn tool_result(at: &str, id: &str) -> String {
    json!({"type":"user","isSidechain":true,"agentId":"a1","timestamp":at,
        "message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":id,"content":"ok"}]}})
    .to_string()
}

#[test]
fn parse_meta_reads_fields() {
    let meta = json!({"agentType":"Explore","isBuiltIn":true,"description":"find stuff",
        "toolUseId":"toolu_1","spawnDepth":1,"requestShape":"background",
        "requestNonInteractive":false,"model":"haiku","pickedEffortModel":"x","finished":true})
    .to_string();
    let m = parse_meta(meta.as_bytes()).unwrap();
    assert_eq!(m.agent_type.as_deref(), Some("Explore"));
    assert_eq!(m.description.as_deref(), Some("find stuff"));
    assert_eq!(m.model.as_deref(), Some("haiku"));
    assert_eq!(m.tool_use_id.as_deref(), Some("toolu_1"));
    assert_eq!(m.background, Some(true));
    assert!(m.finished);
}

#[test]
fn parse_meta_rejects_garbage() {
    assert!(parse_meta(b"not json").is_none());
}

#[test]
fn summary_counts_steps_and_current() {
    let mut s = SubagentSummary::default();
    s.apply_line(&tool_use("2026-01-01T00:00:01Z", "t1", "/a"));
    s.apply_line(&tool_use("2026-01-01T00:00:02Z", "t2", "/b"));
    s.apply_line(&tool_result("2026-01-01T00:00:03Z", "t1"));
    assert_eq!(s.steps, 2);
    let cur = s.current.as_ref().unwrap();
    assert_eq!(cur.text, "Read /b");
    assert!(cur.pending);
    assert_eq!(s.recent.len(), 1);
    assert_eq!(s.recent[0].text, "Read /a");
    assert!(!s.recent[0].pending);
}

#[test]
fn summary_dedupes_streamed_tool_use() {
    let mut s = SubagentSummary::default();
    s.apply_line(&tool_use("2026-01-01T00:00:01Z", "t1", "/a"));
    s.apply_line(&tool_use("2026-01-01T00:00:02Z", "t1", "/a"));
    assert_eq!(s.steps, 1);
    assert_eq!(s.step_times.len(), 1);
}

#[test]
fn summary_keeps_three_recent() {
    let mut s = SubagentSummary::default();
    for i in 0..5 {
        let id = format!("t{i}");
        s.apply_line(&tool_use("2026-01-01T00:00:01Z", &id, &format!("/f{i}")));
        s.apply_line(&tool_result("2026-01-01T00:00:02Z", &id));
    }
    assert_eq!(RECENT_STEPS, 3);
    assert_eq!(s.recent.len(), 3);
    assert_eq!(s.recent[0].text, "Read /f4");
    assert_eq!(s.recent[2].text, "Read /f2");
    assert!(s.current.is_none());
}

#[test]
fn summary_times() {
    let mut s = SubagentSummary::default();
    s.apply_line(&tool_use("2026-01-01T00:00:01Z", "t1", "/a"));
    s.apply_line(&tool_result("2026-01-01T00:00:09Z", "t1"));
    s.apply_line("garbage");
    assert_eq!(s.first_at, Some(ts("2026-01-01T00:00:01Z")));
    assert_eq!(s.last_at, Some(ts("2026-01-01T00:00:09Z")));
}

fn empty_view() -> TranscriptView {
    TranscriptView {
        session_id: Some("s1".into()),
        cwd: None,
        title: None,
        entrypoint: None,
        git_branch: None,
        state: TranscriptState::Working,
        last_entry_at: None,
        state_since: None,
        pending_tool: None,
        pending_since: None,
        question: None,
        cache_expires_at: None,
        cache_ttl_secs: None,
        background: vec![],
        ended_background: vec![],
        foreground: vec![],
    }
}

fn now() -> OffsetDateTime {
    ts("2026-01-01T12:00:00Z")
}

fn mins_ago(m: i64) -> OffsetDateTime {
    now() - time::Duration::minutes(m)
}

fn files(
    meta: Option<SubagentMeta>,
    first: Option<OffsetDateTime>,
    last: Option<OffsetDateTime>,
    file_at: Option<OffsetDateTime>,
) -> SubagentFiles {
    let mut summary = SubagentSummary::default();
    summary.first_at = first;
    summary.last_at = last;
    SubagentFiles {
        meta,
        summary,
        file_at,
    }
}

fn meta(finished: bool) -> SubagentMeta {
    SubagentMeta {
        agent_type: Some("Explore".into()),
        description: Some("find stuff".into()),
        model: Some("haiku".into()),
        tool_use_id: Some("toolu_1".into()),
        background: Some(true),
        finished,
    }
}

fn running(id: &str, start: i64) -> (String, SubagentFiles) {
    (
        id.to_string(),
        files(
            None,
            Some(mins_ago(start)),
            Some(mins_ago(1)),
            Some(mins_ago(1)),
        ),
    )
}

fn find<'a>(v: &'a [SubagentInfo], id: &str) -> &'a SubagentInfo {
    v.iter().find(|s| s.agent_id == id).unwrap()
}

#[test]
fn merge_orders_running_then_finished() {
    let mut view = empty_view();
    view.ended_background.push(EndedBackground {
        agent_id: "done1".into(),
        tool_use_id: None,
        launched_at: Some(mins_ago(20)),
        status: "completed".into(),
        ended_at: Some(mins_ago(10)),
    });
    view.ended_background.push(EndedBackground {
        agent_id: "done2".into(),
        tool_use_id: None,
        launched_at: Some(mins_ago(20)),
        status: "completed".into(),
        ended_at: Some(mins_ago(5)),
    });
    let f: HashMap<_, _> = [running("run_old", 8), running("run_new", 3)].into();
    let out = merge_subagents(&view, &f, None, None, now());
    let ids: Vec<_> = out.iter().map(|s| s.agent_id.as_str()).collect();
    assert_eq!(ids, ["run_new", "run_old", "done2", "done1"]);
    assert_eq!(out[0].state, SubagentState::Running);
    assert_eq!(out[2].state, SubagentState::Done);
}

#[test]
fn merge_failed_from_notification() {
    let mut view = empty_view();
    view.ended_background.push(EndedBackground {
        agent_id: "a1".into(),
        tool_use_id: None,
        launched_at: Some(mins_ago(5)),
        status: "failed".into(),
        ended_at: Some(mins_ago(2)),
    });
    let out = merge_subagents(&view, &HashMap::new(), None, None, now());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].state, SubagentState::Failed);
    assert_eq!(out[0].finished_at, Some(mins_ago(2)));
    assert_eq!(out[0].started_at, Some(mins_ago(5)));
    assert_eq!(out[0].background, Some(true));
}

#[test]
fn merge_done_from_meta_finished() {
    let f: HashMap<_, _> = [(
        "a1".to_string(),
        files(
            Some(meta(true)),
            Some(mins_ago(5)),
            Some(mins_ago(3)),
            Some(mins_ago(3)),
        ),
    )]
    .into();
    let out = merge_subagents(&empty_view(), &f, None, None, now());
    assert_eq!(out[0].state, SubagentState::Done);
    assert_eq!(out[0].finished_at, Some(mins_ago(3)));
    assert_eq!(out[0].description.as_deref(), Some("find stuff"));
    assert_eq!(out[0].agent_type.as_deref(), Some("Explore"));
    assert_eq!(out[0].model.as_deref(), Some("haiku"));
}

#[test]
fn merge_untyped_without_meta() {
    let f: HashMap<_, _> = [running("a1", 5)].into();
    let out = merge_subagents(&empty_view(), &f, None, None, now());
    assert_eq!(out[0].description, None);
    assert_eq!(out[0].agent_type, None);
    assert_eq!(out[0].state, SubagentState::Running);
}

#[test]
fn merge_foreground_without_files() {
    let mut view = empty_view();
    view.foreground.push(ForegroundAgent {
        tool_use_id: "toolu_fg".into(),
        description: Some("review".into()),
        agent_type: Some("general-purpose".into()),
        model: None,
        started_at: mins_ago(2),
    });
    // A file whose meta names the launch hides the placeholder.
    let out = merge_subagents(&view, &HashMap::new(), None, None, now());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].agent_id, "toolu_fg");
    assert_eq!(out[0].description.as_deref(), Some("review"));
    assert_eq!(out[0].state, SubagentState::Running);
    assert_eq!(out[0].started_at, Some(mins_ago(2)));
    assert_eq!(out[0].background, Some(false));

    let mut m = meta(false);
    m.tool_use_id = Some("toolu_fg".into());
    let f: HashMap<_, _> = [(
        "a9".to_string(),
        files(
            Some(m),
            Some(mins_ago(2)),
            Some(mins_ago(1)),
            Some(mins_ago(1)),
        ),
    )]
    .into();
    let out = merge_subagents(&view, &f, None, None, now());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].agent_id, "a9");
}

#[test]
fn merge_silent_is_stopped() {
    let silent = now() - STALE_AFTER - time::Duration::minutes(1);
    let f: HashMap<_, _> = [(
        "a1".to_string(),
        files(None, Some(mins_ago(60)), Some(silent), Some(silent)),
    )]
    .into();
    let out = merge_subagents(&empty_view(), &f, None, None, now());
    assert_eq!(out[0].state, SubagentState::Stopped);
}

#[test]
fn closed_session_running_become_stopped() {
    let f: HashMap<_, _> = [running("a1", 5)].into();
    let out = merge_subagents(&empty_view(), &f, Some(mins_ago(2)), None, now());
    assert_eq!(out[0].state, SubagentState::Stopped);
    // Closed before it started: not stopped by the close.
    let out = merge_subagents(&empty_view(), &f, Some(mins_ago(20)), None, now());
    assert_eq!(out[0].state, SubagentState::Running);
}

#[test]
fn merge_permission_agent() {
    let f: HashMap<_, _> = [running("a1", 5), running("a2", 4)].into();
    let out = merge_subagents(&empty_view(), &f, None, Some("a1"), now());
    assert_eq!(find(&out, "a1").state, SubagentState::NeedsPermission);
    assert_eq!(find(&out, "a2").state, SubagentState::Running);
}

#[test]
fn merge_foreground_done_when_not_pending() {
    let mut m = meta(false);
    m.background = Some(false);
    m.tool_use_id = Some("toolu_fg".into());
    let f: HashMap<_, _> = [(
        "a9".to_string(),
        files(
            Some(m),
            Some(mins_ago(5)),
            Some(mins_ago(1)),
            Some(mins_ago(1)),
        ),
    )]
    .into();
    // Tool use closed: no longer pending in the parent transcript.
    let out = merge_subagents(&empty_view(), &f, None, None, now());
    assert_eq!(out[0].state, SubagentState::Done);

    // Still pending: stays running.
    let mut view = empty_view();
    view.foreground.push(ForegroundAgent {
        tool_use_id: "toolu_fg".into(),
        description: None,
        agent_type: None,
        model: None,
        started_at: mins_ago(5),
    });
    let out = merge_subagents(&view, &f, None, None, now());
    assert_eq!(out[0].state, SubagentState::Running);
}
