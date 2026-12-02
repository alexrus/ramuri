//! Commit message generator: prompt collection on real repos, and the CLI
//! job (stdin, flags, events, timeout, cancel, one per repo) with fake CLIs.

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ramuri_core::generator::detect::detect;
use ramuri_core::generator::prompt::collect_prompt;
use ramuri_core::generator::run::{start, Cli, GenRegistry};
use ramuri_core::runtime::{GenFailKind, GenPhase, JobId};
use ramuri_core::{CommitGenerator, CoreEvent, ProcEnv, RepoId};
use support::fake_cli::{fake_cli, fake_cli_streaming, recorded_args, recorded_stdin};
use support::sink::RecordingSink;
use support::{with_ctx, TestRepo};

const WAIT: Duration = Duration::from_secs(10);
const LONG: Duration = Duration::from_secs(60);
const GRACE: Duration = Duration::from_millis(500);
const REPO: RepoId = RepoId(1);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// `PATH` = the fake CLIs' dir, then the system dirs (no real claude / codex).
fn env_with(dir: &Path) -> ProcEnv {
    ProcEnv {
        path: format!("{}:/usr/bin:/bin", dir.display()).into(),
        shell: PathBuf::from("/bin/sh"),
        git: PathBuf::from("/usr/bin/git"),
    }
}

/// One generator test: a temp dir for the fake CLIs (stands in for the repo).
struct Gen {
    rt: tokio::runtime::Runtime,
    reg: Arc<GenRegistry>,
    sink: Arc<RecordingSink>,
    dir: tempfile::TempDir,
}

impl Gen {
    fn new() -> Gen {
        Gen {
            rt: runtime(),
            reg: Arc::new(GenRegistry::default()),
            sink: Arc::new(RecordingSink::new()),
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn dir(&self) -> &Path {
        self.dir.path()
    }

    fn cli(&self, kind: CommitGenerator, model: &str, script: &str) -> Cli {
        let name = match kind {
            CommitGenerator::Codex => "codex",
            _ => "claude",
        };
        self.cli_named(name, kind, model, script)
    }

    /// A fake CLI under its own file name (never rewrite a script `sh` runs).
    fn cli_named(&self, name: &str, kind: CommitGenerator, model: &str, script: &str) -> Cli {
        Cli {
            kind,
            path: fake_cli(self.dir(), name, script),
            model: model.to_owned(),
        }
    }

    fn start(&self, cli: Cli, prompt: &str, timeout: Duration) -> JobId {
        let _rt = self.rt.enter();
        let env = env_with(self.dir());
        start(
            &self.reg,
            self.sink.clone(),
            &env,
            REPO,
            cli,
            prompt.to_owned(),
            timeout,
            GRACE,
        )
    }

    /// Phases of `job`, oldest first.
    fn phases(&self, job: JobId) -> Vec<GenPhase> {
        self.sink
            .events()
            .into_iter()
            .filter_map(|e| match e {
                CoreEvent::GeneratorJob(g) if g.job_id == job => {
                    assert_eq!(g.repo_id, REPO);
                    Some(g.phase)
                }
                _ => None,
            })
            .collect()
    }

    /// Waits for the job's final phase (`Finished` / `Failed`).
    fn end(&self, job: JobId) -> GenPhase {
        let e = self.sink.wait_for(
            |e| {
                matches!(e, CoreEvent::GeneratorJob(g)
                    if g.job_id == job && !matches!(g.phase, GenPhase::Started))
            },
            WAIT,
        );
        match e {
            CoreEvent::GeneratorJob(g) => g.phase,
            _ => unreachable!(),
        }
    }
}

fn failed_kind(phase: &GenPhase) -> Option<GenFailKind> {
    match phase {
        GenPhase::Failed { kind, .. } => Some(*kind),
        _ => None,
    }
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn read_pid(path: &Path) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Ok(s) = std::fs::read_to_string(path) {
            if s.ends_with('\n') {
                return s.trim().to_owned();
            }
        }
        assert!(Instant::now() < deadline, "no pid in {}", path.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_gone(pid: &str) {
    let deadline = Instant::now() + WAIT;
    while alive(pid) {
        assert!(Instant::now() < deadline, "process {pid} still alive");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn amend_uses_head_parent_diff() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.commit("chore: add a");
    repo.write("b.txt", "two\n");
    repo.commit("feat: add b");
    repo.write("c.txt", "three\n");
    repo.git(&["add", "c.txt"]);

    let prompt = with_ctx(&repo, |ctx| collect_prompt(ctx, true)).unwrap();
    assert!(prompt.contains("feat: add b\nchore: add a"), "{prompt}");
    assert!(prompt.contains("diff --git a/b.txt b/b.txt"), "{prompt}");
    assert!(prompt.contains("+two"), "{prompt}");
    // Amend commits HEAD's change plus what is staged now.
    assert!(prompt.contains("+three"), "{prompt}");
    assert!(!prompt.contains("a/a.txt"), "{prompt}");

    let plain = with_ctx(&repo, |ctx| collect_prompt(ctx, false)).unwrap();
    assert!(plain.contains("+three"), "{plain}");
    assert!(!plain.contains("+two"), "{plain}");
}

#[test]
fn amend_root_uses_empty_tree() {
    let repo = TestRepo::new();
    repo.write("r.txt", "root\n");
    repo.commit("init");

    let prompt = with_ctx(&repo, |ctx| collect_prompt(ctx, true)).unwrap();
    assert!(prompt.contains("diff --git a/r.txt b/r.txt"), "{prompt}");
    assert!(prompt.contains("+root"), "{prompt}");
}

#[test]
fn unborn_branch_prompt_has_staged_files() {
    let repo = TestRepo::new();
    repo.write("n.txt", "new\n");
    repo.git(&["add", "n.txt"]);

    let prompt = with_ctx(&repo, |ctx| collect_prompt(ctx, false)).unwrap();
    assert!(prompt.contains("+new"), "{prompt}");
}

#[test]
fn claude_gets_stdin_and_flags() {
    let g = Gen::new();
    let cli = g.cli(CommitGenerator::Claude, "", "echo 'feat: ok'");
    let job = g.start(cli, "the prompt\nline 2\n", LONG);
    assert!(matches!(g.end(job), GenPhase::Finished { .. }));

    assert_eq!(recorded_stdin(g.dir()), "the prompt\nline 2\n");
    let args = recorded_args(g.dir());
    assert_eq!(args[0], "-p", "{args:?}");
    assert!(!args.iter().any(|a| a == "--model"), "{args:?}");
    let tools = args.iter().position(|a| a == "--tools").expect("--tools");
    assert_eq!(
        args.get(tools + 1).map(String::as_str),
        Some(""),
        "{args:?}"
    );
}

#[test]
fn codex_read_only_sandbox_args() {
    let g = Gen::new();
    let script = r#"out=""; prev=""
for a in "$@"; do [ "$prev" = "-o" ] && out="$a"; prev="$a"; done
printf 'feat: from file\n' > "$out"
echo 'stdout noise'"#;
    let cli = g.cli(CommitGenerator::Codex, "o4", script);
    let job = g.start(cli, "p", LONG);
    assert_eq!(
        g.end(job),
        GenPhase::Finished {
            message: "feat: from file".into()
        }
    );

    let args = recorded_args(g.dir());
    assert_eq!(args[0], "exec", "{args:?}");
    let sandbox = args
        .iter()
        .position(|a| a == "--sandbox")
        .expect("--sandbox");
    assert_eq!(args[sandbox + 1], "read-only", "{args:?}");
    assert_eq!(args.last().map(String::as_str), Some("-"), "{args:?}");
    let o = args.iter().position(|a| a == "-o").expect("-o");
    assert!(
        !Path::new(&args[o + 1]).exists(),
        "output file left behind: {}",
        args[o + 1]
    );
}

/// The working dir a fake CLI recorded with `pwd -P > "$d/cwd.txt"`.
fn recorded_cwd(dir: &Path) -> PathBuf {
    let raw = std::fs::read_to_string(dir.join("cwd.txt")).expect("read cwd.txt");
    PathBuf::from(raw.trim())
}

/// The CLI must not start inside the repo: repo-level agent settings,
/// hooks and instructions would load from there.
fn assert_outside_repo(g: &Gen) {
    let repo = g.dir().canonicalize().unwrap();
    let cwd = recorded_cwd(g.dir());
    assert!(
        !cwd.starts_with(&repo) && !repo.starts_with(&cwd),
        "CLI ran in {cwd:?}, repo is {repo:?}"
    );
}

#[test]
fn claude_runs_outside_the_repo() {
    let g = Gen::new();
    let cli = g.cli(
        CommitGenerator::Claude,
        "",
        r#"pwd -P > "$d/cwd.txt"; echo 'feat: ok'"#,
    );
    let job = g.start(cli, "p", LONG);
    assert!(matches!(g.end(job), GenPhase::Finished { .. }));
    assert_outside_repo(&g);
}

#[test]
fn codex_runs_outside_the_repo() {
    let g = Gen::new();
    let script = r#"pwd -P > "$d/cwd.txt"; out=""; prev=""
for a in "$@"; do [ "$prev" = "-o" ] && out="$a"; prev="$a"; done
printf 'feat: ok\n' > "$out""#;
    let cli = g.cli(CommitGenerator::Codex, "", script);
    let job = g.start(cli, "p", LONG);
    assert!(matches!(g.end(job), GenPhase::Finished { .. }));
    assert_outside_repo(&g);
}

#[test]
fn claude_only_loads_user_settings() {
    let g = Gen::new();
    let cli = g.cli(CommitGenerator::Claude, "", "echo 'feat: ok'");
    let job = g.start(cli, "p", LONG);
    assert!(matches!(g.end(job), GenPhase::Finished { .. }));
    let args = recorded_args(g.dir());
    let at = args
        .iter()
        .position(|a| a == "--setting-sources")
        .expect("--setting-sources");
    assert_eq!(
        args.get(at + 1).map(String::as_str),
        Some("user"),
        "{args:?}"
    );
}

#[test]
fn started_then_finished_with_message() {
    let g = Gen::new();
    let cli = g.cli(CommitGenerator::Claude, "", "echo 'feat: add x'");
    let job = g.start(cli, "p", LONG);
    g.end(job);
    assert_eq!(
        g.phases(job),
        vec![
            GenPhase::Started,
            GenPhase::Finished {
                message: "feat: add x".into()
            }
        ]
    );
}

#[test]
fn nonzero_exit_failed_with_stderr() {
    let g = Gen::new();
    let cli = g.cli(
        CommitGenerator::Claude,
        "",
        "echo 'feat: x'; echo boom >&2; exit 3",
    );
    let job = g.start(cli, "p", LONG);
    match g.end(job) {
        GenPhase::Failed { kind, stderr } => {
            assert_eq!(kind, GenFailKind::Exit);
            assert!(stderr.contains("boom"), "{stderr}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(g.phases(job).len(), 2);
}

#[test]
fn empty_output_failed_empty() {
    let g = Gen::new();
    let cli = g.cli(CommitGenerator::Claude, "", "printf '  \\n\\n'");
    let job = g.start(cli, "p", LONG);
    assert_eq!(failed_kind(&g.end(job)), Some(GenFailKind::Empty));
}

#[test]
fn timeout_kills() {
    let g = Gen::new();
    let cli = g.cli(CommitGenerator::Claude, "", "sleep 30");
    let t0 = Instant::now();
    let job = g.start(cli, "p", Duration::from_millis(300));
    assert_eq!(failed_kind(&g.end(job)), Some(GenFailKind::Timeout));
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
}

#[test]
fn cancel_kills_process_group() {
    let g = Gen::new();
    let script = r#"sleep 30 &
echo $! > "$d/bg.pid"
echo $$ > "$d/sh.pid"
sleep 30"#;
    let cli = g.cli(CommitGenerator::Claude, "", script);
    let job = g.start(cli, "p", LONG);
    let bg = read_pid(&g.dir().join("bg.pid"));
    let sh = read_pid(&g.dir().join("sh.pid"));
    assert!(alive(&bg) && alive(&sh));

    g.reg.cancel(job);
    assert_eq!(failed_kind(&g.end(job)), Some(GenFailKind::Cancelled));
    wait_gone(&sh);
    wait_gone(&bg);
    // Unknown id: no-op.
    g.reg.cancel(JobId(u64::MAX));
}

#[test]
fn second_generation_same_repo_rejected() {
    let g = Gen::new();
    let first = g.start(g.cli(CommitGenerator::Claude, "", "sleep 30"), "p", LONG);
    let cli = g.cli_named("claude-2", CommitGenerator::Claude, "", "echo 'feat: y'");
    let second = g.start(cli, "p", LONG);
    assert_ne!(first, second);
    assert_eq!(
        g.phases(second),
        vec![GenPhase::Failed {
            kind: GenFailKind::AlreadyRunning,
            stderr: String::new()
        }]
    );
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(g.phases(first), vec![GenPhase::Started]);

    g.reg.cancel(first);
    assert_eq!(failed_kind(&g.end(first)), Some(GenFailKind::Cancelled));
    // The slot is free again once the first job ended.
    let cli = g.cli_named("claude-3", CommitGenerator::Claude, "", "echo 'feat: z'");
    let third = g.start(cli, "p", LONG);
    assert!(matches!(g.end(third), GenPhase::Finished { .. }));
}

#[test]
fn large_prompt_and_output_no_deadlock() {
    let g = Gen::new();
    // Well above a 64 KB pipe buffer on both sides.
    let prompt: String = (0..40_000).map(|i| format!("line {i:05}\n")).collect();
    assert!(prompt.len() > 4 * 64 * 1024);
    // Streams stdin straight to stdout (no replay file): if stdin were
    // written inline before stdout drains, `cat` would block on a full
    // stdout and the write on a full stdin. Then floods stderr too.
    let script = "cat; head -c 200000 /dev/zero | tr '\\0' e >&2";
    let cli = Cli {
        kind: CommitGenerator::Claude,
        path: fake_cli_streaming(g.dir(), "claude", script),
        model: String::new(),
    };
    let job = g.start(cli, &prompt, LONG);
    assert_eq!(
        g.end(job),
        GenPhase::Finished {
            message: prompt.trim().to_owned()
        }
    );
}

#[test]
fn shutdown_kills_running_generations() {
    let g = Gen::new();
    let script = r#"sleep 30 &
echo $! > "$d/bg.pid"
echo $$ > "$d/sh.pid"
sleep 30"#;
    let cli = g.cli(CommitGenerator::Claude, "", script);
    g.start(cli, "p", LONG);
    let bg = read_pid(&g.dir().join("bg.pid"));
    let sh = read_pid(&g.dir().join("sh.pid"));
    assert!(alive(&bg) && alive(&sh));

    // As at app exit: nothing runs the jobs' tasks once shutdown returned.
    let Gen { rt, reg, dir, .. } = g;
    rt.block_on(reg.shutdown(GRACE + Duration::from_millis(500)));
    rt.shutdown_background();
    drop(dir);
    assert!(!alive(&sh), "CLI {sh} survived shutdown");
    assert!(!alive(&bg), "CLI child {bg} survived shutdown");
}

#[test]
fn shutdown_sigkills_a_group_member_ignoring_sigterm() {
    let g = Gen::new();
    // The background child ignores SIGTERM; the CLI itself exits on it.
    let script = r#"sh -c 'trap "" TERM; echo $$ > "$0/bg.pid"; while :; do sleep 1; done' "$d" &
echo $$ > "$d/sh.pid"
sleep 30"#;
    let cli = g.cli(CommitGenerator::Claude, "", script);
    g.start(cli, "p", LONG);
    let bg = read_pid(&g.dir().join("bg.pid"));
    let sh = read_pid(&g.dir().join("sh.pid"));

    // As at app exit: nothing runs the jobs' tasks once shutdown returned.
    let Gen { rt, reg, dir, .. } = g;
    rt.block_on(reg.shutdown(GRACE + Duration::from_millis(500)));
    rt.shutdown_background();
    drop(dir);
    assert!(!alive(&sh), "CLI {sh} survived shutdown");
    assert!(!alive(&bg), "SIGTERM-ignoring child {bg} survived shutdown");
}

#[test]
fn detect_reports_paths_or_none() {
    let dir = tempfile::tempdir().unwrap();
    let claude = fake_cli(dir.path(), "claude", "true");
    let got = detect(&env_with(dir.path()));
    assert_eq!(got.claude, Some(claude));
    assert_eq!(got.codex, None);
}

#[test]
fn stderr_tail_cuts_at_char_boundary() {
    let g = Gen::new();
    // 20 001 bytes of 3-byte chars: 4096 is not a multiple of 3, so a byte
    // cut of the tail always lands mid-char (and shows up as U+FFFD).
    let script = "echo ok; yes € | tr -d '\\n' | head -c 20001 >&2; exit 2";
    let cli = g.cli(CommitGenerator::Claude, "", script);
    let job = g.start(cli, "p", LONG);
    match g.end(job) {
        GenPhase::Failed { kind, stderr } => {
            assert_eq!(kind, GenFailKind::Exit);
            assert!(!stderr.contains('\u{FFFD}'), "split char in tail");
            assert!(!stderr.is_empty());
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn huge_stdout_fails_instead_of_growing_unbounded() {
    let g = Gen::new();
    let cli = Cli {
        kind: CommitGenerator::Claude,
        path: fake_cli_streaming(g.dir(), "claude", "head -c 3000000 /dev/zero | tr '\\0' a"),
        model: String::new(),
    };
    let job = g.start(cli, "p", LONG);
    match g.end(job) {
        GenPhase::Failed { kind, stderr } => {
            assert_eq!(kind, GenFailKind::Exit);
            assert!(stderr.contains("limit"), "{stderr}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn spawn_permission_denied_is_not_not_found() {
    use std::os::unix::fs::PermissionsExt;
    let g = Gen::new();
    let path = g.dir().join("claude");
    std::fs::write(&path, "#!/bin/sh\necho hi\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let cli = Cli {
        kind: CommitGenerator::Claude,
        path,
        model: String::new(),
    };
    let job = g.start(cli, "p", LONG);
    assert_eq!(failed_kind(&g.end(job)), Some(GenFailKind::Exit));
}

#[test]
fn spawn_missing_binary_is_not_found() {
    let g = Gen::new();
    let cli = Cli {
        kind: CommitGenerator::Claude,
        path: g.dir().join("nope"),
        model: String::new(),
    };
    let job = g.start(cli, "p", LONG);
    assert_eq!(failed_kind(&g.end(job)), Some(GenFailKind::NotFound));
}
