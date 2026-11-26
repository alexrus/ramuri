//! Log streams of the `Containers` service against a fake `docker` script:
//! closing line, re-attach on recreate, and process lifetime. Also details
//! and stats through the service.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ramuri_core::docker::{
    ContainerKey, Containers, DockerConfig, DockerError, LogRange, LogStreamId, LogTarget,
};
use ramuri_core::runtime::CoreEvent;
use ramuri_core::terminals::OutputSink;
use ramuri_core::{ProcEnv, RepoId};
use support::fake_cli::fake_cli_streaming;
use support::sink::RecordingSink;
use tempfile::TempDir;

const FIXTURE: &str = include_str!("fixtures/docker/inspect.json");
const REPO: RepoId = RepoId(1);
const WAIT: Duration = Duration::from_secs(10);

/// Records every frame with its offset.
#[derive(Default)]
struct Collect(Mutex<Vec<(u64, Vec<u8>)>>);

impl OutputSink for Collect {
    fn frame(&self, offset: u64, bytes: &[u8]) -> bool {
        self.0.lock().unwrap().push((offset, bytes.to_vec()));
        true
    }
    fn resync(&self) {}
}

impl Collect {
    fn text(&self) -> String {
        let frames = self.0.lock().unwrap();
        let mut out = Vec::new();
        for (_, b) in frames.iter() {
            out.extend_from_slice(b);
        }
        String::from_utf8(out).unwrap()
    }

    /// Frames are contiguous: each starts where the previous ended.
    fn assert_contiguous(&self) {
        let frames = self.0.lock().unwrap();
        let mut at = 0;
        for (offset, b) in frames.iter() {
            assert_eq!(*offset, at, "frame offsets: {frames:?}");
            at += b.len() as u64;
        }
    }

    fn wait_for(&self, needle: &str) -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            let text = self.text();
            if text.contains(needle) {
                return text;
            }
            assert!(Instant::now() < deadline, "no {needle:?} in {text:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

struct Fx {
    svc: Arc<Containers>,
    d: TempDir,
    root: PathBuf,
    _root_dir: TempDir,
    rt: tokio::runtime::Runtime,
}

impl Drop for Fx {
    fn drop(&mut self) {
        self.svc.shutdown();
    }
}

/// Fake docker: `inspect` prints `inspect.json`, the live `events` streams new
/// lines of `events.log`, `logs` and `compose` source `logs.sh` with `$last`
/// set to the last argument. Every call is appended to `calls.txt`. Returns once the
/// service has listed the fixture groups.
fn fx(logs_sh: &str) -> Fx {
    let d = tempfile::tempdir().unwrap();
    let root_dir = tempfile::tempdir().unwrap();
    let root = root_dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("local_docker")).unwrap();
    write_inspect(d.path(), &root, "a1a1", STARTED);
    std::fs::write(d.path().join("events.log"), "").unwrap();
    std::fs::write(d.path().join("logs.sh"), logs_sh).unwrap();
    std::fs::write(
        d.path().join("config.json"),
        r#"{"currentContext":"default"}"#,
    )
    .unwrap();
    let script = format!(
        r#"d='{d}'
echo "$*" >> "$d/calls.txt"
for a; do last=$a; done
case "$1" in
  ps) printf 'a1\nb2\n';;
  inspect) cat "$d/inspect.json";;
  logs|compose) . "$d/logs.sh";;
  stats) echo '{{"CPUPerc":"1.50%","MemUsage":"10MiB / 1GiB","NetIO":"1kB / 2kB"}}';;
  events)
    case "$*" in
      *--until*) ;;
      *) n=0
         while :; do
           t=$(($(wc -l < "$d/events.log")))
           if [ "$t" -gt "$n" ]; then sed -n "$((n+1)),${{t}}p" "$d/events.log"; n=$t; fi
           sleep 0.02
         done;;
    esac;;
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
    let rt = tokio::runtime::Runtime::new().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let svc = {
        let _g = rt.enter();
        let svc = Containers::new(config, env, sink.clone());
        svc.set_repos(vec![(REPO, root.clone())]);
        svc
    };
    sink.wait_for_after(
        0,
        |e| matches!(e, CoreEvent::ContainersChanged(l) if !l.groups.is_empty()),
        WAIT,
    );
    Fx {
        svc,
        d,
        root,
        _root_dir: root_dir,
        rt,
    }
}

/// `StartedAt` of the fixture containers.
const STARTED: &str = "2026-11-25T09:14:03.512345678Z";

/// Writes the fixture with the api container's id prefix `a1a1` replaced by
/// `api` and every `StartedAt` set to `started`.
fn write_inspect(d: &Path, root: &Path, api: &str, started: &str) {
    let text = FIXTURE
        .replace("__ROOT__", root.to_str().unwrap())
        .replace("a1a1", api)
        .replace(STARTED, started);
    let tmp = d.join("inspect.json.tmp");
    std::fs::write(&tmp, text).unwrap();
    std::fs::rename(tmp, d.join("inspect.json")).unwrap();
}

/// Writes the fixture plus a `created` (never started) replacement of the api
/// container with id prefix `new`, as compose leaves it mid-recreate.
fn write_inspect_mid_recreate(d: &Path, root: &Path, new: &str) {
    let text = FIXTURE.replace("__ROOT__", root.to_str().unwrap());
    let mut items: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    let mut copy = items[0].clone();
    copy["Id"] = full_id(new).into();
    copy["Created"] = "2026-11-25T10:00:00Z".into();
    copy["State"] = serde_json::json!({
        "Status": "created", "ExitCode": 0,
        "StartedAt": "0001-01-01T00:00:00Z", "FinishedAt": "0001-01-01T00:00:00Z"
    });
    items.push(copy);
    let tmp = d.join("inspect.json.tmp");
    std::fs::write(&tmp, serde_json::to_string(&items).unwrap()).unwrap();
    std::fs::rename(tmp, d.join("inspect.json")).unwrap();
}

/// Writes the fixture with the shop-api `api` container running or exited 0.
fn write_inspect_api(d: &Path, root: &Path, running: bool) {
    let text = FIXTURE.replace("__ROOT__", root.to_str().unwrap());
    let mut items: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    if !running {
        let state = &mut items[0]["State"];
        state["Status"] = "exited".into();
        state["Running"] = false.into();
        state.as_object_mut().unwrap().remove("Health");
    }
    let tmp = d.join("inspect.json.tmp");
    std::fs::write(&tmp, serde_json::to_string(&items).unwrap()).unwrap();
    std::fs::rename(tmp, d.join("inspect.json")).unwrap();
}

fn full_id(prefix: &str) -> String {
    prefix.repeat(64 / prefix.len())
}

fn key(service: &str) -> ContainerKey {
    ContainerKey {
        project: "shop-api".into(),
        service: service.into(),
        number: 1,
    }
}

impl Fx {
    fn attach(&self, service: &str, timestamps: bool, out: &Arc<Collect>) -> LogStreamId {
        let _g = self.rt.enter();
        self.svc
            .attach_logs(
                LogTarget::Container {
                    repo: REPO,
                    key: key(service),
                },
                LogRange::Tail,
                timestamps,
                out.clone() as Arc<dyn OutputSink>,
            )
            .unwrap()
    }

    fn attach_group(&self, out: &Arc<Collect>) -> LogStreamId {
        let _g = self.rt.enter();
        self.svc
            .attach_logs(
                LogTarget::Group {
                    repo: REPO,
                    project: "shop-api".into(),
                    service: None,
                },
                LogRange::Tail,
                false,
                out.clone() as Arc<dyn OutputSink>,
            )
            .unwrap()
    }

    /// Sets the api container running or stopped and waits for the re-list.
    fn set_api_running(&self, running: bool) {
        write_inspect_api(self.d.path(), &self.root, running);
        self.push_start_event(&full_id("a1a1"));
        let deadline = Instant::now() + WAIT;
        while self.svc.group(REPO, "shop-api").unwrap().running != u32::from(running) {
            assert!(Instant::now() < deadline, "group never re-listed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The first call that starts with `prefix`.
    fn wait_call_prefix(&self, prefix: &str) -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(c) = self.calls().into_iter().find(|c| c.starts_with(prefix)) {
                return c;
            }
            assert!(
                Instant::now() < deadline,
                "no call {prefix:?} in {:?}",
                self.calls()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.d.path().join("calls.txt"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn wait_call(&self, call: &str) {
        let deadline = Instant::now() + WAIT;
        while !self.calls().iter().any(|c| c == call) {
            assert!(
                Instant::now() < deadline,
                "no call {call:?} in {:?}",
                self.calls()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn push_start_event(&self, id: &str) {
        use std::io::Write;
        let line = format!(
            r#"{{"Type":"container","Action":"start","Actor":{{"ID":"{id}","Attributes":{{"com.docker.compose.project":"shop-api"}}}},"time":1}}"#
        );
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(self.d.path().join("events.log"))
            .unwrap();
        writeln!(f, "{line}").unwrap();
    }

    /// Pid written by a `logs.sh` that runs `echo $$ > "$d/pid"; exec sleep 30`.
    fn wait_pid(&self) -> String {
        let file = self.d.path().join("pid");
        let deadline = Instant::now() + WAIT;
        loop {
            if let Ok(pid) = std::fs::read_to_string(&file) {
                if !pid.trim().is_empty() {
                    return pid.trim().to_owned();
                }
            }
            assert!(Instant::now() < deadline, "logs process never started");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// True while `pid` is a live (non-zombie) process.
fn alive(pid: &str) -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    let stat = stat.trim();
    !stat.is_empty() && !stat.starts_with('Z')
}

fn wait_dead(pid: &str) {
    let deadline = Instant::now() + WAIT;
    while alive(pid) {
        assert!(Instant::now() < deadline, "process {pid} still alive");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn logs_streams_and_closes_with_exit_line() {
    let fx = fx(r#"printf 'one\r\ntwo\r\n'"#);
    let out = Arc::new(Collect::default());
    fx.attach("migrate", true, &out);
    let text = out.wait_for("exited");
    assert_eq!(
        text,
        "one\r\ntwo\r\n\r\n\x1b[31m── Container exited with code 1 ──\x1b[0m\r\n"
    );
    out.assert_contiguous();
    assert!(fx.calls().contains(&format!(
        "logs -f --timestamps --tail 1000 {}",
        full_id("b2b2")
    )));
}

#[test]
fn logs_reattach_on_recreate() {
    let fx = fx(r#"echo "out-$last""#);
    let out = Arc::new(Collect::default());
    fx.attach("api", false, &out);
    let old = full_id("a1a1");
    out.wait_for(&format!("out-{old}"));
    fx.wait_call(&format!("logs -f --tail 1000 {old}"));

    write_inspect(fx.d.path(), &fx.root, "f6f6", "2026-11-25T10:00:00.25Z");
    let new = full_id("f6f6");
    fx.push_start_event(&new);
    let text = out.wait_for(&format!("out-{new}"));
    assert_eq!(
        text,
        format!("out-{old}\n\r\n── Recreated ──\r\nout-{new}\n")
    );
    out.assert_contiguous();
    fx.wait_call(&format!("logs -f --since 2026-11-25T10:00:00.25Z {new}"));
}

#[test]
fn logs_stay_on_running_container_mid_recreate() {
    let fx = fx(r#"echo "out-$last""#);
    let out = Arc::new(Collect::default());
    fx.attach("api", false, &out);
    let old = full_id("a1a1");
    out.wait_for(&format!("out-{old}"));
    fx.wait_call(&format!("logs -f --tail 1000 {old}"));

    // The replacement exists next to the running old container.
    let lists = fx.calls().iter().filter(|c| c.starts_with("ps ")).count();
    write_inspect_mid_recreate(fx.d.path(), &fx.root, "f6f6");
    let new = full_id("f6f6");
    fx.push_start_event(&new);
    let deadline = Instant::now() + WAIT;
    while fx.calls().iter().filter(|c| c.starts_with("ps ")).count() <= lists {
        assert!(Instant::now() < deadline, "no re-list");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));
    assert!(!fx
        .calls()
        .iter()
        .any(|c| c.starts_with("logs") && c.contains(&new)));
    let api = fx.svc.find(REPO, &key("api")).unwrap();
    assert_eq!(
        (api.id.as_str(), api.display.as_str()),
        (old.as_str(), "api")
    );

    // The old one is gone and the replacement runs: re-attach once.
    write_inspect(fx.d.path(), &fx.root, "f6f6", "2026-11-25T10:00:00.25Z");
    fx.push_start_event(&new);
    let text = out.wait_for(&format!("out-{new}"));
    assert_eq!(
        text,
        format!("out-{old}\n\r\n── Recreated ──\r\nout-{new}\n")
    );
    out.assert_contiguous();
}

#[test]
fn logs_resume_after_restart_with_same_id() {
    let fx = fx(r#"echo "out-$last""#);
    let out = Arc::new(Collect::default());
    fx.attach("api", false, &out);
    let id = full_id("a1a1");
    out.wait_for(&format!("out-{id}"));
    fx.wait_call(&format!("logs -f --tail 1000 {id}"));

    write_inspect(fx.d.path(), &fx.root, "a1a1", "2026-11-25T10:00:00Z");
    fx.push_start_event(&id);
    fx.wait_call(&format!("logs -f --since 2026-11-25T10:00:00Z {id}"));
    let line = format!("out-{id}\n");
    let text = out.wait_for(&line.repeat(2));
    assert_eq!(text, line.repeat(2));
    out.assert_contiguous();
}

const ALL_STOPPED: &str = "\r\n\x1b[90m── All containers stopped ──\x1b[0m\r\n";
const GROUP_FOLLOW: &str = "compose --ansi always -p shop-api logs -f";

#[test]
fn group_logs_resume_when_project_starts_again() {
    let fx = fx(r#"echo "out""#);
    let out = Arc::new(Collect::default());
    fx.attach_group(&out);
    out.wait_for("out\n");
    fx.wait_call(&format!("{GROUP_FOLLOW} --tail 200"));

    // Stop all: compose's process has exited; the stream closes and waits.
    fx.set_api_running(false);
    out.wait_for("All containers stopped");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(out.text(), format!("out\n{ALL_STOPPED}"));

    // Started again: re-attach with --since the time the process ended.
    fx.set_api_running(true);
    let call = fx.wait_call_prefix(&format!("{GROUP_FOLLOW} --since "));
    let since = call.rsplit(' ').next().unwrap();
    time::OffsetDateTime::parse(since, &time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|e| panic!("{call}: {e}"));
    let text = out.wait_for(&format!("{ALL_STOPPED}out\n"));
    assert_eq!(text, format!("out\n{ALL_STOPPED}out\n"));
    out.assert_contiguous();
}

#[test]
fn group_logs_opened_on_stopped_project_resume_on_start() {
    let fx = fx(r#"echo "out""#);
    fx.set_api_running(false);
    let out = Arc::new(Collect::default());
    fx.attach_group(&out);
    let text = out.wait_for("All containers stopped");
    assert_eq!(text, format!("out\n{ALL_STOPPED}"));

    fx.set_api_running(true);
    fx.wait_call_prefix(&format!("{GROUP_FOLLOW} --since "));
    let text = out.wait_for(&format!("{ALL_STOPPED}out\n"));
    assert_eq!(text, format!("out\n{ALL_STOPPED}out\n"));
    out.assert_contiguous();
}

#[test]
fn detach_kills_process() {
    let fx = fx(r#"echo $$ > "$d/pid"; exec sleep 30"#);
    let out = Arc::new(Collect::default());
    let id = fx.attach("api", false, &out);
    let pid = fx.wait_pid();
    assert!(alive(&pid));
    fx.svc.detach_logs(id);
    wait_dead(&pid);
}

#[test]
fn shutdown_kills_streams() {
    let fx = fx(r#"echo $$ > "$d/pid"; exec sleep 30"#);
    let out = Arc::new(Collect::default());
    fx.attach("api", false, &out);
    let pid = fx.wait_pid();
    fx.svc.shutdown();
    wait_dead(&pid);
}

#[test]
fn details_and_stats_through_service() {
    let fx = fx("");
    let d = fx.rt.block_on(fx.svc.details(REPO, &key("api"))).unwrap();
    assert_eq!(d.image, "shop/api:dev");
    assert_eq!(d.networks[0].ip, "172.18.0.2");
    let s = fx.rt.block_on(fx.svc.stats(REPO, &key("api"))).unwrap();
    assert_eq!(s.mem_limit, "1GiB");
    assert!(fx.calls().contains(&format!(
        "stats --no-stream --format {{{{json .}}}} {}",
        full_id("a1a1")
    )));
    let err = fx
        .rt
        .block_on(fx.svc.details(REPO, &key("nope")))
        .unwrap_err();
    assert_eq!(err, DockerError::UnknownContainer);
}
