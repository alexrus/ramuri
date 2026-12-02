//! Container and group actions through the `Containers` service against a
//! fake `docker` script.

mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ramuri_core::docker::{
    container_shell_command, ContainerAction, ContainerKey, Containers, DockerConfig, DockerError,
    GroupAction,
};
use ramuri_core::runtime::{CommandEvent, CommandPhase, CoreEvent};
use ramuri_core::terminals::OutputSink;
use ramuri_core::{ProcEnv, RepoId};
use support::fake_cli::fake_cli_streaming;
use support::sink::RecordingSink;

const FIXTURE: &str = include_str!("fixtures/docker/inspect.json");
const REPO: RepoId = RepoId(1);

#[derive(Default)]
struct Collect(Mutex<Vec<u8>>);

impl OutputSink for Collect {
    fn frame(&self, _offset: u64, bytes: &[u8]) -> bool {
        self.0.lock().unwrap().extend_from_slice(bytes);
        true
    }
    fn resync(&self) {}
}

struct Fx {
    svc: Arc<Containers>,
    sink: Arc<RecordingSink>,
    d: tempfile::TempDir,
    _root: tempfile::TempDir,
}

impl Drop for Fx {
    fn drop(&mut self) {
        self.svc.shutdown();
    }
}

/// Fake docker: lists the fixture, idles on events, and prints two lines for
/// `compose` calls. Every call is appended to `calls.txt`. Returns once the
/// service has listed the fixture groups.
fn fx(rt: &tokio::runtime::Runtime) -> Fx {
    let d = tempfile::tempdir().unwrap();
    let root_dir = tempfile::tempdir().unwrap();
    let root = root_dir.path().canonicalize().unwrap();
    std::fs::write(
        d.path().join("inspect.json"),
        FIXTURE.replace("__ROOT__", root.to_str().unwrap()),
    )
    .unwrap();
    std::fs::write(
        d.path().join("config.json"),
        r#"{"currentContext":"default"}"#,
    )
    .unwrap();
    let script = format!(
        r#"d='{d}'
echo "$*" >> "$d/calls.txt"
case "$*" in *" pull"*) [ -f "$d/fail-pull" ] && exit 1;; esac
case "$1" in
  ps) printf 'a1\nb2\n';;
  inspect) cat "$d/inspect.json";;
  events) case "$*" in *--until*) ;; *) sleep 30;; esac;;
  compose) echo line-one; echo line-two;;
esac"#,
        d = d.path().display()
    );
    fake_cli_streaming(d.path(), "docker", &script);
    let env = ProcEnv {
        path: format!("{}:/usr/bin:/bin", d.path().display()).into(),
        shell: "/bin/sh".into(),
        git: "/usr/bin/git".into(),
    };
    let config = DockerConfig {
        relist_debounce: Duration::from_millis(50),
        retry: Duration::from_millis(50),
        context_poll: Duration::from_millis(50),
        context_file: Some(d.path().join("config.json")),
    };
    let sink = Arc::new(RecordingSink::new());
    let svc = {
        let _g = rt.enter();
        let svc = Containers::new(config, env, sink.clone());
        svc.set_repos(vec![(REPO, root)]);
        svc
    };
    sink.wait_for_after(
        0,
        |e| matches!(e, CoreEvent::ContainersChanged(l) if !l.groups.is_empty()),
        Duration::from_secs(10),
    );
    Fx {
        svc,
        sink,
        d,
        _root: root_dir,
    }
}

fn commands(sink: &RecordingSink) -> Vec<CommandEvent> {
    sink.events()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::Command(c) => Some(c),
            _ => None,
        })
        .collect()
}

fn calls(d: &Path) -> Vec<String> {
    std::fs::read_to_string(d.join("calls.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn group_action_streams_output() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let fx = fx(&rt);
    let out = Arc::new(Collect::default());
    rt.block_on(fx.svc.group_action(
        REPO,
        "shop-api",
        GroupAction::Restart,
        Some(out.clone() as Arc<dyn OutputSink>),
    ))
    .unwrap();
    let text = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
    assert!(
        text.contains("line-one") && text.contains("line-two"),
        "{text}"
    );
    assert!(calls(fx.d.path()).contains(&"compose -p shop-api restart".to_owned()));
}

#[test]
fn container_action_unknown_key() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let fx = fx(&rt);
    let key = ContainerKey {
        project: "shop-api".into(),
        service: "nope".into(),
        number: 1,
    };
    let err = rt
        .block_on(
            fx.svc
                .container_action(REPO, &key, ContainerAction::Stop, None),
        )
        .unwrap_err();
    assert_eq!(err, DockerError::UnknownContainer);
}

#[test]
fn group_action_emits_command_events() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let fx = fx(&rt);
    rt.block_on(
        fx.svc
            .group_action(REPO, "shop-api", GroupAction::Restart, None),
    )
    .unwrap();
    let cmds = commands(&fx.sink);
    assert_eq!(cmds.len(), 2, "{cmds:#?}");
    assert_eq!(cmds[0].phase, CommandPhase::Started);
    assert_eq!(cmds[1].phase, CommandPhase::Finished { ok: true });
    assert_eq!(cmds[0].id, cmds[1].id);
    assert_eq!(cmds[0].program, "docker");
    assert_eq!(cmds[0].args, ["compose", "-p", "shop-api", "restart"]);
    assert_eq!(cmds[0].repo_id, REPO);
}

#[test]
fn failed_docker_step_finishes_not_ok() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let fx = fx(&rt);
    std::fs::write(fx.d.path().join("fail-pull"), "").unwrap();
    // PullUp needs the group's compose files on disk.
    for f in ["docker-compose.yml", "docker-compose.override.yml"] {
        std::fs::write(fx._root.path().canonicalize().unwrap().join(f), "").unwrap();
    }
    let res = rt.block_on(
        fx.svc
            .group_action(REPO, "shop-api", GroupAction::PullUp, None),
    );
    assert!(res.is_err());
    let cmds = commands(&fx.sink);
    assert_eq!(cmds.len(), 2, "up -d must not start: {cmds:#?}");
    assert_eq!(cmds[0].phase, CommandPhase::Started);
    assert_eq!(cmds[0].args.last().unwrap(), "pull");
    assert_eq!(cmds[1].phase, CommandPhase::Finished { ok: false });
}

#[test]
fn container_shell_quotes_name() {
    assert_eq!(
        container_shell_command("shop-api-1"),
        "docker exec -it shop-api-1 sh -c 'command -v bash >/dev/null && exec bash || exec sh'"
    );
    assert!(
        container_shell_command("a b;rm").contains("'a b;rm'"),
        "{}",
        container_shell_command("a b;rm")
    );
}
