//! Real shells: OSC 133 shell integration for zsh, bash and fish.
//!
//! Every test runs the shell with a fake `HOME` in a temp dir and a minimal
//! base environment, so the real user's dotfiles (and `ZDOTDIR`) are never
//! read. A test returns early with a printed skip when its shell is missing.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use branchkite_core::terminals::integration::{install, launch};
use branchkite_core::terminals::{
    close_session, shell_env, PtyProcess, ShellMark, SpawnSpec, TerminalOutput, TerminalsConfig,
};

/// zsh / bash login startup can be slow on a loaded machine.
const TIMEOUT: Duration = Duration::from_secs(5);

const ZSH: &str = "/bin/zsh";
const BASH: &str = "/bin/bash";

/// `Some(path)` when the shell exists, else prints a skip line.
fn shell(name: &str, candidates: &[&str]) -> Option<PathBuf> {
    let found = candidates.iter().map(PathBuf::from).find(|p| p.is_file());
    if found.is_none() {
        println!("skipped: {name} is not installed");
    }
    found
}

fn fish() -> Option<PathBuf> {
    shell(
        "fish",
        &[
            "/opt/homebrew/bin/fish",
            "/usr/local/bin/fish",
            "/usr/bin/fish",
        ],
    )
}

/// Minimal app-like environment with a fake `HOME`; nothing of the real
/// user's shell setup (`ZDOTDIR`, `BASH_ENV`, `XDG_*`, `PROMPT_COMMAND`).
fn base_env(home: &Path) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = ["USER", "LOGNAME", "TMPDIR"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(k), v)))
        .collect();
    env.push(("HOME".into(), home.into()));
    env.push(("LANG".into(), "en_US.UTF-8".into()));
    env.push(("BASH_SILENCE_DEPRECATION_WARNING".into(), "1".into()));
    env
}

struct Session {
    proc: PtyProcess,
    output: Arc<TerminalOutput>,
    marks: Arc<Mutex<Vec<ShellMark>>>,
    reaped: bool,
}

impl Session {
    /// Starts `shell` the way the service does: `shell_env`, then `launch`.
    fn start(shell: &Path, dir: Option<&Path>, base: Vec<(OsString, OsString)>) -> Session {
        let cwd = std::env::temp_dir();
        let mut env = shell_env(base, OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin"), shell);
        let args = launch(shell, dir, &mut env);
        let (proc, reader) = PtyProcess::spawn(SpawnSpec {
            shell: shell.to_path_buf(),
            args,
            cwd,
            env,
            cols: 120,
            rows: 40,
        })
        .unwrap();
        let marks = Arc::new(Mutex::new(Vec::new()));
        let sink = marks.clone();
        let output = TerminalOutput::spawn(
            reader,
            TerminalsConfig::default(),
            Box::new(move |m| sink.lock().unwrap().extend(m)),
        );
        Session {
            proc,
            output,
            marks,
            reaped: false,
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.output.buffer().bytes).into_owned()
    }

    fn marks(&self) -> Vec<ShellMark> {
        self.marks.lock().unwrap().clone()
    }

    fn clear_marks(&self) {
        self.marks.lock().unwrap().clear();
    }

    fn send(&self, line: &str) {
        self.proc.write(format!("{line}\n").as_bytes()).unwrap();
    }

    /// Waits until `cond` holds; panics after `TIMEOUT` with the output.
    fn wait_for(&self, what: &str, cond: impl Fn(&Session) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while !cond(self) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}; marks: {:?}; output: {:?}",
                self.marks(),
                self.text()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits until the output contains `needle`.
    fn wait_text(&self, needle: &str) {
        self.wait_for(needle, |s| s.text().contains(needle));
    }

    /// The shell reads input: runs a probe whose output differs from its
    /// echoed command line (`READY''N` prints `READYN`).
    fn ready(&self, n: u32) {
        self.send(&format!("echo READY''{n}"));
        self.wait_text(&format!("READY{n}"));
    }

    /// Like `ready`, and waits for the probe's own `CommandEnd`, then
    /// forgets every mark so far.
    fn ready_marked(&self, n: u32) {
        self.ready(n);
        self.wait_for("probe CommandEnd", |s| {
            s.marks().last() == Some(&ShellMark::CommandEnd(Some(0)))
        });
        self.clear_marks();
    }

    /// Runs `line`, waits for its `CommandEnd`, returns the marks it made.
    fn run_marked(&self, line: &str) -> Vec<ShellMark> {
        self.clear_marks();
        self.send(line);
        self.wait_for("CommandEnd", |s| {
            s.marks()
                .iter()
                .any(|m| matches!(m, ShellMark::CommandEnd(_)))
        });
        // A stray mark after the end would show up here.
        thread::sleep(Duration::from_millis(100));
        self.marks()
    }

    /// `exit 0`, reaps the shell and ends the output threads.
    fn exit(mut self) {
        self.send("exit 0");
        assert_eq!(self.proc.wait().code, Some(0), "output: {:?}", self.text());
        self.reaped = true;
        self.output.join();
    }
}

impl Drop for Session {
    /// A failed test must not leave a shell behind.
    fn drop(&mut self) {
        if !self.reaped {
            close_session(self.proc.shell_pid(), None, Duration::from_millis(200));
            let _ = self.proc.wait();
            self.output.stop();
        }
    }
}

/// A temp dir with `home/` (fake `HOME`) and an installed integration under
/// `data/`; returns (tmp, home, integration dir).
fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir(&home).unwrap();
    let dir = install(&tmp.path().join("data")).expect("install");
    (tmp, home, dir)
}

fn exit_codes(shell: &Path) {
    let (_tmp, home, dir) = setup();
    let s = Session::start(shell, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert_eq!(
        s.run_marked("false"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(1))]
    );
    assert_eq!(
        s.run_marked("true"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(0))]
    );
    s.exit();
}

#[test]
fn zsh_reports_exit_code() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    exit_codes(&zsh);
}

#[test]
fn bash_reports_exit_code() {
    let Some(bash) = shell("bash", &[BASH]) else {
        return;
    };
    exit_codes(&bash);
}

#[test]
fn fish_reports_exit_code() {
    let Some(fish) = fish() else {
        return;
    };
    exit_codes(&fish);
}

/// An empty Enter runs no command, so it ends none.
#[test]
fn empty_line_makes_no_marks() {
    for (name, path) in [("zsh", ZSH), ("bash", BASH)] {
        let Some(sh) = shell(name, &[path]) else {
            continue;
        };
        let (_tmp, home, dir) = setup();
        let s = Session::start(&sh, Some(&dir), base_env(&home));
        s.ready_marked(1);
        s.send("");
        s.ready(2);
        thread::sleep(Duration::from_millis(100));
        // Only the probe's own pair.
        assert_eq!(
            s.marks(),
            vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(0))],
            "{name}"
        );
        s.exit();
    }
}

/// The status of a whole command line is the last command's, and a
/// pipeline or list starts one command only.
#[test]
fn one_start_per_command_line() {
    for (name, path) in [("zsh", ZSH), ("bash", BASH)] {
        let Some(sh) = shell(name, &[path]) else {
            continue;
        };
        let (_tmp, home, dir) = setup();
        let s = Session::start(&sh, Some(&dir), base_env(&home));
        s.ready_marked(1);
        assert_eq!(
            s.run_marked("true; echo a | cat; (exit 3)"),
            vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(3))],
            "{name}"
        );
        s.exit();
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn zsh_sources_user_files() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    for (file, tag) in [
        (".zshenv", "TAG_ZSHENV"),
        (".zprofile", "TAG_ZPROFILE"),
        (".zshrc", "TAG_ZSHRC"),
        (".zlogin", "TAG_ZLOGIN"),
    ] {
        write(&home.join(file), &format!("echo {tag}\n"));
    }
    let s = Session::start(&zsh, Some(&dir), base_env(&home));
    s.ready(1);
    let text = s.text();
    let at = |tag: &str| {
        text.find(tag)
            .unwrap_or_else(|| panic!("{tag} missing: {text:?}"))
    };
    assert!(at("TAG_ZSHENV") < at("TAG_ZPROFILE"), "{text:?}");
    assert!(at("TAG_ZPROFILE") < at("TAG_ZSHRC"), "{text:?}");
    assert!(at("TAG_ZSHRC") < at("TAG_ZLOGIN"), "{text:?}");
    // No ZDOTDIR of ours left behind when the user had none.
    s.send("echo \"ZD=[${ZDOTDIR-unset}] ORIG=[${BRANCHKITE_ORIG_ZDOTDIR-unset}]\"");
    s.wait_text("ZD=[unset] ORIG=[unset]");
    s.exit();
}

#[test]
fn zsh_respects_user_zdotdir() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    let (tmp, home, dir) = setup();
    let zd = tmp.path().join("zd");
    write(&zd.join(".zshrc"), "echo TAG_ZD_ZSHRC\n");
    // Ignored: zsh reads the user's files from their ZDOTDIR.
    write(&home.join(".zshrc"), "echo TAG_HOME_ZSHRC\n");
    let mut base = base_env(&home);
    base.push(("ZDOTDIR".into(), zd.clone().into()));
    let s = Session::start(&zsh, Some(&dir), base);
    s.ready(1);
    assert!(s.text().contains("TAG_ZD_ZSHRC"), "{:?}", s.text());
    assert!(!s.text().contains("TAG_HOME_ZSHRC"), "{:?}", s.text());
    s.send("echo \"ZD=[$ZDOTDIR]\"");
    s.wait_text(&format!("ZD=[{}]", zd.display()));
    s.exit();
}

/// A user `.zshenv` that moves `ZDOTDIR` (a common setup) is followed for
/// the remaining files.
#[test]
fn zsh_follows_zdotdir_set_in_zshenv() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    let (tmp, home, dir) = setup();
    let zd = tmp.path().join("config zsh");
    write(
        &home.join(".zshenv"),
        &format!("export ZDOTDIR='{}'\n", zd.display()),
    );
    write(&zd.join(".zshrc"), "echo TAG_MOVED_ZSHRC\n");
    let s = Session::start(&zsh, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert!(s.text().contains("TAG_MOVED_ZSHRC"), "{:?}", s.text());
    s.send("echo \"ZD=[$ZDOTDIR]\"");
    s.wait_text(&format!("ZD=[{}]", zd.display()));
    s.exit();
}

#[test]
fn zsh_history_not_in_integration_dir() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    let s = Session::start(&zsh, Some(&dir), base_env(&home));
    s.ready(1);
    s.send("echo \"HF=[$HISTFILE]\"");
    s.wait_text(&format!("HF=[{}]", home.join(".zsh_history").display()));
    s.exit();
    assert!(!dir.join("zsh/.zsh_history").exists());
}

#[test]
fn bash_sources_login_files() {
    let Some(bash) = shell("bash", &[BASH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    write(&home.join(".bash_profile"), "echo TAG_BASH_PROFILE\n");
    // Login semantics: only the first of the three is read.
    write(&home.join(".profile"), "echo TAG_PROFILE\n");
    let s = Session::start(&bash, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert!(s.text().contains("TAG_BASH_PROFILE"), "{:?}", s.text());
    assert!(!s.text().contains("TAG_PROFILE"), "{:?}", s.text());
    s.exit();
}

/// A user `PROMPT_COMMAND` keeps running and still sees the command's `$?`.
#[test]
fn bash_keeps_user_prompt_command() {
    let Some(bash) = shell("bash", &[BASH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    write(
        &home.join(".bash_profile"),
        "PROMPT_COMMAND='echo \"PC=[$?]\"'\n",
    );
    let s = Session::start(&bash, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert_eq!(
        s.run_marked("sh -c 'exit 7'"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(7))]
    );
    s.wait_text("PC=[7]");
    s.exit();
}

/// Length and full content of a file.
fn snapshot(path: &Path) -> (u64, Vec<u8>) {
    let bytes = fs::read(path).unwrap();
    (bytes.len() as u64, bytes)
}

#[test]
fn user_files_unchanged() {
    let (_tmp, home, dir) = setup();
    let files = [
        ".zshenv",
        ".zprofile",
        ".zshrc",
        ".zlogin",
        ".bash_profile",
        ".bashrc",
        ".profile",
    ];
    for f in files {
        write(&home.join(f), &format!("# user file {f}\n"));
    }
    let before: Vec<_> = files.iter().map(|f| snapshot(&home.join(f))).collect();
    for (name, path) in [("zsh", ZSH), ("bash", BASH)] {
        let Some(sh) = shell(name, &[path]) else {
            continue;
        };
        let s = Session::start(&sh, Some(&dir), base_env(&home));
        s.ready_marked(1);
        s.exit();
    }
    let after: Vec<_> = files.iter().map(|f| snapshot(&home.join(f))).collect();
    assert_eq!(before, after);
}

#[test]
fn unknown_shell_works_without_marks() {
    let (_tmp, home, dir) = setup();
    let sh = Path::new("/bin/sh");
    let mut env = base_env(&home);
    let before = env.clone();
    assert_eq!(launch(sh, Some(&dir), &mut env), vec![OsString::from("-l")]);
    assert_eq!(env, before);
    let s = Session::start(sh, Some(&dir), base_env(&home));
    s.send("echo o''k");
    s.wait_text("ok\r\n");
    s.ready(1);
    thread::sleep(Duration::from_millis(100));
    assert!(s.marks().is_empty(), "{:?}", s.marks());
    s.exit();
}

/// Integration off (`install` failed): every shell is a plain login shell.
#[test]
fn no_dir_means_plain_login_shell() {
    let (_tmp, home, _dir) = setup();
    for sh in [ZSH, BASH, "/opt/homebrew/bin/fish"] {
        let mut env = base_env(&home);
        let before = env.clone();
        assert_eq!(
            launch(Path::new(sh), None, &mut env),
            vec![OsString::from("-l")]
        );
        assert_eq!(env, before);
    }
}

#[test]
fn launch_args_per_shell() {
    let (_tmp, home, dir) = setup();
    let mut env = base_env(&home);
    assert_eq!(launch(Path::new(ZSH), Some(&dir), &mut env), vec!["-l"]);
    let get = |env: &[(OsString, OsString)], key: &str| -> Vec<OsString> {
        env.iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .collect()
    };
    assert_eq!(get(&env, "ZDOTDIR"), vec![dir.join("zsh").into_os_string()]);
    assert_eq!(
        get(&env, "BRANCHKITE_ORIG_ZDOTDIR"),
        vec![home.clone().into_os_string()]
    );

    let mut env = base_env(&home);
    assert_eq!(
        launch(Path::new(BASH), Some(&dir), &mut env),
        vec![
            OsString::from("--rcfile"),
            dir.join("bash/rc.bash").into_os_string(),
            OsString::from("-i"),
        ]
    );
    assert!(get(&env, "ZDOTDIR").is_empty());

    let odd = Path::new("/a b/it's/ș\\x");
    let mut env = base_env(&home);
    assert_eq!(
        launch(Path::new("/opt/homebrew/bin/fish"), Some(odd), &mut env),
        vec![
            OsString::from("-l"),
            OsString::from("--init-command"),
            OsString::from("source '/a b/it\\'s/ș\\\\x/fish/init.fish'"),
        ]
    );
}

/// The user's own `ZDOTDIR` wins over `HOME`, and a stale value of ours
/// from a parent BranchKite shell is replaced, not duplicated.
#[test]
fn launch_zsh_env_replaces_existing() {
    let (tmp, home, dir) = setup();
    let zd = tmp.path().join("zd");
    let mut env = base_env(&home);
    env.push(("ZDOTDIR".into(), zd.clone().into()));
    env.push(("BRANCHKITE_ORIG_ZDOTDIR".into(), "/stale".into()));
    launch(Path::new(ZSH), Some(&dir), &mut env);
    let get = |key: &str| -> Vec<OsString> {
        env.iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .collect()
    };
    assert_eq!(get("ZDOTDIR"), vec![dir.join("zsh").into_os_string()]);
    assert_eq!(get("BRANCHKITE_ORIG_ZDOTDIR"), vec![zd.into_os_string()]);
}

#[test]
fn install_writes_files_and_overwrites() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let dir = install(&data).expect("install");
    assert_eq!(dir, data.join("shell-integration"));
    for f in [
        "zsh/.zshenv",
        "zsh/.zprofile",
        "zsh/.zshrc",
        "zsh/.zlogin",
        "bash/rc.bash",
        "fish/init.fish",
    ] {
        assert!(dir.join(f).is_file(), "{f}");
    }
    let rc = dir.join("bash/rc.bash");
    let original = fs::read(&rc).unwrap();
    fs::write(&rc, "stale").unwrap();
    assert_eq!(install(&data), Some(dir));
    assert_eq!(fs::read(&rc).unwrap(), original);
}

#[test]
fn install_fails_soft() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("not-a-dir");
    fs::write(&file, "x").unwrap();
    assert_eq!(install(&file), None);
}

#[test]
fn integration_dir_with_space() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir(&home).unwrap();
    let dir = install(&tmp.path().join("Application Support")).expect("install");
    let s = Session::start(&zsh, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert_eq!(
        s.run_marked("false"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(1))]
    );
    s.exit();
}

/// Quotes, `$` and non-ASCII in the data dir and in `HOME`.
#[test]
fn integration_dir_with_odd_chars() {
    for (name, path) in [("zsh", ZSH), ("bash", BASH)] {
        let Some(sh) = shell(name, &[path]) else {
            continue;
        };
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("hôme $x 'q'");
        fs::create_dir(&home).unwrap();
        write(&home.join(".zshrc"), "echo TAG_ODD_RC\n");
        write(&home.join(".bash_profile"), "echo TAG_ODD_RC\n");
        let dir = install(&tmp.path().join("Données \"x\" $y 'z'")).expect("install");
        let s = Session::start(&sh, Some(&dir), base_env(&home));
        s.ready_marked(1);
        assert!(s.text().contains("TAG_ODD_RC"), "{name}: {:?}", s.text());
        assert_eq!(
            s.run_marked("false"),
            vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(1))],
            "{name}"
        );
        s.exit();
    }
}

#[test]
fn git_prompt_not_disabled() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    let mut base = base_env(&home);
    base.push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
    let s = Session::start(&zsh, Some(&dir), base);
    s.ready(1);
    s.send("echo GTP=${GIT_TERMINAL_PROMPT-un}set");
    s.wait_text("GTP=unset");
    s.exit();
}

/// User prompt hooks that change `$?` do not change the reported status.
#[test]
fn zsh_status_survives_user_hooks() {
    let Some(zsh) = shell("zsh", &[ZSH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    write(
        &home.join(".zshrc"),
        "precmd() { return 4 }\nuser_hook() { return 5 }\nprecmd_functions+=(user_hook)\n",
    );
    let s = Session::start(&zsh, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert_eq!(
        s.run_marked("false"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(1))]
    );
    s.exit();
}

/// A newer bash (>= 5.1) on the machine, else prints a skip line.
fn bash_51() -> Option<PathBuf> {
    for p in [
        "/opt/homebrew/bin/bash",
        "/usr/local/bin/bash",
        "/usr/bin/bash",
    ] {
        let Ok(out) = std::process::Command::new(p)
            .args(["-c", "echo ${BASH_VERSINFO[0]} ${BASH_VERSINFO[1]}"])
            .output()
        else {
            continue;
        };
        let v: Vec<u32> = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .filter_map(|n| n.parse().ok())
            .collect();
        if v.len() == 2 && (v[0], v[1]) >= (5, 1) {
            return Some(PathBuf::from(p));
        }
    }
    println!("skipped: no bash >= 5.1 installed");
    None
}

/// bash >= 5.1: an array `PROMPT_COMMAND` keeps every element and the
/// marks stay right (no false C at the prompt, no D for an empty line).
#[test]
fn bash_array_prompt_command() {
    let Some(bash) = bash_51() else {
        return;
    };
    let (_tmp, home, dir) = setup();
    write(
        &home.join(".bash_profile"),
        "PROMPT_COMMAND=('echo \"PA=[$?]\"' 'echo PB''x' 'false')\n",
    );
    let s = Session::start(&bash, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert_eq!(
        s.run_marked("sh -c 'exit 7'"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(7))]
    );
    s.wait_text("PA=[7]");
    s.wait_text("PBx");
    s.clear_marks();
    s.send("");
    s.ready(2);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(
        s.marks(),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(0))]
    );
    s.exit();
}

/// The rc file parses on every bash present (the array branch is only
/// taken on bash >= 5.1).
#[test]
fn bash_rc_parses() {
    let (_tmp, _home, dir) = setup();
    for p in [BASH, "/opt/homebrew/bin/bash", "/usr/local/bin/bash"] {
        if !Path::new(p).is_file() {
            continue;
        }
        let out = std::process::Command::new(p)
            .arg("-n")
            .arg(dir.join("bash/rc.bash"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{p}: {:?}", out);
    }
}

/// Commands run in a command substitution / pipeline subshell add no
/// second start to the command line.
#[test]
fn bash_subshell_commands_make_no_extra_start() {
    let Some(bash) = shell("bash", &[BASH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    let s = Session::start(&bash, Some(&dir), base_env(&home));
    s.ready_marked(1);
    assert_eq!(
        s.run_marked("echo $(true; true) | cat"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(0))]
    );
    s.exit();
}

/// bash < 5.1 runs only element 0 of an array `PROMPT_COMMAND`: the rc
/// file takes the scalar path there and the marks still work.
#[test]
fn bash_array_prompt_command_on_old_bash() {
    let Some(bash) = shell("bash", &[BASH]) else {
        return;
    };
    let (_tmp, home, dir) = setup();
    write(
        &home.join(".bash_profile"),
        "[ \"${BASH_VERSINFO[0]}${BASH_VERSINFO[1]}\" -lt 51 ] && echo OLD''BASH\nPROMPT_COMMAND=('echo \"PA=[$?]\"' 'echo PB')\n",
    );
    let s = Session::start(&bash, Some(&dir), base_env(&home));
    s.ready(1);
    if !s.text().contains("OLDBASH") {
        println!("skipped: {BASH} is bash >= 5.1");
        return;
    }
    s.wait_for("probe CommandEnd", |s| {
        s.marks().last() == Some(&ShellMark::CommandEnd(Some(0)))
    });
    assert_eq!(
        s.run_marked("sh -c 'exit 7'"),
        vec![ShellMark::CommandStart, ShellMark::CommandEnd(Some(7))]
    );
    s.wait_text("PA=[7]");
    s.exit();
}
