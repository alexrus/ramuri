//! Parsing of `docker events` lines and memory of user-initiated stops.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

/// Actions that can change a container's displayed state (prefix match).
const RELEVANT: &[&str] = &[
    "create",
    "start",
    "die",
    "stop",
    "kill",
    "pause",
    "unpause",
    "health_status",
    "destroy",
    "restart",
    "oom",
];

/// One container event from `docker events`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockerEvent {
    /// `start`, `die`, `health_status: healthy`, ...
    pub action: String,
    pub id: String,
    /// Unix seconds.
    pub time: i64,
    /// Compose project label, when the container has one.
    pub project: Option<String>,
}

#[derive(Deserialize)]
struct RawEvent {
    #[serde(rename = "Action")]
    action: String,
    #[serde(rename = "Actor")]
    actor: RawActor,
    time: i64,
}

#[derive(Deserialize)]
struct RawActor {
    #[serde(rename = "ID")]
    id: String,
    #[serde(rename = "Attributes", default)]
    attributes: HashMap<String, String>,
}

/// Parses one `--format '{{json .}}'` line; `None` for anything else.
pub fn parse_event(line: &str) -> Option<DockerEvent> {
    let raw: RawEvent = serde_json::from_str(line.trim()).ok()?;
    Some(DockerEvent {
        action: raw.action,
        id: raw.actor.id,
        time: raw.time,
        project: raw
            .actor
            .attributes
            .get("com.docker.compose.project")
            .cloned(),
    })
}

/// Whether an event action should trigger a refresh.
pub fn is_relevant(action: &str) -> bool {
    RELEVANT.iter().any(|p| action.starts_with(p))
}

/// Remembers containers stopped on purpose (`stop` / `kill` seen, no `start`
/// since), so the following `die` is not shown as an error.
#[derive(Default, Debug)]
pub struct StopMemory {
    stopped: HashSet<String>,
}

impl StopMemory {
    pub fn observe(&mut self, e: &DockerEvent) {
        match e.action.as_str() {
            "stop" | "kill" => {
                self.stopped.insert(e.id.clone());
            }
            "start" => {
                self.stopped.remove(&e.id);
            }
            _ => {}
        }
    }

    pub fn saw_stop(&self, id: &str) -> bool {
        self.stopped.contains(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_event_start() {
        let l = r#"{"Type":"container","Action":"start","Actor":{"ID":"abc","Attributes":{"com.docker.compose.project":"shop","image":"x"}},"time":1700000000}"#;
        let e = parse_event(l).unwrap();
        assert_eq!(e.action, "start");
        assert_eq!(e.id, "abc");
        assert_eq!(e.time, 1700000000);
        assert_eq!(e.project.as_deref(), Some("shop"));
    }

    #[test]
    fn parse_event_health() {
        let l = r#"{"Action":"health_status: unhealthy","Actor":{"ID":"abc","Attributes":{}},"time":1}"#;
        let e = parse_event(l).unwrap();
        assert_eq!(e.action, "health_status: unhealthy");
        assert_eq!(e.project, None);
        assert!(is_relevant(&e.action));
    }

    #[test]
    fn parse_event_garbage_is_none() {
        assert!(parse_event("not json").is_none());
        assert!(parse_event("{}").is_none());
    }

    #[test]
    fn relevance_is_prefix_match() {
        assert!(is_relevant("die"));
        assert!(is_relevant("oom"));
        assert!(!is_relevant("exec_start: sh"));
        assert!(!is_relevant("attach"));
    }

    #[test]
    fn stop_memory_marks_and_clears() {
        let ev = |a: &str| DockerEvent {
            action: a.into(),
            id: "c1".into(),
            time: 0,
            project: None,
        };
        let mut m = StopMemory::default();
        assert!(!m.saw_stop("c1"));
        m.observe(&ev("kill"));
        assert!(m.saw_stop("c1"));
        m.observe(&ev("start"));
        assert!(!m.saw_stop("c1"));
    }
}
