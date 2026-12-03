//! The `Containers` service against a fake `docker` script: initial list,
//! debounced re-lists from events, stop memory, daemon loss, callbacks and
//! context switches.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ramuri_core::docker::{ComposeGroup, ContainerList, ContainerState, Containers, DockerConfig};
use ramuri_core::providers::{ContainerChange, ContainerProvider};
use ramuri_core::runtime::{CommandPhase, CoreEvent};
use ramuri_core::{ProcEnv, RepoId};
use serde_json::Value;
use support::fake_cli::fake_cli_streaming;
use support::sink::RecordingSink;
use tempfile::TempDir;
use tokio::runtime::Runtime;

const WAIT: Duration = Duration::from_secs(10);
const FIXTURE: &str = include_str!("fixtures/docker/inspect.json");
const API: &str = "a1a1";
const MIGRATE: &str = "b2b2";
const REPO: RepoId = RepoId(1);

/// Fake `docker`. Every call appends its argv to `calls.txt`. `ps` and
/// `events` fail while `down` exists. `inspect` prints `inspect.json`. The
/// replay (`--until`) prints `replay.log`; the follow streams new lines of
/// `events.log` and exits once `down` appears. `compose config` appends its
/// working dir to `config_calls.txt` (after reading `config.json`), sleeps
/// 0.3 s when `slow` is in that dir, fails with `yaml: bad` when `fail` is,
/// else prints what it read.
fn fake_docker(d: &Path) {
    let script = format!(
        r#"d='{d}'
echo "$*" >> "$d/calls.txt"
case "$1" in
  ps) [ -f "$d/down" ] && exit 1; printf 'a1\nb2\n';;
  inspect) cat "$d/inspect.json";;
  events)
    [ -f "$d/down" ] && exit 1
    case "$*" in
      *--until*) cat "$d/replay.log" 2>/dev/null;;
      *) n=0
         while [ ! -f "$d/down" ]; do
           t=$(($(wc -l < "$d/events.log")))
           if [ "$t" -gt "$n" ]; then sed -n "$((n+1)),${{t}}p" "$d/events.log"; n=$t; fi
           sleep 0.02
         done;;
    esac;;
  compose)
    case "$*" in
      *config*)
        out=$(cat "$(pwd)/config.json" 2>/dev/null)
        echo "$(pwd)" >> "$d/config_calls.txt"
        [ -f "$(pwd)/slow" ] && sleep 0.3
        if [ -f "$(pwd)/fail" ]; then echo 'yaml: bad' >&2; exit 1; fi
        printf '%s' "$out";;
    esac;;
esac"#,
        d = d.display()
    );
    std::fs::write(d.join("events.log"), "").unwrap();
    fake_cli_streaming(d, "docker", &script);
}

fn env_with_path(dir: &Path) -> ProcEnv {
    ProcEnv {
        path: format!("{}:/usr/bin:/bin", dir.display()).into(),
        shell: "/bin/sh".into(),
        git: "/usr/bin/git".into(),
    }
}

fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

struct Fx {
    svc: Arc<Containers>,
    sink: Arc<RecordingSink>,
    /// Fake docker state.
    d: TempDir,
    /// Repo root (canonical).
    root: PathBuf,
    _root_dir: TempDir,
    rt: Runtime,
}

impl Drop for Fx {
    fn drop(&mut self) {
        self.svc.shutdown();
    }
}

impl Fx {
    /// Fake docker with the fixture (optionally edited by `edit`), service
    /// started; repos are not set yet.
    fn new(edit: impl FnOnce(&mut Value)) -> Fx {
        Fx::start(edit, "")
    }

    /// Like [`Fx::new`], with `replay` as the output of the `--since` replay.
    fn start(edit: impl FnOnce(&mut Value), replay: &str) -> Fx {
        Fx::build(edit, replay, |_| {})
    }

    /// Like [`Fx::new`], with `relist_debounce` set to `debounce`.
    fn with_debounce(debounce: Duration) -> Fx {
        Fx::build(|_| {}, "", |c| c.relist_debounce = debounce)
    }

    fn build(
        edit: impl FnOnce(&mut Value),
        replay: &str,
        tune: impl FnOnce(&mut DockerConfig),
    ) -> Fx {
        let d = tempfile::tempdir().unwrap();
        let root_dir = tempfile::tempdir().unwrap();
        let root = root_dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("local_docker")).unwrap();
        fake_docker(d.path());
        std::fs::write(d.path().join("replay.log"), replay).unwrap();
        std::fs::write(
            d.path().join("config.json"),
            r#"{"currentContext":"default"}"#,
        )
        .unwrap();
        let fx_root = root.clone();
        write_inspect(d.path(), &root, edit);
        let rt = runtime();
        let sink = Arc::new(RecordingSink::new());
        let svc = {
            let _g = rt.enter();
            let mut cfg = config(d.path());
            tune(&mut cfg);
            Containers::new(cfg, env_with_path(d.path()), sink.clone())
        };
        Fx {
            svc,
            sink,
            d,
            root: fx_root,
            _root_dir: root_dir,
            rt,
        }
    }

    fn dir(&self) -> &Path {
        self.d.path()
    }

    fn set_repo(&self) {
        let _g = self.rt.enter();
        self.svc.set_repos(vec![(REPO, self.root.clone())]);
    }

    /// Writes `compose.yaml` and the fake `config` output (`config.json`)
    /// of a project `name` in `rel` under the repo root.
    fn compose_project(&self, rel: &str, name: &str, services: &[&str]) {
        let dir = self.root.join(rel);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("compose.yaml"), "services: {}\n").unwrap();
        let services: serde_json::Map<String, Value> = services
            .iter()
            .map(|s| (s.to_string(), serde_json::json!({})))
            .collect();
        let json = serde_json::json!({ "name": name, "services": services });
        std::fs::write(dir.join("config.json"), json.to_string()).unwrap();
    }

    fn enable_discovery(&self) {
        let _g = self.rt.enter();
        self.svc.set_discovery(true);
    }

    fn config_calls(&self) -> usize {
        std::fs::read_to_string(self.dir().join("config_calls.txt"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    fn rewrite_inspect(&self, edit: impl FnOnce(&mut Value)) {
        write_inspect(self.dir(), &self.root, edit);
    }

    /// Appends event lines in one write.
    fn push_events(&self, events: &[(&str, &str)]) {
        use std::io::Write;
        let mut text = String::new();
        for (action, id) in events {
            text.push_str(&event_line(action, &full_id(id)));
            text.push('\n');
        }
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(self.dir().join("events.log"))
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir().join("calls.txt"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn count_calls(&self, pred: impl Fn(&str) -> bool) -> usize {
        self.calls().iter().filter(|c| pred(c)).count()
    }

    fn lists(&self) -> Vec<ContainerList> {
        self.sink
            .events()
            .into_iter()
            .filter_map(|e| match e {
                CoreEvent::ContainersChanged(l) => Some(l),
                _ => None,
            })
            .collect()
    }

    /// Waits for a `ContainersChanged` at index >= `start` whose list matches `pred`.
    fn wait_list(&self, start: usize, pred: impl Fn(&ContainerList) -> bool) -> ContainerList {
        match self.sink.wait_for_after(
            start,
            |e| matches!(e, CoreEvent::ContainersChanged(l) if pred(l)),
            WAIT,
        ) {
            CoreEvent::ContainersChanged(l) => l,
            _ => unreachable!(),
        }
    }

    fn state_of(list: &ContainerList, prefix: &str) -> ContainerState {
        list.groups
            .iter()
            .flat_map(|g| &g.containers)
            .find(|c| c.id.starts_with(prefix))
            .unwrap_or_else(|| panic!("no container {prefix} in {list:?}"))
            .state
    }
}

fn config(d: &Path) -> DockerConfig {
    DockerConfig {
        relist_debounce: Duration::from_millis(100),
        retry: Duration::from_millis(50),
        context_poll: Duration::from_millis(50),
        context_file: Some(d.join("config.json")),
    }
}

fn full_id(prefix: &str) -> String {
    prefix.repeat(64 / prefix.len())
}

fn event_line(action: &str, id: &str) -> String {
    format!(
        r#"{{"Type":"container","Action":"{action}","Actor":{{"ID":"{id}","Attributes":{{"com.docker.compose.project":"shop-api"}}}},"time":1}}"#
    )
}

fn write_inspect(d: &Path, root: &Path, edit: impl FnOnce(&mut Value)) {
    let text = FIXTURE.replace("__ROOT__", root.to_str().unwrap());
    let mut v: Value = serde_json::from_str(&text).unwrap();
    edit(&mut v);
    // Write then rename: the service never reads a half-written file.
    let tmp = d.join("inspect.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&v).unwrap()).unwrap();
    std::fs::rename(tmp, d.join("inspect.json")).unwrap();
}

/// Sets status and exit code of the container whose id starts with `prefix`.
fn set_state(v: &mut Value, prefix: &str, status: &str, code: i64) {
    let c = v
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["Id"].as_str().unwrap().starts_with(prefix))
        .unwrap();
    c["State"]["Status"] = status.into();
    c["State"]["Running"] = (status == "running").into();
    c["State"]["ExitCode"] = code.into();
    if status != "running" {
        c["State"].as_object_mut().unwrap().remove("Health");
    }
}

/// Stops every container of the fixture.
fn all_exited(v: &mut Value) {
    for prefix in ["a1a1", "c3c3", "d4d4"] {
        set_state(v, prefix, "exited", 0);
    }
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The not-created group named `project`, if the list has one.
fn not_created<'a>(list: &'a ContainerList, project: &str) -> Option<&'a ComposeGroup> {
    list.groups
        .iter()
        .find(|g| g.not_created && g.project == project)
}

fn any_not_created(list: &ContainerList) -> bool {
    list.groups.iter().any(|g| g.not_created)
}

fn is_follow(call: &str) -> bool {
    call.starts_with("events") && !call.contains("--until")
}

#[test]
fn emits_initial_list() {
    let fx = Fx::new(|_| {});
    fx.set_repo();
    let list = fx.wait_list(0, |l| !l.groups.is_empty());
    let projects: Vec<&str> = list.groups.iter().map(|g| g.project.as_str()).collect();
    assert_eq!(projects, ["jobs", "shop-api"]);
    assert!(list.groups.iter().all(|g| g.repo_id == REPO));
    assert_eq!(fx.lists().len(), 1, "{:?}", fx.lists());
    assert_eq!(fx.svc.list(), list);
    assert!(fx.svc.running(REPO));
    let replay = &fx.calls()[0];
    assert!(replay.starts_with("events --since 24h --until"), "{replay}");
    // The live stream starts where the replay ended: no event falls between.
    let until = replay.split(' ').nth(4).unwrap();
    let follow = fx.calls().into_iter().find(|c| is_follow(c)).unwrap();
    assert!(
        follow.starts_with(&format!("events --since {until} --filter")),
        "{follow} vs {replay}"
    );
}

#[test]
fn event_triggers_debounced_relist() {
    let fx = Fx::new(|_| {});
    fx.set_repo();
    let first = fx.wait_list(0, |l| !l.groups.is_empty());
    let inspects = || fx.count_calls(|c| c.starts_with("inspect"));
    assert_eq!(inspects(), 1);
    fx.rewrite_inspect(|v| set_state(v, API, "exited", 0));
    fx.push_events(&[("stop", API), ("die", API), ("destroy", MIGRATE)]);
    let next = fx.wait_list(0, |l| l.rev > first.rev);
    assert_eq!(Fx::state_of(&next, API), ContainerState::Stopped);
    // Three debounce periods of quiet: no further re-list.
    thread::sleep(Duration::from_millis(300));
    assert_eq!(inspects(), 2, "{:?}", fx.calls());
}

#[test]
fn stop_event_then_die_137_is_stopped() {
    let fx = Fx::new(|_| {});
    fx.set_repo();
    let first = fx.wait_list(0, |l| !l.groups.is_empty());
    assert_eq!(Fx::state_of(&first, MIGRATE), ContainerState::Error);
    fx.rewrite_inspect(|v| set_state(v, API, "exited", 137));
    // `migrate` already exited 1; a kill seen for it turns it into a stop too.
    fx.push_events(&[("kill", API), ("die", API), ("kill", MIGRATE)]);
    let next = fx.wait_list(0, |l| l.rev > first.rev);
    assert_eq!(Fx::state_of(&next, API), ContainerState::Stopped);
    assert_eq!(Fx::state_of(&next, MIGRATE), ContainerState::Stopped);
}

#[test]
fn replayed_stop_survives_restart() {
    // `migrate` exited 1 (an error without the replay); the 24 h replay saw it stopped.
    let replay = format!("{}\n", event_line("stop", &full_id(MIGRATE)));
    let fx = Fx::start(|_| {}, &replay);
    fx.set_repo();
    let list = fx.wait_list(0, |l| !l.groups.is_empty());
    assert_eq!(Fx::state_of(&list, MIGRATE), ContainerState::Stopped);
}

#[test]
fn daemon_down_clears_and_recovers() {
    let fx = Fx::new(|_| {});
    fx.set_repo();
    fx.wait_list(0, |l| !l.groups.is_empty());
    let start = fx.sink.len();
    std::fs::write(fx.dir().join("down"), "").unwrap();
    fx.wait_list(start, |l| l.groups.is_empty());
    assert!(!fx.svc.running(REPO));
    assert!(fx.svc.list().groups.is_empty());
    let start = fx.sink.len();
    std::fs::remove_file(fx.dir().join("down")).unwrap();
    fx.wait_list(start, |l| !l.groups.is_empty());
    assert!(fx.svc.running(REPO));
}

#[test]
fn running_flag_callback() {
    let fx = Fx::new(all_exited);
    let seen: Arc<Mutex<Vec<(RepoId, ContainerChange)>>> = Arc::default();
    let s = seen.clone();
    fx.svc
        .on_changed(Box::new(move |r, c| s.lock().unwrap().push((r, c))));
    fx.set_repo();
    let first = fx.wait_list(0, |l| !l.groups.is_empty());
    assert!(!fx.svc.running(REPO));
    assert!(seen.lock().unwrap().is_empty());

    fx.rewrite_inspect(|v| {
        all_exited(v);
        set_state(v, API, "running", 0);
    });
    fx.push_events(&[("start", API)]);
    fx.wait_list(0, |l| l.rev > first.rev);
    wait_until("both callbacks", || seen.lock().unwrap().len() >= 2);
    let got = seen.lock().unwrap().clone();
    assert!(got.contains(&(REPO, ContainerChange::Running)), "{got:?}");
    assert!(got.contains(&(REPO, ContainerChange::Started)), "{got:?}");
    assert_eq!(fx.svc.running_labels(REPO), ["api (shop-api)"]);
}

#[test]
fn stop_running_runs_compose_stop() {
    let fx = Fx::new(|_| {});
    fx.set_repo();
    fx.wait_list(0, |l| !l.groups.is_empty());
    fx.svc.stop_running(REPO);
    wait_until("compose stop", || {
        fx.calls().iter().any(|c| c == "compose -p shop-api stop")
    });
    wait_until("compose stop jobs", || {
        fx.calls().iter().any(|c| c == "compose -p jobs stop")
    });
}

#[test]
fn stop_running_emits_command_events() {
    let fx = Fx::new(|_| {});
    fx.set_repo();
    fx.wait_list(0, |l| !l.groups.is_empty());
    fx.svc.stop_running(REPO);
    let finished = |project: &str| {
        fx.sink.events().iter().any(|e| {
            matches!(e, CoreEvent::Command(c)
                if c.repo_id == REPO
                    && c.program == "docker"
                    && c.args == ["compose", "-p", project, "stop"]
                    && c.phase == CommandPhase::Finished { ok: true })
        })
    };
    wait_until("shop-api stop reported", || finished("shop-api"));
    wait_until("jobs stop reported", || finished("jobs"));
}

#[test]
fn no_docker_is_inert() {
    let empty = tempfile::tempdir().unwrap();
    let rt = runtime();
    let sink = Arc::new(RecordingSink::new());
    let _g = rt.enter();
    let svc = Containers::new(
        config(empty.path()),
        env_with_path(empty.path()),
        sink.clone(),
    );
    assert!(svc.cli().is_none());
    svc.set_repos(vec![(REPO, empty.path().to_path_buf())]);
    thread::sleep(Duration::from_millis(100));
    assert!(svc.list().groups.is_empty());
    assert!(!svc.running(REPO));
    assert!(sink.events().is_empty());
    svc.shutdown();
}

#[test]
fn context_change_restarts_events() {
    let fx = Fx::new(|_| {});
    fx.set_repo();
    fx.wait_list(0, |l| !l.groups.is_empty());
    assert_eq!(fx.count_calls(is_follow), 1);
    std::fs::write(
        fx.dir().join("config.json"),
        r#"{"currentContext":"colima"}"#,
    )
    .unwrap();
    wait_until("second events process", || fx.count_calls(is_follow) == 2);
}

#[test]
fn discovered_group_appears_after_list() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["db", "api"]);
    fx.set_repo();
    fx.enable_discovery();
    let list = fx.wait_list(0, |l| not_created(l, "tools").is_some());
    let g = not_created(&list, "tools").unwrap();
    assert_eq!(g.repo_id, REPO);
    assert_eq!(g.declared_services, ["api", "db"]);
    assert_eq!(g.working_dir, fx.root.join("tools"));
    assert_eq!(g.config_error, None);
    // The real groups are still there.
    assert!(list
        .groups
        .iter()
        .any(|g| g.project == "shop-api" && !g.not_created));
}

#[test]
fn real_group_hides_discovered() {
    let fx = Fx::new(|_| {});
    fx.compose_project("other", "shop-api", &["api"]);
    fx.compose_project("tools", "tools", &["api"]);
    fx.set_repo();
    fx.enable_discovery();
    let list = fx.wait_list(0, |l| not_created(l, "tools").is_some());
    let shop: Vec<&ComposeGroup> = list
        .groups
        .iter()
        .filter(|g| g.project == "shop-api")
        .collect();
    assert_eq!(shop.len(), 1, "{list:?}");
    assert!(!shop[0].not_created);
}

#[test]
fn discovered_hidden_while_daemon_down() {
    let fx = Fx::new(|_| {});
    std::fs::write(fx.dir().join("down"), "").unwrap();
    fx.compose_project("tools", "tools", &["api"]);
    fx.set_repo();
    fx.enable_discovery();
    wait_until("config run", || fx.config_calls() == 1);
    thread::sleep(Duration::from_millis(300));
    assert!(!fx.lists().iter().any(any_not_created), "{:?}", fx.lists());
    assert!(!any_not_created(&fx.svc.list()));
    std::fs::remove_file(fx.dir().join("down")).unwrap();
    let list = fx.wait_list(0, |l| !l.groups.is_empty());
    assert!(not_created(&list, "tools").is_some(), "{list:?}");
    // Down again: the not-created group goes with the real ones.
    let start = fx.sink.len();
    std::fs::write(fx.dir().join("down"), "").unwrap();
    fx.wait_list(start, |l| l.groups.is_empty());
}

#[test]
fn disable_drops_discovered() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    fx.set_repo();
    fx.enable_discovery();
    fx.wait_list(0, |l| not_created(l, "tools").is_some());
    let start = fx.sink.len();
    fx.svc.set_discovery(false);
    let list = fx.wait_list(start, |l| !any_not_created(l));
    assert!(list.groups.iter().any(|g| g.project == "shop-api"));
}

#[test]
fn late_config_after_disable_is_dropped() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    std::fs::write(fx.root.join("tools/slow"), "").unwrap();
    fx.set_repo();
    fx.wait_list(0, |l| !l.groups.is_empty());
    fx.enable_discovery();
    wait_until("config started", || fx.config_calls() == 1);
    fx.svc.set_discovery(false);
    thread::sleep(Duration::from_millis(500));
    assert!(!fx.lists().iter().any(any_not_created), "{:?}", fx.lists());
    assert!(!any_not_created(&fx.svc.list()));
}

#[test]
fn removed_compose_file_drops_group() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    fx.set_repo();
    fx.enable_discovery();
    fx.wait_list(0, |l| not_created(l, "tools").is_some());
    let start = fx.sink.len();
    std::fs::remove_file(fx.root.join("tools/compose.yaml")).unwrap();
    fx.svc.rediscover(REPO);
    fx.wait_list(start, |l| !any_not_created(l));
}

#[test]
fn config_cached_until_files_change() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    fx.set_repo();
    fx.enable_discovery();
    fx.wait_list(0, |l| not_created(l, "tools").is_some());
    assert_eq!(fx.config_calls(), 1);
    fx.svc.rediscover(REPO);
    fx.svc.rediscover(REPO);
    // Debounce (100 ms) plus the walk: no new `config` run.
    thread::sleep(Duration::from_millis(400));
    assert_eq!(fx.config_calls(), 1);
    let f = std::fs::File::options()
        .write(true)
        .open(fx.root.join("tools/compose.yaml"))
        .unwrap();
    f.set_modified(std::time::SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    fx.svc.rediscover(REPO);
    wait_until("second config run", || fx.config_calls() == 2);
}

#[test]
fn config_error_shows_group() {
    let fx = Fx::new(|_| {});
    fx.compose_project("broken", "ignored", &["api"]);
    std::fs::write(fx.root.join("broken/fail"), "").unwrap();
    fx.set_repo();
    fx.enable_discovery();
    let list = fx.wait_list(0, |l| not_created(l, "broken").is_some());
    let g = not_created(&list, "broken").unwrap();
    assert_eq!(g.config_error.as_deref(), Some("yaml: bad"));
    assert!(g.declared_services.is_empty());
}

#[test]
fn set_repos_discovers_new_and_drops_removed() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    // Enabled before the repo is known: adding it discovers it.
    fx.enable_discovery();
    fx.set_repo();
    fx.wait_list(0, |l| not_created(l, "tools").is_some());
    let start = fx.sink.len();
    let _g = fx.rt.enter();
    fx.svc.set_repos(vec![]);
    let list = fx.wait_list(start, |l| l.groups.is_empty());
    assert!(list.groups.is_empty());
}

#[test]
fn discovery_without_docker_is_inert() {
    let empty = tempfile::tempdir().unwrap();
    let rt = runtime();
    let sink = Arc::new(RecordingSink::new());
    let _g = rt.enter();
    let svc = Containers::new(
        config(empty.path()),
        env_with_path(empty.path()),
        sink.clone(),
    );
    std::fs::write(empty.path().join("compose.yaml"), "services: {}\n").unwrap();
    svc.set_repos(vec![(REPO, empty.path().canonicalize().unwrap())]);
    svc.set_discovery(true);
    svc.rediscover(REPO);
    thread::sleep(Duration::from_millis(100));
    assert!(svc.list().groups.is_empty());
    assert!(sink.events().is_empty());
    svc.shutdown();
}

#[test]
fn late_config_from_older_generation_is_dropped() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    std::fs::write(fx.root.join("tools/slow"), "").unwrap();
    fx.set_repo();
    fx.wait_list(0, |l| !l.groups.is_empty());
    fx.enable_discovery();
    wait_until("config started", || fx.config_calls() == 1);
    fx.svc.set_discovery(false);
    // The new generation finds no project; the slow run of the old one
    // must not bring `tools` back.
    std::fs::remove_file(fx.root.join("tools/compose.yaml")).unwrap();
    fx.svc.set_discovery(true);
    thread::sleep(Duration::from_millis(500));
    assert!(!fx.lists().iter().any(any_not_created), "{:?}", fx.lists());
    assert!(!any_not_created(&fx.svc.list()));
}

fn services_of(list: &ContainerList, project: &str) -> Option<Vec<String>> {
    not_created(list, project).map(|g| g.declared_services.clone())
}

#[test]
fn gone_folder_prunes_without_walk() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    fx.set_repo();
    fx.enable_discovery();
    fx.wait_list(0, |l| not_created(l, "tools").is_some());
    let walks = fx.svc.discovery_walks();
    // A walk would find `late` and run `config` for it.
    fx.compose_project("late", "late", &["api"]);
    std::fs::remove_dir_all(fx.root.join("tools")).unwrap();
    let start = fx.sink.len();
    fx.svc.prune_discovered(REPO);
    let list = fx.wait_list(start, |l| not_created(l, "tools").is_none());
    assert!(list.groups.iter().any(|g| g.project == "shop-api"));
    thread::sleep(Duration::from_millis(300));
    assert_eq!(fx.svc.discovery_walks(), walks);
    assert_eq!(fx.config_calls(), 1);
    assert!(not_created(&fx.svc.list(), "late").is_none());
}

#[test]
fn rediscover_during_run_reruns_once() {
    let fx = Fx::new(|_| {});
    fx.compose_project("tools", "tools", &["api"]);
    std::fs::write(fx.root.join("tools/slow"), "").unwrap();
    fx.set_repo();
    fx.wait_list(0, |l| !l.groups.is_empty());
    fx.enable_discovery();
    wait_until("config started", || fx.config_calls() == 1);
    assert_eq!(fx.svc.discovery_walks(), 1);
    // The running `config` already read its output; the rerun sees the change.
    fx.compose_project("tools", "tools", &["api", "db"]);
    let f = std::fs::File::options()
        .write(true)
        .open(fx.root.join("tools/compose.yaml"))
        .unwrap();
    f.set_modified(std::time::SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    fx.svc.rediscover(REPO);
    fx.svc.rediscover(REPO);
    fx.svc.rediscover(REPO);
    // The in-flight run is not aborted: its result shows first.
    fx.wait_list(0, |l| services_of(l, "tools") == Some(vec!["api".into()]));
    fx.wait_list(0, |l| {
        services_of(l, "tools") == Some(vec!["api".into(), "db".into()])
    });
    thread::sleep(Duration::from_millis(500));
    assert_eq!(fx.svc.discovery_walks(), 2);
    assert_eq!(fx.config_calls(), 2);
}

#[test]
fn rediscover_during_delay_restarts_it() {
    // Well above the calls' 20ms spacing: CI runners stretch sleeps past 100ms.
    let fx = Fx::with_debounce(Duration::from_secs(1));
    fx.compose_project("tools", "tools", &["api"]);
    fx.set_repo();
    fx.enable_discovery();
    fx.wait_list(0, |l| not_created(l, "tools").is_some());
    let walks = fx.svc.discovery_walks();
    let mut max_gap = Duration::ZERO;
    let mut last = Instant::now();
    for _ in 0..5 {
        fx.svc.rediscover(REPO);
        max_gap = max_gap.max(last.elapsed());
        last = Instant::now();
        thread::sleep(Duration::from_millis(20));
    }
    wait_until("one walk", || fx.svc.discovery_walks() > walks);
    thread::sleep(Duration::from_millis(300));
    let extra = fx.svc.discovery_walks() - walks;
    assert_eq!(
        extra, 1,
        "walks after rediscover: {extra} (expected 1), max gap between calls: {max_gap:?}"
    );
}
