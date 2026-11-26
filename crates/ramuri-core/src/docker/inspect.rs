//! Parsing of `docker inspect` output.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::model::{ContainerKey, RawState};
use super::DockerError;

/// Published host port of a container.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct PortBinding {
    /// Container side, e.g. `8080/tcp`.
    pub container: String,
    pub host_port: u16,
}

/// One compose container as read from `docker inspect`.
#[derive(Clone, Debug)]
pub struct RawContainer {
    pub id: String,
    pub name: String,
    pub key: ContainerKey,
    pub oneoff: bool,
    pub working_dir: PathBuf,
    pub config_files: Vec<PathBuf>,
    pub image: String,
    pub state: RawState,
    pub started_at: Option<OffsetDateTime>,
    pub finished_at: Option<OffsetDateTime>,
    pub ports: Vec<PortBinding>,
    /// The whole inspect object, for the details view.
    pub details: serde_json::Value,
}

const L_PROJECT: &str = "com.docker.compose.project";
const L_SERVICE: &str = "com.docker.compose.service";
const L_NUMBER: &str = "com.docker.compose.container-number";
const L_ONEOFF: &str = "com.docker.compose.oneoff";
const L_WORKING_DIR: &str = "com.docker.compose.project.working_dir";
const L_CONFIG_FILES: &str = "com.docker.compose.project.config_files";

/// Parses `docker inspect` output. Objects without compose labels are skipped.
pub fn parse_inspect(json: &[u8]) -> Result<Vec<RawContainer>, DockerError> {
    let items: Vec<serde_json::Value> =
        serde_json::from_slice(json).map_err(|e| DockerError::Command {
            code: None,
            stderr: format!("invalid inspect output: {e}"),
        })?;
    Ok(items.into_iter().filter_map(parse_one).collect())
}

fn parse_one(v: serde_json::Value) -> Option<RawContainer> {
    let label = |name: &str| v["Config"]["Labels"][name].as_str();
    let project = label(L_PROJECT)?.to_string();
    let service = label(L_SERVICE)?.to_string();
    let number = label(L_NUMBER).and_then(|n| n.parse().ok()).unwrap_or(1);
    let oneoff = label(L_ONEOFF).is_some_and(|s| s.eq_ignore_ascii_case("true"));
    let working_dir = PathBuf::from(label(L_WORKING_DIR).unwrap_or_default());
    let config_files = label(L_CONFIG_FILES)
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();

    let state = &v["State"];
    let raw_state = RawState {
        status: state["Status"].as_str().unwrap_or_default().to_string(),
        exit_code: state["ExitCode"].as_i64().unwrap_or(0) as i32,
        oom_killed: state["OOMKilled"].as_bool().unwrap_or(false),
        health: state["Health"]["Status"].as_str().map(String::from),
    };
    let time = |key: &str| {
        let t = OffsetDateTime::parse(
            state[key].as_str()?,
            &time::format_description::well_known::Rfc3339,
        )
        .ok()?;
        // Docker's zero time (`0001-01-01T00:00:00Z`) means "never".
        (t.year() > 1).then_some(t)
    };

    let mut ports = Vec::new();
    if let Some(map) = v["NetworkSettings"]["Ports"].as_object() {
        for (container, bindings) in map {
            for b in bindings.as_array().into_iter().flatten() {
                let host_port = b["HostPort"].as_str().and_then(|p| p.parse().ok());
                if let Some(host_port) = host_port {
                    let pb = PortBinding {
                        container: container.clone(),
                        host_port,
                    };
                    // IPv4 and IPv6 bindings of the same port are listed twice.
                    if !ports.contains(&pb) {
                        ports.push(pb);
                    }
                }
            }
        }
    }

    Some(RawContainer {
        id: v["Id"].as_str()?.to_string(),
        name: v["Name"]
            .as_str()
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_string(),
        key: ContainerKey {
            project,
            service,
            number,
        },
        oneoff,
        working_dir,
        config_files,
        image: v["Config"]["Image"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        state: raw_state,
        started_at: time("StartedAt"),
        finished_at: time("FinishedAt"),
        ports,
        details: v,
    })
}
