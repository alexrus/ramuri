//! External editor: detection, argv building, detached launch and the startup fill.

mod support;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ramuri_core::editor::{detect_with, editor_argv, spawn_detached, EditorError};
use ramuri_core::{Core, CoreOptions, ExternalEditor, ProcEnv};
use support::fake_cli::{fake_cli, recorded_args};
use support::sink::RecordingSink;
use support::TestRepo;

const WAIT: Duration = Duration::from_secs(10);

fn env_with(dir: &Path) -> ProcEnv {
    ProcEnv {
        path: OsString::from(dir),
        shell: PathBuf::from("/bin/sh"),
        git: PathBuf::from("/usr/bin/git"),
    }
}

fn found_ids(found: &[(ramuri_core::editor::KnownEditor, Option<PathBuf>)]) -> Vec<&str> {
    found
        .iter()
        .filter(|(e, _)| e.found)
        .map(|(e, _)| e.id.as_str())
        .collect()
}

/// Waits until the fake editor in `dir` recorded exactly `want`.
fn wait_args(dir: &Path, want: &[&str]) {
    let start = Instant::now();
    loop {
        if dir.join("args.txt").exists() && recorded_args(dir) == want {
            return;
        }
        assert!(
            start.elapsed() < WAIT,
            "fake editor did not record {want:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn detect_finds_fake_code_on_path() {
    let bin = tempfile::tempdir().unwrap();
    let code = fake_cli(bin.path(), "code", "exit 0");
    let none = tempfile::tempdir().unwrap();
    let got = detect_with(&env_with(bin.path()), &[none.path().to_path_buf()]);
    assert_eq!(found_ids(&got), ["code"]);
    assert_eq!(got.len(), 4);
    assert_eq!(got[0].0.name, "VS Code");
    assert_eq!(got[0].1.as_deref(), Some(code.as_path()));
    assert!(got[1..].iter().all(|(_, p)| p.is_none()));
}

#[test]
fn detect_finds_app_bundle() {
    let apps = tempfile::tempdir().unwrap();
    let cli = apps.path().join("Zed.app/Contents/MacOS/cli");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    fake_cli(cli.parent().unwrap(), "cli", "exit 0");
    let empty = tempfile::tempdir().unwrap();
    let got = detect_with(&env_with(empty.path()), &[apps.path().to_path_buf()]);
    assert_eq!(found_ids(&got), ["zed"]);
    let zed = got.iter().find(|(e, _)| e.id == "zed").unwrap();
    assert_eq!(zed.1.as_deref(), Some(cli.as_path()));
}

#[test]
fn custom_placeholder_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let script = fake_cli(dir.path(), "ed", "exit 0");
    let file = PathBuf::from("/tmp/repo/a.txt");
    let editor = ExternalEditor::Custom {
        command: format!("{} --wait {{file}}", script.display()),
    };
    let argv = editor_argv(&editor, None, &file).unwrap();
    spawn_detached(&env_with(dir.path()), dir.path(), &argv).unwrap();
    wait_args(dir.path(), &["--wait", "/tmp/repo/a.txt"]);
}

#[test]
fn custom_placeholder_inside_a_word() {
    let editor = ExternalEditor::Custom {
        command: "ed --goto={file}:1".into(),
    };
    let argv = editor_argv(&editor, None, Path::new("/r/a.txt")).unwrap();
    assert_eq!(argv, ["ed", "--goto=/r/a.txt:1"].map(OsString::from));
}

#[test]
fn custom_without_placeholder_appends() {
    let dir = tempfile::tempdir().unwrap();
    let script = fake_cli(dir.path(), "ed", "exit 0");
    let editor = ExternalEditor::Custom {
        command: format!("{} -n", script.display()),
    };
    let argv = editor_argv(&editor, None, Path::new("/tmp/repo/b.txt")).unwrap();
    spawn_detached(&env_with(dir.path()), dir.path(), &argv).unwrap();
    wait_args(dir.path(), &["-n", "/tmp/repo/b.txt"]);
}

#[test]
fn path_with_spaces_is_one_arg() {
    let dir = tempfile::tempdir().unwrap();
    let script = fake_cli(dir.path(), "code", "exit 0");
    let file = dir.path().join("dir a/f b.txt");
    let editor = ExternalEditor::Known { id: "code".into() };
    let argv = editor_argv(&editor, Some(&script), &file).unwrap();
    assert_eq!(argv.len(), 2);
    spawn_detached(&env_with(dir.path()), dir.path(), &argv).unwrap();
    wait_args(dir.path(), &[file.to_str().unwrap()]);
}

#[test]
fn missing_binary_errors() {
    let editor = ExternalEditor::Known { id: "code".into() };
    let err = editor_argv(&editor, None, Path::new("/r/a.txt")).unwrap_err();
    assert!(matches!(err, EditorError::NotFound(_)));
    assert_eq!(err.to_string(), "Couldn't open VS Code");
}

#[test]
fn not_set_errors() {
    let err = editor_argv(&ExternalEditor::None, None, Path::new("/r/a.txt")).unwrap_err();
    assert!(matches!(err, EditorError::NotSet));
    assert_eq!(err.to_string(), "No external editor set");
}

#[test]
fn unbalanced_quote_is_a_spawn_error() {
    let editor = ExternalEditor::Custom {
        command: "ed 'oops".into(),
    };
    let err = editor_argv(&editor, None, Path::new("/r/a.txt")).unwrap_err();
    assert!(matches!(err, EditorError::Spawn(_)), "{err:?}");
}

/// Starts a core with `bin` as the whole editor search path (plus system dirs for git)
/// and no app dirs, so the machine's real editors never leak in.
fn start_core(data: &Path, bin: &Path) -> (tokio::runtime::Runtime, Core) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let git = ["/usr/bin/git", "/opt/homebrew/bin/git"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .expect("git installed");
    let env = ProcEnv {
        path: OsString::from(format!("{}:/usr/bin:/bin", bin.display())),
        shell: PathBuf::from("/bin/sh"),
        git,
    };
    let core = {
        let _enter = rt.enter();
        Core::start_with(
            data.to_path_buf(),
            Arc::new(RecordingSink::new()),
            None,
            CoreOptions {
                editor_app_dirs: vec![],
                env: Some(env),
                ..CoreOptions::default()
            },
        )
        .unwrap()
    };
    (rt, core)
}

#[test]
fn unset_editor_filled_at_startup() {
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    fake_cli(bin.path(), "cursor", "exit 0");
    let (rt, core) = start_core(data.path(), bin.path());
    let want = Some(ExternalEditor::Known {
        id: "cursor".into(),
    });
    assert_eq!(core.get_settings().external_editor, want);
    assert_eq!(
        core.detect_editors()
            .iter()
            .filter(|e| e.found)
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>(),
        ["cursor"]
    );
    rt.block_on(core.shutdown());

    // Persisted: a second start with a different editor on PATH keeps it.
    let bin2 = tempfile::tempdir().unwrap();
    fake_cli(bin2.path(), "code", "exit 0");
    let (rt2, core2) = start_core(data.path(), bin2.path());
    assert_eq!(core2.get_settings().external_editor, want);
    rt2.block_on(core2.shutdown());
}

#[test]
fn startup_without_any_editor_stores_none() {
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let (rt, core) = start_core(data.path(), bin.path());
    assert_eq!(
        core.get_settings().external_editor,
        Some(ExternalEditor::None)
    );
    rt.block_on(core.shutdown());
}

#[test]
fn open_in_editor_runs_in_repo_root() {
    let repo = TestRepo::new();
    repo.write("dir a/f b.txt", "x\n");
    repo.commit("c");
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let script = fake_cli(bin.path(), "ed", "pwd > \"$d/cwd.txt\"");
    let (rt, core) = start_core(data.path(), bin.path());
    let id = {
        let _enter = rt.enter();
        let r = core.add_repos(&[repo.path().to_path_buf()]);
        r.added[0].id
    };
    // Explicitly no editor -> NotSet.
    core.update_settings(serde_json::json!({ "externalEditor": { "kind": "none" } }))
        .unwrap();
    let err = core
        .open_in_editor(id, Path::new("dir a/f b.txt"))
        .unwrap_err();
    assert!(matches!(err, EditorError::NotSet));

    core.update_settings(serde_json::json!({
        "externalEditor": { "kind": "custom", "command": script.to_str().unwrap() }
    }))
    .unwrap();
    core.open_in_editor(id, Path::new("dir a/f b.txt")).unwrap();
    let want = repo.path().join("dir a/f b.txt");
    wait_args(bin.path(), &[want.to_str().unwrap()]);
    let start = Instant::now();
    while !bin.path().join("cwd.txt").exists()
        || fs::read_to_string(bin.path().join("cwd.txt"))
            .unwrap()
            .is_empty()
    {
        assert!(start.elapsed() < WAIT, "no cwd recorded");
        std::thread::sleep(Duration::from_millis(20));
    }
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("x"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path(), repo.path().join("out")).unwrap();
    for bad in ["/etc/passwd", "../x", "a/../../x", "out/x", "out/new.txt"] {
        let err = core.open_in_editor(id, Path::new(bad)).unwrap_err();
        assert_eq!(err.to_string(), "Path outside repository", "{bad}");
    }
    let cwd = fs::read_to_string(bin.path().join("cwd.txt")).unwrap();
    assert_eq!(Path::new(cwd.trim()).canonicalize().unwrap(), repo.path());
    rt.block_on(core.shutdown());
}
