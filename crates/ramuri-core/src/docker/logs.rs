//! Log streams (spec "Right panel: container" Logs, "Right panel: compose
//! group" Combined logs).
//!
//! Each stream is one task that owns its `docker logs` process (killed on
//! drop), so aborting the task by `detach_logs` or `Containers::shutdown`
//! kills the process. Bytes go to the sink with a running offset, and the
//! lines the core writes take their place in that offset.
//!
//! A container stream outlives its process: when the process ends, a fresh
//! inspect decides the closing line (only for an exited or dead container),
//! then the task waits for a re-list that shows either the same key with a
//! new id (a recreate: writes `── Recreated ──` first) or the same id running
//! with a newer `started_at` (a start or restart). Either way it re-attaches
//! with `--since <StartedAt>`, so nothing printed since that start is lost
//! and nothing older is repeated.
//!
//! A group stream outlives its process too: `compose logs -f` exits once no
//! container of the project (or of the chosen service) runs. The stream then
//! waits for a re-list showing that, writes `── All containers stopped ──`,
//! waits for a re-list with a running container and re-attaches with
//! `--since <time the process ended>`. A panel opened on a stopped group
//! shows the history, the closing line, and resumes the same way.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::num::ParseIntError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use super::cli::{pump, DockerCli};
use super::model::{
    classify, counts_as_running, ContainerInfo, ContainerKey, ContainerList, ContainerState,
};
use super::service::Containers;
use super::DockerError;
use crate::ids::RepoId;
use crate::terminals::OutputSink;

/// Lines shown first by a container stream.
const CONTAINER_TAIL: &str = "1000";
/// Lines shown first by a group stream.
const GROUP_TAIL: &str = "200";
const RECREATED: &str = "\r\n── Recreated ──\r\n";
/// Muted (grey) closing line of a group stream.
const ALL_STOPPED: &str = "\r\n\x1b[90m── All containers stopped ──\x1b[0m\r\n";

/// How much history a stream starts with.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum LogRange {
    /// Last 1000 lines (container) or 200 lines (group).
    Tail,
    Since10m,
    /// Since the container started.
    All,
}

/// What a stream follows.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum LogTarget {
    Container {
        repo: RepoId,
        key: ContainerKey,
    },
    /// Combined logs of a compose project, optionally of one service.
    Group {
        repo: RepoId,
        project: String,
        service: Option<String>,
    },
}

/// Id of a log stream, unique per app run. Serializes as a decimal string.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(into = "String", try_from = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts",
    ts(export, export_to = "../../../src/lib/generated/", type = "string")
)]
pub struct LogStreamId(pub u64);

impl fmt::Display for LogStreamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<LogStreamId> for String {
    fn from(id: LogStreamId) -> String {
        id.to_string()
    }
}

impl TryFrom<String> for LogStreamId {
    type Error = ParseIntError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse().map(LogStreamId)
    }
}

/// Tasks of the live streams; `shut` refuses new ones after shutdown.
#[derive(Default)]
pub(super) struct LogStreams {
    shut: bool,
    next: u64,
    tasks: HashMap<LogStreamId, AbortHandle>,
}

impl LogStreams {
    /// Aborts every stream and refuses new ones.
    pub(super) fn shutdown(&mut self) {
        self.shut = true;
        for (_, task) in self.tasks.drain() {
            task.abort();
        }
    }
}

fn range_args(range: LogRange, tail: &str) -> Vec<String> {
    match range {
        LogRange::Tail => vec!["--tail".into(), tail.into()],
        LogRange::Since10m => vec!["--since".into(), "10m".into()],
        LogRange::All => vec![],
    }
}

/// `--since <RFC 3339 start>`; nothing when the start is unknown (a container
/// that never started has no older output to skip).
fn since_args(started_at: Option<OffsetDateTime>) -> Vec<String> {
    started_at
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .map(|t| vec!["--since".into(), t])
        .unwrap_or_default()
}

/// `logs -f [--timestamps] <range> <id>`.
fn container_argv(id: &str, range: &[String], timestamps: bool) -> Vec<OsString> {
    let mut v: Vec<OsString> = vec!["logs".into(), "-f".into()];
    if timestamps {
        v.push("--timestamps".into());
    }
    v.extend(range.iter().map(OsString::from));
    v.push(id.into());
    v
}

/// `compose --ansi always -p P logs -f [--timestamps] <range> [<service>]`;
/// `--ansi always` keeps compose's colored service prefixes on a pipe.
fn group_argv(
    project: &str,
    service: Option<&str>,
    range: LogRange,
    timestamps: bool,
) -> Vec<OsString> {
    group_argv_with(project, service, &range_args(range, GROUP_TAIL), timestamps)
}

/// [`group_argv`] with explicit range arguments.
fn group_argv_with(
    project: &str,
    service: Option<&str>,
    range: &[String],
    timestamps: bool,
) -> Vec<OsString> {
    let mut v: Vec<OsString> = ["compose", "--ansi", "always", "-p", project, "logs", "-f"]
        .map(OsString::from)
        .into();
    if timestamps {
        v.push("--timestamps".into());
    }
    v.extend(range.iter().map(OsString::from));
    v.extend(service.map(OsString::from));
    v
}

/// `── Container exited with code N ──` on its own line; red for an error.
fn exit_line(code: i32, error: bool) -> String {
    let text = format!("── Container exited with code {code} ──");
    if error {
        format!("\r\n\x1b[31m{text}\x1b[0m\r\n")
    } else {
        format!("\r\n{text}\r\n")
    }
}

/// The container of `key` in `repo` in `list`.
fn find_in<'a>(
    list: &'a ContainerList,
    repo: RepoId,
    key: &ContainerKey,
) -> Option<&'a ContainerInfo> {
    list.groups
        .iter()
        .filter(|g| g.repo_id == repo && g.project == key.project)
        .flat_map(|g| &g.containers)
        .find(|c| &c.key == key)
}

/// Whether `c` calls for a re-attach of a stream that followed `id`, last
/// started at `started_at`: a new id, or the same id running again since.
fn resumes(c: &ContainerInfo, id: &str, started_at: Option<OffsetDateTime>) -> bool {
    c.id != id || (counts_as_running(c.state) && c.started_at > started_at)
}

/// Output of one stream; every write advances the running offset.
struct Out {
    sink: Arc<dyn OutputSink>,
    offset: AtomicU64,
}

impl Out {
    fn write(&self, text: &str) {
        let at = self.offset.fetch_add(text.len() as u64, Ordering::Relaxed);
        self.sink.frame(at, text.as_bytes());
    }

    /// Runs `docker <argv>` until it exits, forwarding stdout and stderr.
    async fn run(&self, cli: &DockerCli, argv: &[OsString]) {
        let Ok(mut child) = cli.spawn_piped(argv).await else {
            return;
        };
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let sink = Some(&*self.sink);
        tokio::join!(
            pump(stdout, sink, &self.offset, false),
            pump(stderr, sink, &self.offset, false),
        );
        let _ = child.wait().await;
    }
}

/// A container stream; see the module docs.
struct ContainerStream {
    svc: Weak<Containers>,
    cli: DockerCli,
    lists: watch::Receiver<ContainerList>,
    repo: RepoId,
    key: ContainerKey,
    id: String,
    /// Start of the container the stream follows, as last listed.
    started_at: Option<OffsetDateTime>,
    out: Out,
}

impl ContainerStream {
    async fn run(mut self, range: LogRange, timestamps: bool) {
        let mut range = range_args(range, CONTAINER_TAIL);
        loop {
            let argv = container_argv(&self.id, &range, timestamps);
            self.out.run(&self.cli, &argv).await;
            self.close_line().await;
            let (repo, key, id, started) = (self.repo, &self.key, &self.id, self.started_at);
            let next = match self
                .lists
                .wait_for(|l| find_in(l, repo, key).is_some_and(|c| resumes(c, id, started)))
                .await
            {
                Ok(list) => find_in(&list, repo, key).map(|c| (c.id.clone(), c.started_at)),
                // The service is gone.
                Err(_) => return,
            };
            let Some((next_id, next_started)) = next else {
                return;
            };
            if next_id != self.id {
                self.out.write(RECREATED);
            }
            self.id = next_id;
            self.started_at = next_started;
            range = since_args(next_started);
        }
    }

    /// Writes the closing line when the container has exited.
    async fn close_line(&self) {
        let Ok(Some(raw)) = self.cli.inspect(&self.id).await else {
            return;
        };
        if !matches!(raw.state.status.as_str(), "exited" | "dead") {
            return;
        }
        let saw_stop = self.svc.upgrade().is_some_and(|svc| svc.saw_stop(&self.id));
        let error = classify(&raw.state, saw_stop) == ContainerState::Error;
        self.out.write(&exit_line(raw.state.exit_code, error));
    }
}

/// Running containers of `project` in `repo` in `list`, only of `service`
/// when set; 0 when the group is not listed.
fn group_running(
    list: &ContainerList,
    repo: RepoId,
    project: &str,
    service: Option<&str>,
) -> usize {
    list.groups
        .iter()
        .filter(|g| g.repo_id == repo && g.project == project)
        .flat_map(|g| &g.containers)
        .filter(|c| service.is_none_or(|s| c.key.service == s))
        .filter(|c| counts_as_running(c.state))
        .count()
}

/// A group stream; see the module docs.
struct GroupStream {
    cli: DockerCli,
    lists: watch::Receiver<ContainerList>,
    repo: RepoId,
    project: String,
    service: Option<String>,
    out: Out,
}

impl GroupStream {
    async fn run(mut self, range: LogRange, timestamps: bool) {
        let mut argv = group_argv(&self.project, self.service.as_deref(), range, timestamps);
        loop {
            self.out.run(&self.cli, &argv).await;
            let ended = OffsetDateTime::now_utc();
            // compose exits once no container of the project runs; the list
            // can lag behind, so wait until it shows that too. A process that
            // ended while containers still run waits here instead of looping.
            if !self.wait_running(false).await {
                return;
            }
            self.out.write(ALL_STOPPED);
            if !self.wait_running(true).await {
                return;
            }
            argv = group_argv_with(
                &self.project,
                self.service.as_deref(),
                &since_args(Some(ended)),
                timestamps,
            );
        }
    }

    /// Waits for a list where the followed containers run (`running`) or
    /// none does; `false` when the service is gone.
    async fn wait_running(&mut self, running: bool) -> bool {
        let (repo, project, service) = (self.repo, &self.project, self.service.as_deref());
        self.lists
            .wait_for(|l| (group_running(l, repo, project, service) > 0) == running)
            .await
            .is_ok()
    }
}

impl Containers {
    /// Starts a log stream into `sink`; see the module docs.
    pub fn attach_logs(
        &self,
        target: LogTarget,
        range: LogRange,
        timestamps: bool,
        sink: Arc<dyn OutputSink>,
    ) -> Result<LogStreamId, DockerError> {
        let (Some(cli), Some(rt)) = (self.cli(), self.runtime()) else {
            return Err(DockerError::NotAvailable);
        };
        let out = Out {
            sink,
            offset: AtomicU64::new(0),
        };
        let cli = cli.clone();
        let job: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = match target {
            LogTarget::Container { repo, key } => {
                let c = self.find(repo, &key).ok_or(DockerError::UnknownContainer)?;
                let stream = ContainerStream {
                    svc: self.weak(),
                    cli,
                    lists: self.subscribe(),
                    repo,
                    key,
                    id: c.id,
                    started_at: c.started_at,
                    out,
                };
                Box::pin(stream.run(range, timestamps))
            }
            LogTarget::Group {
                repo,
                project,
                service,
            } => {
                self.group(repo, &project)
                    .ok_or(DockerError::UnknownGroup)?;
                let stream = GroupStream {
                    cli,
                    lists: self.subscribe(),
                    repo,
                    project,
                    service,
                    out,
                };
                Box::pin(stream.run(range, timestamps))
            }
        };
        let mut streams = self.log_streams();
        if streams.shut {
            return Err(DockerError::NotAvailable);
        }
        streams.next += 1;
        let id = LogStreamId(streams.next);
        let svc = self.weak();
        // The lock is held until the handle is stored, so a stream that ends
        // at once still finds (and removes) its entry.
        let task = rt.spawn(async move {
            job.await;
            if let Some(svc) = svc.upgrade() {
                svc.log_streams().tasks.remove(&id);
            }
        });
        streams.tasks.insert(id, task.abort_handle());
        Ok(id)
    }

    /// Stops a stream and kills its process; unknown ids are ignored.
    pub fn detach_logs(&self, id: LogStreamId) {
        if let Some(task) = self.log_streams().tasks.remove(&id) {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(v: Vec<OsString>) -> Vec<String> {
        v.into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn container_argv_per_range() {
        let argv = |r, ts| strs(container_argv("abc", &range_args(r, CONTAINER_TAIL), ts));
        assert_eq!(
            argv(LogRange::Tail, true),
            ["logs", "-f", "--timestamps", "--tail", "1000", "abc"]
        );
        assert_eq!(
            argv(LogRange::Since10m, false),
            ["logs", "-f", "--since", "10m", "abc"]
        );
        assert_eq!(argv(LogRange::All, false), ["logs", "-f", "abc"]);
    }

    #[test]
    fn group_argv_per_range_and_service() {
        assert_eq!(
            strs(group_argv("shop", None, LogRange::Tail, false)),
            ["compose", "--ansi", "always", "-p", "shop", "logs", "-f", "--tail", "200"]
        );
        assert_eq!(
            strs(group_argv("shop", Some("api"), LogRange::Since10m, true)),
            [
                "compose",
                "--ansi",
                "always",
                "-p",
                "shop",
                "logs",
                "-f",
                "--timestamps",
                "--since",
                "10m",
                "api"
            ]
        );
        assert_eq!(
            strs(group_argv("shop", None, LogRange::All, false)),
            ["compose", "--ansi", "always", "-p", "shop", "logs", "-f"]
        );
    }

    #[test]
    fn since_args_rfc3339() {
        let t = OffsetDateTime::parse(
            "2026-11-25T09:14:03.512345678Z",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(
            since_args(Some(t)),
            ["--since", "2026-11-25T09:14:03.512345678Z"]
        );
        assert!(since_args(None).is_empty());
    }

    #[test]
    fn exit_line_red_only_for_error() {
        assert_eq!(
            exit_line(0, false),
            "\r\n── Container exited with code 0 ──\r\n"
        );
        assert_eq!(
            exit_line(1, true),
            "\r\n\x1b[31m── Container exited with code 1 ──\x1b[0m\r\n"
        );
    }

    #[test]
    fn log_target_serializes_with_kind() {
        let t = LogTarget::Group {
            repo: RepoId(3),
            project: "shop".into(),
            service: None,
        };
        assert_eq!(
            serde_json::to_string(&t).unwrap(),
            r#"{"kind":"group","repo":3,"project":"shop","service":null}"#
        );
        assert_eq!(serde_json::to_string(&LogStreamId(7)).unwrap(), r#""7""#);
        assert_eq!(
            serde_json::to_string(&LogRange::Since10m).unwrap(),
            r#""since10m""#
        );
    }
}
