use ramuri_core::agents::subagents::{parse_meta, SubagentSummary, RECENT_STEPS};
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
