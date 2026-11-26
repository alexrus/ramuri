mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};

use ramuri_core::docker::{DockerCli, DockerError};
use ramuri_core::terminals::OutputSink;
use ramuri_core::ProcEnv;
use support::fake_cli::{fake_cli, recorded_args};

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
