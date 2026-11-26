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

/// Healthcheck of a container (Inspect tab).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct HealthInfo {
    /// `healthy`, `unhealthy`, `starting`; `none` before the first check.
    pub status: String,
    /// The check command, e.g. `curl -f /health`.
    pub test: String,
    /// e.g. `30s`.
    pub interval: String,
    /// Output of the latest check, trimmed.
    pub last_output: Option<String>,
}

/// One mount: bind (host path) or volume (volume name).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct MountInfo {
    /// `bind`, `volume`, `tmpfs`, ...
    pub kind: String,
    pub source: String,
    pub target: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct NetworkInfo {
    pub name: String,
    pub ip: String,
}

/// Inspect tab data of one container.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ContainerDetails {
    pub ports: Vec<PortBinding>,
    pub image: String,
    /// Entrypoint and command, space separated.
    pub command: String,
    pub health: Option<HealthInfo>,
    /// e.g. `unless-stopped`, `on-failure:3`, `no`.
    pub restart_policy: String,
    pub restart_count: u32,
    /// `(name, value)` in inspect order.
    pub env: Vec<(String, String)>,
    pub mounts: Vec<MountInfo>,
    pub networks: Vec<NetworkInfo>,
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

/// Docker's healthcheck interval when the image sets none.
const DEFAULT_HEALTH_INTERVAL_NS: u64 = 30_000_000_000;

/// The Inspect tab data, from `raw.details`.
pub fn container_details(raw: &RawContainer) -> ContainerDetails {
    let v = &raw.details;
    let str_of = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    let strings = |x: &serde_json::Value| -> Vec<String> {
        x.as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(String::from))
            .collect()
    };

    let mut command = strings(&v["Config"]["Entrypoint"]);
    command.extend(strings(&v["Config"]["Cmd"]));

    let health = {
        let test = strings(&v["Config"]["Healthcheck"]["Test"]);
        let test = match test.split_first() {
            Some((kind, rest)) if kind == "CMD" || kind == "CMD-SHELL" => Some(rest.join(" ")),
            _ => None,
        };
        test.map(|test| {
            let state = &v["State"]["Health"];
            let ns = v["Config"]["Healthcheck"]["Interval"]
                .as_u64()
                .filter(|n| *n > 0)
                .unwrap_or(DEFAULT_HEALTH_INTERVAL_NS);
            HealthInfo {
                status: state["Status"].as_str().unwrap_or("none").to_string(),
                test,
                interval: format_interval(ns),
                last_output: state["Log"]
                    .as_array()
                    .and_then(|l| l.last())
                    .and_then(|e| e["Output"].as_str())
                    .map(|s| s.trim().to_string()),
            }
        })
    };

    let policy = &v["HostConfig"]["RestartPolicy"];
    let mut restart_policy = policy["Name"].as_str().unwrap_or_default().to_string();
    if restart_policy.is_empty() {
        restart_policy = "no".into();
    }
    match policy["MaximumRetryCount"].as_u64() {
        Some(n) if n > 0 && restart_policy == "on-failure" => {
            restart_policy = format!("on-failure:{n}")
        }
        _ => {}
    }

    let env = strings(&v["Config"]["Env"])
        .into_iter()
        .map(|e| match e.split_once('=') {
            Some((k, val)) => (k.to_string(), val.to_string()),
            None => (e, String::new()),
        })
        .collect();

    let mounts = v["Mounts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            let kind = str_of(&m["Type"]);
            // A volume's host path is Docker-internal; its name says more.
            let source = match m["Name"].as_str() {
                Some(name) if kind == "volume" => name.to_string(),
                _ => str_of(&m["Source"]),
            };
            MountInfo {
                kind,
                source,
                target: str_of(&m["Destination"]),
            }
        })
        .collect();

    let networks = v["NetworkSettings"]["Networks"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, n)| NetworkInfo {
            name: name.clone(),
            ip: str_of(&n["IPAddress"]),
        })
        .collect();

    ContainerDetails {
        ports: raw.ports.clone(),
        image: raw.image.clone(),
        command: command.join(" "),
        health,
        restart_policy,
        restart_count: v["RestartCount"].as_u64().unwrap_or(0) as u32,
        env,
        mounts,
        networks,
    }
}

/// `30s`, `1m30s`, `500ms`.
fn format_interval(ns: u64) -> String {
    let ms = ns / 1_000_000;
    if !ms.is_multiple_of(1000) {
        return format!("{ms}ms");
    }
    let s = ms / 1000;
    match (s / 60, s % 60) {
        (0, s) => format!("{s}s"),
        (m, 0) => format!("{m}m"),
        (m, s) => format!("{m}m{s}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/docker/inspect.json");

    fn api() -> RawContainer {
        let json = FIXTURE.replace("__ROOT__", "/w");
        parse_inspect(json.as_bytes()).unwrap().remove(0)
    }

    #[test]
    fn details_from_fixture() {
        let d = container_details(&api());
        assert_eq!(
            d.ports,
            [PortBinding {
                container: "8080/tcp".into(),
                host_port: 8080
            }]
        );
        assert_eq!(d.image, "shop/api:dev");
        assert_eq!(d.command, "node server.js");
        assert_eq!(
            d.env,
            [
                ("PATH".to_string(), "/usr/local/bin:/usr/bin".to_string()),
                ("NODE_ENV".into(), "development".into()),
                ("DATABASE_URL".into(), "postgres://app@db/shop".into()),
            ]
        );
        assert_eq!(
            d.mounts,
            [
                MountInfo {
                    kind: "bind".into(),
                    source: "/w/src".into(),
                    target: "/app".into()
                },
                MountInfo {
                    kind: "volume".into(),
                    source: "shop-api_data".into(),
                    target: "/data".into()
                },
            ]
        );
        assert_eq!(
            d.networks,
            [NetworkInfo {
                name: "shop-api_default".into(),
                ip: "172.18.0.2".into()
            }]
        );
        assert_eq!(
            d.health,
            Some(HealthInfo {
                status: "healthy".into(),
                test: "curl -f /health".into(),
                interval: "30s".into(),
                last_output: None,
            })
        );
        assert_eq!(d.restart_policy, "unless-stopped");
        assert_eq!(d.restart_count, 0);
    }

    #[test]
    fn details_exec_form_test_and_no_healthcheck() {
        let mut raw = api();
        raw.details["Config"]["Healthcheck"]["Test"] =
            serde_json::json!(["CMD", "pg_isready", "-U", "app"]);
        raw.details["State"]["Health"]["Log"] =
            serde_json::json!([{ "Output": "old\n" }, { "Output": "accepting connections\n" }]);
        let h = container_details(&raw).health.unwrap();
        assert_eq!(h.test, "pg_isready -U app");
        assert_eq!(h.last_output.as_deref(), Some("accepting connections"));

        raw.details["Config"]["Healthcheck"]["Test"] = serde_json::json!(["NONE"]);
        assert_eq!(container_details(&raw).health, None);
        raw.details["Config"]
            .as_object_mut()
            .unwrap()
            .remove("Healthcheck");
        assert_eq!(container_details(&raw).health, None);
    }

    #[test]
    fn restart_policy_on_failure_shows_max_retries() {
        let mut raw = api();
        raw.details["HostConfig"]["RestartPolicy"] =
            serde_json::json!({ "Name": "on-failure", "MaximumRetryCount": 3 });
        raw.details["RestartCount"] = serde_json::json!(2);
        let d = container_details(&raw);
        assert_eq!(d.restart_policy, "on-failure:3");
        assert_eq!(d.restart_count, 2);
    }
}
