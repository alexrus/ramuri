mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};

use ramuri_core::docker::{DockerCli, DockerError};
use ramuri_core::terminals::OutputSink;
use ramuri_core::ProcEnv;
use support::fake_cli::{fake_cli, fake_cli_streaming, recorded_args};

const FIXTURE: &str = include_str!("fixtures/docker/inspect.json");

fn env_with_path(dir: &Path) -> ProcEnv {
    ProcEnv {
        // The fake script itself needs `cat`.
        path: format!("{}:/usr/bin:/bin", dir.display()).into(),
        shell: "/bin/sh".into(),
        git: "/usr/bin/git".into(),
    }
}

fn cli(dir: &Path) -> DockerCli {
    DockerCli::find(&env_with_path(dir)).expect("fake docker")
}

/// Fake docker: `ps` prints `ps_out`, `inspect` prints the fixture and exits `inspect_code`.
/// Every call appends its argv to `calls.txt`.
fn fake_docker(dir: &Path, ps_out: &str, inspect_code: i32) {
    let fixture = dir.join("inspect.json");
    std::fs::write(&fixture, FIXTURE.replace("__ROOT__", "/tmp/x")).unwrap();
    let script = format!(
        "echo \"$*\" >> '{calls}'\n\
         case \"$1\" in\n\
           ps) printf '{ps_out}';;\n\
           inspect) cat '{fx}'; exit {inspect_code};;\n\
         esac",
        calls = dir.join("calls.txt").display(),
        fx = fixture.display(),
    );
    fake_cli(dir, "docker", &script);
}

fn calls(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("calls.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn find_none_without_docker() {
    let dir = tempfile::tempdir().unwrap();
    assert!(DockerCli::find(&env_with_path(dir.path())).is_none());
}

#[tokio::test]
async fn list_runs_ps_then_inspect() {
    let dir = tempfile::tempdir().unwrap();
    fake_docker(dir.path(), "id1\\nid2\\n", 0);
    let list = cli(dir.path()).list().await.unwrap();
    assert!(!list.is_empty());
    assert_eq!(
        calls(dir.path()),
        vec![
            "ps -aq --no-trunc --filter label=com.docker.compose.project".to_string(),
            "inspect id1 id2".to_string(),
        ]
    );
}

#[tokio::test]
async fn list_empty_skips_inspect() {
    let dir = tempfile::tempdir().unwrap();
    fake_docker(dir.path(), "", 0);
    assert!(cli(dir.path()).list().await.unwrap().is_empty());
    assert_eq!(calls(dir.path()).len(), 1);
}

#[tokio::test]
async fn list_tolerates_partial_inspect() {
    let dir = tempfile::tempdir().unwrap();
    fake_docker(dir.path(), "id1\\n", 1);
    assert!(!cli(dir.path()).list().await.unwrap().is_empty());
}

#[tokio::test]
async fn run_error_carries_stderr() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "docker", "echo boom >&2; exit 2");
    let err = cli(dir.path()).run(&["up".into()], None).await.unwrap_err();
    assert_eq!(
        err,
        DockerError::Command {
            code: Some(2),
            stderr: "boom".into()
        }
    );
}

#[derive(Default)]
struct Collect(Mutex<Vec<u8>>);

impl OutputSink for Collect {
    fn frame(&self, _offset: u64, bytes: &[u8]) -> bool {
        self.0.lock().unwrap().extend_from_slice(bytes);
        true
    }
    fn resync(&self) {}
}

#[tokio::test]
async fn run_streams_stdout_and_stderr_to_sink() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "docker", "echo out; echo err >&2");
    let sink = Arc::new(Collect::default());
    cli(dir.path())
        .run(&["up".into()], Some(sink.clone() as Arc<dyn OutputSink>))
        .await
        .unwrap();
    let text = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("out") && text.contains("err"), "{text}");
}

#[tokio::test]
async fn stats_parses() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(
        dir.path(),
        "docker",
        r#"echo '{"CPUPerc":"2.40%","MemUsage":"184MiB / 512MiB","NetIO":"3.1MB / 1.4MB"}'"#,
    );
    let s = cli(dir.path()).stats("abc").await.unwrap();
    assert_eq!(s.cpu_percent, 2.4);
    assert_eq!(s.mem_used, "184MiB");
    assert_eq!(s.mem_limit, "512MiB");
    assert_eq!(s.net_io, "3.1MB / 1.4MB");
    assert_eq!(
        recorded_args(dir.path()),
        ["stats", "--no-stream", "--format", "{{json .}}", "abc"]
    );
}

#[tokio::test]
async fn replay_and_follow_events() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(
        dir.path(),
        "docker",
        r#"echo '{"Action":"start","Actor":{"ID":"abc","Attributes":{}},"time":5}'; echo junk; echo '{"Action":"exec_start: sh","Actor":{"ID":"abc","Attributes":{}},"time":6}'"#,
    );
    let c = cli(dir.path());
    let evs = c.replay_events("100", 200).await.unwrap();
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].action, "start");
    let args = recorded_args(dir.path());
    assert_eq!(&args[..5], ["events", "--since", "100", "--until", "200"]);
    assert!(args.contains(&"type=container".to_string()));

    let (mut child, mut lines) = c.follow_events(200).unwrap();
    let first = lines.next_line().await.unwrap().unwrap();
    assert!(first.contains("start"));
    let args = recorded_args(dir.path());
    assert_eq!(&args[..3], ["events", "--since", "200"]);
    assert!(!args.contains(&"--until".to_string()));
    let _ = child.kill().await;
}

/// Fake `docker` whose compose plugin works or not, plus a fake standalone
/// `docker-compose`. Each appends its argv to `<name>.txt`.
fn fake_compose_pair(dir: &Path, plugin_works: bool) {
    let calls = |name: &str| dir.join(format!("{name}.txt")).display().to_string();
    let plugin = if plugin_works {
        "echo plugin"
    } else {
        "echo 'docker: unknown command: docker compose' >&2; exit 1"
    };
    fake_cli_streaming(
        dir,
        "docker",
        &format!(
            "echo \"$*\" >> '{}'\ncase \"$1\" in compose) {plugin};; esac",
            calls("docker")
        ),
    );
    fake_cli_streaming(
        dir,
        "docker-compose",
        &format!(
            "echo \"$*\" >> '{}'\necho standalone",
            calls("docker-compose")
        ),
    );
}

fn lines_of(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(format!("{name}.txt")))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn os_args(v: &[&str]) -> Vec<std::ffi::OsString> {
    v.iter().map(Into::into).collect()
}

fn sink_text(sink: &Collect) -> String {
    String::from_utf8(sink.0.lock().unwrap().clone()).unwrap()
}

#[tokio::test]
async fn compose_uses_plugin_when_it_works() {
    let dir = tempfile::tempdir().unwrap();
    fake_compose_pair(dir.path(), true);
    let c = cli(dir.path());
    let sink = Arc::new(Collect::default());
    c.run(
        &os_args(&["compose", "-p", "shop", "stop"]),
        Some(sink.clone() as Arc<dyn OutputSink>),
    )
    .await
    .unwrap();
    c.run(&os_args(&["compose", "-p", "shop", "start"]), None)
        .await
        .unwrap();
    assert_eq!(
        lines_of(dir.path(), "docker"),
        [
            "compose version",
            "compose -p shop stop",
            "compose -p shop start"
        ]
    );
    assert!(lines_of(dir.path(), "docker-compose").is_empty());
    assert_eq!(sink_text(&sink), "plugin\n");
}

#[tokio::test]
async fn compose_falls_back_to_docker_compose() {
    let dir = tempfile::tempdir().unwrap();
    fake_compose_pair(dir.path(), false);
    let c = cli(dir.path());
    let sink = Arc::new(Collect::default());
    c.run(
        &os_args(&["compose", "-p", "shop", "stop"]),
        Some(sink.clone() as Arc<dyn OutputSink>),
    )
    .await
    .unwrap();
    // A clone shares the detection: no second probe.
    let mut child = c
        .clone()
        .spawn_piped(&os_args(&[
            "compose", "--ansi", "always", "-p", "shop", "logs", "-f",
        ]))
        .await
        .unwrap();
    child.wait().await.unwrap();
    // Plain docker commands are untouched.
    c.run(&os_args(&["ps"]), None).await.unwrap();
    assert_eq!(lines_of(dir.path(), "docker"), ["compose version", "ps"]);
    assert_eq!(
        lines_of(dir.path(), "docker-compose"),
        ["-p shop stop", "--ansi always -p shop logs -f"]
    );
    assert_eq!(sink_text(&sink), "standalone\n");
}

#[tokio::test]
async fn compose_without_plugin_or_standalone_fails_as_command() {
    let dir = tempfile::tempdir().unwrap();
    fake_compose_pair(dir.path(), false);
    std::fs::remove_file(dir.path().join("docker-compose")).unwrap();
    let err = cli(dir.path())
        .run(&os_args(&["compose", "-p", "shop", "stop"]), None)
        .await
        .unwrap_err();
    assert_eq!(
        err,
        DockerError::Command {
            code: Some(1),
            stderr: "docker: unknown command: docker compose".into()
        }
    );
}

const COMPOSE_JSON: &str = r#"{"name":"shop","services":{"web":{},"db":{}}}"#;

#[tokio::test]
async fn compose_config_runs_in_folder() {
    let dir = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.txt");
    fake_cli(
        dir.path(),
        "docker",
        &format!(
            "{{ pwd; echo \"$*\"; }} > '{}'\nprintf '%s' '{COMPOSE_JSON}'",
            out.display()
        ),
    );
    let config = cli(dir.path()).compose_config(proj.path()).await.unwrap();
    assert_eq!(config.name, "shop");
    assert_eq!(config.services, vec!["db".to_string(), "web".to_string()]);
    let text = std::fs::read_to_string(out).unwrap();
    let mut lines = text.lines();
    assert_eq!(
        Path::new(lines.next().unwrap()).canonicalize().unwrap(),
        proj.path().canonicalize().unwrap()
    );
    assert_eq!(lines.next().unwrap(), "compose config --format json");
}

#[tokio::test]
async fn compose_config_failure_returns_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    fake_cli(
        dir.path(),
        "docker",
        "echo 'yaml: line 3: bad' >&2\nexit 15",
    );
    let err = cli(dir.path())
        .compose_config(proj.path())
        .await
        .unwrap_err();
    assert_eq!(
        err,
        DockerError::Command {
            code: Some(15),
            stderr: "yaml: line 3: bad".into()
        }
    );
}

#[tokio::test]
async fn compose_config_times_out() {
    let dir = tempfile::tempdir().unwrap();
    let proj = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "docker", "sleep 5");
    let started = std::time::Instant::now();
    let err = cli(dir.path())
        .compose_config_within(proj.path(), std::time::Duration::from_millis(200))
        .await
        .unwrap_err();
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
    assert_eq!(
        err,
        DockerError::Command {
            code: None,
            stderr: "docker compose config timed out".into()
        }
    );
}
