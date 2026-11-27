//! Thin wrapper around the `docker` executable.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::OnceCell;

use super::events::{is_relevant, parse_event, DockerEvent};
use super::inspect::{parse_inspect, RawContainer};
use super::DockerError;
use crate::env::ProcEnv;
use crate::runtime::tuning::DOCKER_CONFIG_TIMEOUT;
use crate::terminals::OutputSink;

/// Largest stderr kept for an error message.
const STDERR_CAP: usize = 8 * 1024;
const PROJECT_LABEL: &str = "com.docker.compose.project";

/// Live resource usage of one container.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ContainerStats {
    pub cpu_percent: f32,
    pub mem_used: String,
    pub mem_limit: String,
    pub net_io: String,
}

#[derive(Deserialize)]
struct RawStats {
    #[serde(rename = "CPUPerc")]
    cpu: String,
    #[serde(rename = "MemUsage")]
    mem: String,
    #[serde(rename = "NetIO")]
    net: String,
}

/// Located `docker` executable plus the PATH to run it with.
#[derive(Clone, Debug)]
pub struct DockerCli {
    exe: PathBuf,
    path: OsString,
    /// Shared by clones, so the compose check runs once.
    compose: Arc<Compose>,
}

/// How compose commands run: `docker compose …` (the plugin) or, when the
/// plugin is missing, the standalone `docker-compose …`.
#[derive(Debug)]
struct Compose {
    /// `docker-compose` on `PATH`, if any.
    standalone: Option<PathBuf>,
    /// Set on first compose use: the standalone executable when
    /// `docker compose version` fails, `None` for the plugin.
    resolved: OnceCell<Option<PathBuf>>,
}

/// A compose project as `docker compose config` resolves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeConfig {
    pub name: String,
    /// Service names, sorted.
    pub services: Vec<String>,
}

/// Reads the project name and service names from `compose config --format json`.
pub fn parse_compose_config(json: &[u8]) -> Result<ComposeConfig, serde_json::Error> {
    #[derive(Deserialize)]
    struct Raw {
        name: String,
        #[serde(default)]
        services: std::collections::BTreeMap<String, serde::de::IgnoredAny>,
    }
    let raw: Raw = serde_json::from_slice(json)?;
    Ok(ComposeConfig {
        name: raw.name,
        services: raw.services.into_keys().collect(),
    })
}

/// Stderr of the error for a `compose config` that ran out of time.
pub const CONFIG_TIMED_OUT: &str = "docker compose config timed out";

fn spawn_err(e: std::io::Error) -> DockerError {
    DockerError::Spawn(e.to_string())
}

fn failure(code: Option<i32>, stderr: &[u8]) -> DockerError {
    let tail = &stderr[stderr.len().saturating_sub(STDERR_CAP)..];
    DockerError::Command {
        code,
        stderr: String::from_utf8_lossy(tail).trim().to_string(),
    }
}

impl DockerCli {
    pub fn find(env: &ProcEnv) -> Option<DockerCli> {
        Some(DockerCli {
            exe: env.find_executable("docker")?,
            path: env.path.clone(),
            compose: Arc::new(Compose {
                standalone: env.find_executable("docker-compose"),
                resolved: OnceCell::new(),
            }),
        })
    }

    fn command<I, S>(&self, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.command_of(&self.exe, args)
    }

    fn command_of<I, S>(&self, exe: &Path, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .env("PATH", &self.path)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        cmd
    }

    /// `docker <args>`, except that `compose …` runs as `docker-compose …`
    /// when the compose plugin is missing and the standalone binary exists.
    async fn docker_command(&self, args: &[OsString]) -> Command {
        if args.first().is_some_and(|a| a == "compose") {
            if let Some(standalone) = self.standalone_compose().await {
                return self.command_of(standalone, &args[1..]);
            }
        }
        self.command(args)
    }

    /// The standalone `docker-compose` to use instead of the plugin; checked
    /// once, with `docker compose version`. Without a standalone binary the
    /// plugin is used as is (a failure then shows as the command's error).
    async fn standalone_compose(&self) -> Option<&Path> {
        let standalone = self.compose.standalone.as_deref()?;
        self.compose
            .resolved
            .get_or_init(|| async {
                let plugin_works = self
                    .command(["compose", "version"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await
                    .is_ok_and(|s| s.success());
                (!plugin_works).then(|| standalone.to_path_buf())
            })
            .await
            .as_deref()
    }

    /// The resolved compose project in `dir` (`docker compose config`),
    /// killed after [`DOCKER_CONFIG_TIMEOUT`].
    pub async fn compose_config(&self, dir: &Path) -> Result<ComposeConfig, DockerError> {
        self.compose_config_within(dir, DOCKER_CONFIG_TIMEOUT).await
    }

    /// [`DockerCli::compose_config`] with its own time limit; on timeout the
    /// process is killed and the error's stderr is [`CONFIG_TIMED_OUT`].
    pub async fn compose_config_within(
        &self,
        dir: &Path,
        limit: Duration,
    ) -> Result<ComposeConfig, DockerError> {
        let args: Vec<OsString> = ["compose", "config", "--format", "json"]
            .map(OsString::from)
            .into();
        let run = async {
            // `kill_on_drop`: a timeout kills the process.
            self.docker_command(&args)
                .await
                .current_dir(dir)
                .output()
                .await
        };
        let out = tokio::time::timeout(limit, run)
            .await
            .map_err(|_| DockerError::Command {
                code: None,
                stderr: CONFIG_TIMED_OUT.into(),
            })?
            .map_err(spawn_err)?;
        if !out.status.success() {
            return Err(failure(out.status.code(), &out.stderr));
        }
        parse_compose_config(&out.stdout).map_err(|e| DockerError::Command {
            code: None,
            stderr: e.to_string(),
        })
    }

    /// Lists every compose container (running or not).
    pub async fn list(&self) -> Result<Vec<RawContainer>, DockerError> {
        let ps = self
            .command([
                "ps".to_string(),
                "-aq".into(),
                "--no-trunc".into(),
                "--filter".into(),
                format!("label={PROJECT_LABEL}"),
            ])
            .output()
            .await
            .map_err(spawn_err)?;
        if !ps.status.success() {
            return Err(failure(ps.status.code(), &ps.stderr));
        }
        let text = String::from_utf8_lossy(&ps.stdout);
        let ids: Vec<&str> = text.split_whitespace().collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let inspect = self
            .command(std::iter::once("inspect").chain(ids))
            .output()
            .await
            .map_err(spawn_err)?;
        // A container removed between `ps` and `inspect` makes inspect exit 1,
        // but stdout still holds the others.
        if !inspect.status.success() && inspect.stdout.iter().all(u8::is_ascii_whitespace) {
            return Err(failure(inspect.status.code(), &inspect.stderr));
        }
        parse_inspect(&inspect.stdout)
    }

    fn events_command(&self, since: &str, until: Option<i64>) -> Command {
        let mut args = vec!["events".to_string(), "--since".into(), since.into()];
        if let Some(u) = until {
            args.push("--until".into());
            args.push(u.to_string());
        }
        args.extend(["--filter", "type=container", "--format", "{{json .}}"].map(String::from));
        self.command(args)
    }

    /// Relevant events between `since` and `until` (Unix seconds).
    pub async fn replay_events(
        &self,
        since: &str,
        until: i64,
    ) -> Result<Vec<DockerEvent>, DockerError> {
        let out = self
            .events_command(since, Some(until))
            .output()
            .await
            .map_err(spawn_err)?;
        if !out.status.success() {
            return Err(failure(out.status.code(), &out.stderr));
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(parse_event)
            .filter(|e| is_relevant(&e.action))
            .collect())
    }

    /// Starts `docker events` from `since` (Unix seconds) without an end; raw
    /// lines come from the reader.
    pub fn follow_events(
        &self,
        since: i64,
    ) -> Result<(Child, Lines<BufReader<ChildStdout>>), DockerError> {
        let mut child = self
            .events_command(&since.to_string(), None)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(spawn_err)?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| DockerError::Spawn("no stdout".into()))?;
        Ok((child, BufReader::new(stdout).lines()))
    }

    /// Runs `docker <args>`, streaming stdout and stderr to `sink`.
    pub async fn run(
        &self,
        args: &[OsString],
        sink: Option<Arc<dyn OutputSink>>,
    ) -> Result<(), DockerError> {
        let mut child = self.spawn_piped(args).await?;
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let offset = AtomicU64::new(0);
        let (_, err_bytes) = tokio::join!(
            pump(stdout, sink.as_deref(), &offset, false),
            pump(stderr, sink.as_deref(), &offset, true),
        );
        let status = child.wait().await.map_err(spawn_err)?;
        if status.success() {
            Ok(())
        } else {
            Err(failure(status.code(), &err_bytes))
        }
    }

    /// Fresh inspect of one container; `None` when it no longer exists.
    pub async fn inspect(&self, id: &str) -> Result<Option<RawContainer>, DockerError> {
        let out = self
            .command(["inspect", id])
            .output()
            .await
            .map_err(spawn_err)?;
        // `No such object` exits 1 with `[]` on stdout.
        if !out.status.success() && out.stdout.iter().all(u8::is_ascii_whitespace) {
            return Err(failure(out.status.code(), &out.stderr));
        }
        Ok(parse_inspect(&out.stdout)?.into_iter().find(|c| c.id == id))
    }

    /// Starts `docker <args>` with stdout and stderr piped (killed on drop);
    /// `compose …` may run as `docker-compose …` (see `docker_command`).
    pub async fn spawn_piped(&self, args: &[OsString]) -> Result<Child, DockerError> {
        self.docker_command(args)
            .await
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(spawn_err)
    }

    /// One-shot resource usage of a container.
    pub async fn stats(&self, id: &str) -> Result<ContainerStats, DockerError> {
        let out = self
            .command(["stats", "--no-stream", "--format", "{{json .}}", id])
            .output()
            .await
            .map_err(spawn_err)?;
        if !out.status.success() {
            return Err(failure(out.status.code(), &out.stderr));
        }
        let bad =
            |what: &str| DockerError::Spawn(format!("unexpected docker stats output: {what}"));
        let raw: RawStats = serde_json::from_slice(&out.stdout).map_err(|e| bad(&e.to_string()))?;
        let cpu_percent = raw
            .cpu
            .trim()
            .trim_end_matches('%')
            .parse()
            .map_err(|_| bad(&raw.cpu))?;
        let (mem_used, mem_limit) = raw.mem.split_once(" / ").ok_or_else(|| bad(&raw.mem))?;
        Ok(ContainerStats {
            cpu_percent,
            mem_used: mem_used.to_string(),
            mem_limit: mem_limit.to_string(),
            net_io: raw.net,
        })
    }
}

/// Reads `r` to the end, forwarding chunks to `sink`. Returns the last
/// `STDERR_CAP` bytes when `keep` is set, nothing otherwise.
pub(super) async fn pump<R: AsyncRead + Unpin>(
    mut r: R,
    sink: Option<&dyn OutputSink>,
    offset: &AtomicU64,
    keep: bool,
) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buf = [0u8; 4096];
    let mut attached = sink.is_some();
    loop {
        let n = match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if attached {
            if let Some(s) = sink {
                let at = offset.fetch_add(n as u64, Ordering::Relaxed);
                attached = s.frame(at, &buf[..n]);
            }
        }
        if keep {
            kept.extend_from_slice(&buf[..n]);
            if kept.len() > 2 * STDERR_CAP {
                kept.drain(..kept.len() - STDERR_CAP);
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_compose_config_reads_name_and_sorted_services() {
        let json = br#"{"name":"shop","services":{"web":{},"db":{}}}"#;
        assert_eq!(
            parse_compose_config(json).unwrap(),
            ComposeConfig {
                name: "shop".into(),
                services: vec!["db".into(), "web".into()],
            }
        );
    }
}
