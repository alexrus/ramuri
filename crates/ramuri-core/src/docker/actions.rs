//! Container and compose group actions: argv construction and execution.

use std::ffi::OsString;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::cli::DockerCli;
use super::model::{ComposeGroup, ContainerInfo, ContainerKey};
use super::service::Containers;
use super::DockerError;
use crate::ids::RepoId;
use crate::runtime::events::{CommandEvent, CommandPhase, CoreEvent, EventSink};
use crate::runtime::runner::next_job_id;

/// The shell command that opens an interactive shell in `container`
/// (bash when it has one, else sh). The name is shell-quoted: the command
/// runs through the user's shell.
pub fn container_shell_command(container: &str) -> String {
    format!(
        "docker exec -it {} sh -c 'command -v bash >/dev/null && exec bash || exec sh'",
        shell_words::quote(container)
    )
}
use crate::terminals::OutputSink;

/// Action on one container (⋯ menu of the container panel).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
    Pause,
    Unpause,
    Recreate,
    Rebuild,
    Remove,
}

/// Action on a whole compose project (⋯ menu of the group panel).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GroupAction {
    Start,
    Stop,
    Restart,
    Up,
    RebuildUp,
    PullUp,
    Down,
}

fn argv(parts: &[&str]) -> Vec<OsString> {
    parts.iter().map(OsString::from).collect()
}

/// `compose -p P --project-directory W -f F…`; refuses when a config file is gone.
fn compose_base(group: &ComposeGroup) -> Result<Vec<OsString>, DockerError> {
    if let Some(missing) = group.config_files.iter().find(|f| !f.is_file()) {
        return Err(DockerError::ComposeFileMissing(missing.clone()));
    }
    let mut v = argv(&["compose", "-p", &group.project, "--project-directory"]);
    v.push(group.working_dir.clone().into_os_string());
    for f in &group.config_files {
        v.push("-f".into());
        v.push(f.clone().into_os_string());
    }
    Ok(v)
}

fn with(mut base: Vec<OsString>, rest: &[&str]) -> Vec<OsString> {
    base.extend(rest.iter().map(OsString::from));
    base
}

/// Commands (run in order) for an action on one container.
pub fn container_argv(
    group: &ComposeGroup,
    c: &ContainerInfo,
    a: ContainerAction,
) -> Result<Vec<Vec<OsString>>, DockerError> {
    let verb = |v: &str| Ok(vec![argv(&[v, &c.id])]);
    match a {
        ContainerAction::Start => verb("start"),
        ContainerAction::Stop => verb("stop"),
        ContainerAction::Restart => verb("restart"),
        ContainerAction::Pause => verb("pause"),
        ContainerAction::Unpause => verb("unpause"),
        ContainerAction::Remove => Ok(vec![argv(&["rm", "-f", &c.id])]),
        ContainerAction::Recreate | ContainerAction::Rebuild => {
            let flag = if a == ContainerAction::Recreate {
                "--force-recreate"
            } else {
                "--build"
            };
            let base = compose_base(group)?;
            Ok(vec![with(
                base,
                &["up", "-d", flag, "--no-deps", &c.key.service],
            )])
        }
    }
}

/// Commands (run in order) for an action on a whole compose project.
pub fn group_argv(group: &ComposeGroup, a: GroupAction) -> Result<Vec<Vec<OsString>>, DockerError> {
    let verb = |v: &str| Ok(vec![argv(&["compose", "-p", &group.project, v])]);
    match a {
        GroupAction::Start => verb("start"),
        GroupAction::Stop => verb("stop"),
        GroupAction::Restart => verb("restart"),
        GroupAction::Up => Ok(vec![with(compose_base(group)?, &["up", "-d"])]),
        GroupAction::RebuildUp => Ok(vec![with(compose_base(group)?, &["up", "-d", "--build"])]),
        GroupAction::PullUp => {
            let base = compose_base(group)?;
            Ok(vec![
                with(base.clone(), &["pull"]),
                with(base, &["up", "-d"]),
            ])
        }
        GroupAction::Down => Ok(vec![with(compose_base(group)?, &["down"])]),
    }
}

/// Runs `docker <cmd>` as a user command: a `Command` event pair for the
/// status bar around it (shown as `docker …`, also when the standalone
/// `docker-compose` fallback runs).
pub(super) async fn run_reported(
    events: &dyn EventSink,
    cli: &DockerCli,
    repo: RepoId,
    cmd: &[OsString],
    out: Option<Arc<dyn OutputSink>>,
) -> Result<(), DockerError> {
    let id = next_job_id();
    let args: Vec<String> = cmd
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let emit = |phase| {
        events.emit(CoreEvent::Command(CommandEvent {
            id,
            repo_id: repo,
            program: "docker".to_owned(),
            args: args.clone(),
            phase,
        }))
    };
    emit(CommandPhase::Started);
    let result = cli.run(cmd, out).await;
    emit(CommandPhase::Finished { ok: result.is_ok() });
    result
}

/// True when the image looks locally built by compose: `<project>-<service>`
/// (or the older `<project>_<service>`); mirrors the UI's `canRebuild`.
pub fn can_rebuild(c: &ContainerInfo, project: &str) -> bool {
    let svc = &c.key.service;
    c.image.starts_with(&format!("{project}-{svc}"))
        || c.image.starts_with(&format!("{project}_{svc}"))
}

impl Containers {
    pub async fn container_action(
        &self,
        repo: RepoId,
        key: &ContainerKey,
        a: ContainerAction,
        sink: Option<Arc<dyn OutputSink>>,
    ) -> Result<(), DockerError> {
        let container = self.find(repo, key).ok_or(DockerError::UnknownContainer)?;
        let group = self
            .group(repo, &key.project)
            .ok_or(DockerError::UnknownGroup)?;
        let cmds = container_argv(&group, &container, a)?;
        self.run_all(repo, cmds, sink).await
    }

    pub async fn group_action(
        &self,
        repo: RepoId,
        project: &str,
        a: GroupAction,
        sink: Option<Arc<dyn OutputSink>>,
    ) -> Result<(), DockerError> {
        let group = self.group(repo, project).ok_or(DockerError::UnknownGroup)?;
        let cmds = group_argv(&group, a)?;
        self.run_all(repo, cmds, sink).await
    }

    /// Runs each command in order through [`run_reported`]; stops at the
    /// first error.
    async fn run_all(
        &self,
        repo: RepoId,
        cmds: Vec<Vec<OsString>>,
        sink: Option<Arc<dyn OutputSink>>,
    ) -> Result<(), DockerError> {
        let cli = self.cli().ok_or(DockerError::NotAvailable)?;
        for cmd in cmds {
            run_reported(self.sink.as_ref(), cli, repo, &cmd, sink.clone()).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::docker::model::{ContainerState, GroupTone};

    fn container(image: &str) -> ContainerInfo {
        ContainerInfo {
            key: ContainerKey {
                project: "shop".into(),
                service: "api".into(),
                number: 1,
            },
            id: "abc123".into(),
            name: "shop-api-1".into(),
            display: "api".into(),
            state: ContainerState::Running,
            exit_code: None,
            health: None,
            image: image.into(),
            started_at: None,
            finished_at: None,
            first_port: None,
        }
    }

    fn group(files: Vec<PathBuf>, dir: &std::path::Path) -> ComposeGroup {
        ComposeGroup {
            repo_id: RepoId(1),
            project: "shop".into(),
            working_dir: dir.to_path_buf(),
            config_files_missing: None,
            config_files: files,
            containers: vec![container("shop-api")],
            running: 1,
            tone: GroupTone::Green,
            declared_services: vec![],
            not_created: false,
            config_error: None,
        }
    }

    fn strs(cmds: Vec<Vec<OsString>>) -> Vec<Vec<String>> {
        cmds.into_iter()
            .map(|c| {
                c.into_iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect()
            })
            .collect()
    }

    /// Temp dir holding two compose files.
    fn files() -> (tempfile::TempDir, Vec<PathBuf>) {
        let d = tempfile::tempdir().unwrap();
        let f = vec![d.path().join("a.yml"), d.path().join("b.yml")];
        for p in &f {
            std::fs::write(p, "").unwrap();
        }
        (d, f)
    }

    #[test]
    fn start_stop_use_container_id() {
        let (d, f) = files();
        let g = group(f, d.path());
        let c = &g.containers[0];
        let run = |a| strs(container_argv(&g, c, a).unwrap());
        assert_eq!(run(ContainerAction::Start), [["start", "abc123"]]);
        assert_eq!(run(ContainerAction::Stop), [["stop", "abc123"]]);
        assert_eq!(run(ContainerAction::Restart), [["restart", "abc123"]]);
        assert_eq!(run(ContainerAction::Pause), [["pause", "abc123"]]);
        assert_eq!(run(ContainerAction::Unpause), [["unpause", "abc123"]]);
        assert_eq!(run(ContainerAction::Remove), [["rm", "-f", "abc123"]]);
    }

    #[test]
    fn recreate_uses_compose_with_files() {
        let (d, f) = files();
        let g = group(f.clone(), d.path());
        let c = &g.containers[0];
        let w = d.path().to_string_lossy().into_owned();
        let (a, b) = (f[0].to_string_lossy(), f[1].to_string_lossy());
        let expect = |flag: &str| {
            vec![[
                "compose",
                "-p",
                "shop",
                "--project-directory",
                &w,
                "-f",
                &a,
                "-f",
                &b,
                "up",
                "-d",
                flag,
                "--no-deps",
                "api",
            ]
            .map(String::from)
            .to_vec()]
        };
        assert_eq!(
            strs(container_argv(&g, c, ContainerAction::Recreate).unwrap()),
            expect("--force-recreate")
        );
        assert_eq!(
            strs(container_argv(&g, c, ContainerAction::Rebuild).unwrap()),
            expect("--build")
        );
    }

    #[test]
    fn group_simple_verbs_and_rebuild_up() {
        let (d, f) = files();
        let g = group(f, d.path());
        let run = |a| strs(group_argv(&g, a).unwrap());
        assert_eq!(run(GroupAction::Stop), [["compose", "-p", "shop", "stop"]]);
        assert_eq!(
            run(GroupAction::Start),
            [["compose", "-p", "shop", "start"]]
        );
        assert_eq!(
            run(GroupAction::Restart),
            [["compose", "-p", "shop", "restart"]]
        );
        let up = &run(GroupAction::RebuildUp)[0];
        assert_eq!(&up[up.len() - 3..], ["up", "-d", "--build"]);
        let down = &run(GroupAction::Down)[0];
        assert_eq!(down.last().unwrap(), "down");
    }

    #[test]
    fn up_uses_compose_base() {
        let (d, f) = files();
        let g = group(f.clone(), d.path());
        let w = d.path().to_string_lossy().into_owned();
        let (a, b) = (f[0].to_string_lossy(), f[1].to_string_lossy());
        assert_eq!(
            strs(group_argv(&g, GroupAction::Up).unwrap()),
            [[
                "compose",
                "-p",
                "shop",
                "--project-directory",
                &w,
                "-f",
                &a,
                "-f",
                &b,
                "up",
                "-d"
            ]]
        );
        std::fs::remove_file(&f[1]).unwrap();
        assert_eq!(
            group_argv(&g, GroupAction::Up).unwrap_err(),
            DockerError::ComposeFileMissing(f[1].clone())
        );
    }

    #[test]
    fn pull_up_is_two_commands() {
        let (d, f) = files();
        let g = group(f, d.path());
        let cmds = strs(group_argv(&g, GroupAction::PullUp).unwrap());
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0].last().unwrap(), "pull");
        assert_eq!(&cmds[1][cmds[1].len() - 2..], ["up", "-d"]);
        assert_eq!(cmds[0][..cmds[0].len() - 1], cmds[1][..cmds[1].len() - 2]);
    }

    #[test]
    fn missing_config_file_refuses_up_but_allows_stop() {
        let (d, f) = files();
        std::fs::remove_file(&f[1]).unwrap();
        let g = group(f.clone(), d.path());
        let c = &g.containers[0];
        let err = DockerError::ComposeFileMissing(f[1].clone());
        assert_eq!(
            container_argv(&g, c, ContainerAction::Recreate).unwrap_err(),
            err
        );
        assert_eq!(group_argv(&g, GroupAction::Down).unwrap_err(), err);
        assert_eq!(
            strs(container_argv(&g, c, ContainerAction::Stop).unwrap()),
            [["stop", "abc123"]]
        );
        assert!(group_argv(&g, GroupAction::Stop).is_ok());
    }

    #[test]
    fn can_rebuild_matches_both_separators() {
        assert!(can_rebuild(&container("shop-api"), "shop"));
        assert!(can_rebuild(&container("shop_api:latest"), "shop"));
    }

    #[test]
    fn can_rebuild_needs_the_service_in_the_name() {
        // container() has service "api"
        assert!(can_rebuild(&container("shop-api"), "shop"));
        assert!(!can_rebuild(&container("shop-worker"), "shop"));
    }

    #[test]
    fn can_rebuild_false_for_postgres_16() {
        assert!(!can_rebuild(&container("postgres:16"), "shop"));
    }
}
