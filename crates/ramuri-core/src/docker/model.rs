use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::RepoId;

/// Display state of one container (spec "Container state").
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum ContainerState {
    Running,
    Unhealthy,
    Starting,
    Paused,
    Stopped,
    Error,
}

/// Stable identity of a container within a repo: compose project, service and replica number.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ContainerKey {
    pub project: String,
    pub service: String,
    pub number: u32,
}

/// One container of a compose project.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ContainerInfo {
    pub key: ContainerKey,
    pub id: String,
    /// Container name.
    pub name: String,
    /// `service` or `service-N` when the service has several replicas.
    pub display: String,
    pub state: ContainerState,
    pub exit_code: Option<i32>,
    pub health: Option<String>,
    pub image: String,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub finished_at: Option<OffsetDateTime>,
    pub first_port: Option<u16>,
}

/// Color of a compose group row.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GroupTone {
    Red,
    Yellow,
    Green,
    Grey,
}

/// A compose project of one repo with its containers.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ComposeGroup {
    pub repo_id: RepoId,
    pub project: String,
    pub working_dir: PathBuf,
    pub config_files: Vec<PathBuf>,
    /// First config file that is not a file.
    pub config_files_missing: Option<PathBuf>,
    pub containers: Vec<ContainerInfo>,
    /// Containers that count as running (running, unhealthy, starting).
    pub running: u32,
    pub tone: GroupTone,
    /// Services declared in the compose config; only set for not-created groups.
    pub declared_services: Vec<String>,
    /// Found on disk but never ran: no containers exist yet.
    pub not_created: bool,
    /// First line of the error from reading the compose config, if any.
    pub config_error: Option<String>,
}

/// All compose groups with a revision that grows on every change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ContainerList {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub rev: u64,
    pub groups: Vec<ComposeGroup>,
}

/// Raw container state as read from `docker inspect`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawState {
    pub status: String,
    pub exit_code: i32,
    pub oom_killed: bool,
    pub health: Option<String>,
}

/// Maps a raw state to a display state. `saw_stop`: the app saw a `stop` or `kill`
/// event for this container before its `die`.
pub fn classify(s: &RawState, saw_stop: bool) -> ContainerState {
    match s.status.as_str() {
        "running" => match s.health.as_deref() {
            Some("unhealthy") => ContainerState::Unhealthy,
            Some("starting") => ContainerState::Starting,
            _ => ContainerState::Running,
        },
        "restarting" => ContainerState::Starting,
        "paused" => ContainerState::Paused,
        "dead" => ContainerState::Error,
        "exited" => {
            if s.oom_killed {
                ContainerState::Error
            } else if s.exit_code == 0 || saw_stop || matches!(s.exit_code, 130 | 137 | 143) {
                ContainerState::Stopped
            } else {
                ContainerState::Error
            }
        }
        _ => ContainerState::Stopped,
    }
}

/// Running, unhealthy and starting containers count toward `running/total`.
pub fn counts_as_running(s: ContainerState) -> bool {
    matches!(
        s,
        ContainerState::Running | ContainerState::Unhealthy | ContainerState::Starting
    )
}

/// Group color: red when any container errored, yellow when any is unhealthy or starting,
/// green when any runs, grey otherwise.
pub fn group_tone(states: impl IntoIterator<Item = ContainerState>) -> GroupTone {
    let (mut error, mut yellow, mut running) = (false, false, false);
    for s in states {
        match s {
            ContainerState::Error => error = true,
            ContainerState::Unhealthy | ContainerState::Starting => yellow = true,
            ContainerState::Running => running = true,
            ContainerState::Paused | ContainerState::Stopped => {}
        }
    }
    if error {
        GroupTone::Red
    } else if yellow {
        GroupTone::Yellow
    } else if running {
        GroupTone::Green
    } else {
        GroupTone::Grey
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::OffsetDateTime;

    fn raw(status: &str, code: i32, oom: bool, health: Option<&str>) -> RawState {
        RawState {
            status: status.into(),
            exit_code: code,
            oom_killed: oom,
            health: health.map(String::from),
        }
    }

    #[test]
    fn classify_running_healthy_and_no_check() {
        assert_eq!(
            classify(&raw("running", 0, false, Some("healthy")), false),
            ContainerState::Running
        );
        assert_eq!(
            classify(&raw("running", 0, false, None), false),
            ContainerState::Running
        );
    }

    #[test]
    fn classify_unhealthy() {
        assert_eq!(
            classify(&raw("running", 0, false, Some("unhealthy")), false),
            ContainerState::Unhealthy
        );
        assert_eq!(
            classify(&raw("running", 0, false, Some("starting")), false),
            ContainerState::Starting
        );
        assert_eq!(
            classify(&raw("restarting", 0, false, None), false),
            ContainerState::Starting
        );
    }

    #[test]
    fn classify_paused() {
        assert_eq!(
            classify(&raw("paused", 0, false, None), false),
            ContainerState::Paused
        );
        assert_eq!(
            classify(&raw("created", 0, false, None), false),
            ContainerState::Stopped
        );
        assert_eq!(
            classify(&raw("dead", 0, false, None), false),
            ContainerState::Error
        );
    }

    #[test]
    fn classify_exit_rules() {
        let c = |code, saw, oom| classify(&raw("exited", code, oom, None), saw);
        assert_eq!(c(0, false, false), ContainerState::Stopped);
        assert_eq!(c(1, false, false), ContainerState::Error);
        for code in [130, 137, 143] {
            assert_eq!(c(code, false, false), ContainerState::Stopped);
        }
        assert_eq!(c(1, true, false), ContainerState::Stopped);
        assert_eq!(c(0, false, true), ContainerState::Error);
        assert_eq!(c(137, true, true), ContainerState::Error);
    }

    #[test]
    fn tone_priority() {
        use ContainerState::*;
        assert_eq!(group_tone([Running, Error]), GroupTone::Red);
        assert_eq!(group_tone([Running, Unhealthy]), GroupTone::Yellow);
        assert_eq!(group_tone([Running, Stopped]), GroupTone::Green);
        assert_eq!(group_tone([Paused, Stopped]), GroupTone::Grey);
        assert_eq!(group_tone([]), GroupTone::Grey);
    }

    #[test]
    fn container_info_camel_case() {
        let info = ContainerInfo {
            key: ContainerKey {
                project: "shop".into(),
                service: "api".into(),
                number: 1,
            },
            id: "abc".into(),
            name: "shop-api-1".into(),
            display: "api".into(),
            state: ContainerState::Error,
            exit_code: Some(1),
            health: None,
            image: "img".into(),
            started_at: Some(OffsetDateTime::UNIX_EPOCH),
            finished_at: None,
            first_port: Some(8080),
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.contains("\"exitCode\""));
        assert!(json.contains("\"firstPort\""));
    }
}
