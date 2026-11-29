//! Commands exercised through the real IPC path of a mock Tauri app.

use std::path::Path;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use ramuri_core::TerminalsConfig;
use serde_json::{json, Value};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::{App, Listener, WebviewWindow, WebviewWindowBuilder};
use tempfile::TempDir;

/// Generous: `Core::start` resolves the login env (up to a few seconds).
const TIMEOUT: Duration = Duration::from_secs(30);

/// A mock app with the Ramuri commands and Core started on `data_dir`,
/// without the GitHub service: no test runs the real `gh` or reaches GitHub.
/// Terminals run `/bin/sh` without shell integration and with `HOME` set to
/// `data_dir/home`, so the user's shell and dotfiles are never used.
fn app(
    data_dir: &Path,
) -> (
    App<tauri::test::MockRuntime>,
    WebviewWindow<tauri::test::MockRuntime>,
) {
    let app = mock_builder()
        .invoke_handler(ramuri_app::invoke_handler())
        .build(mock_context(noop_assets()))
        .expect("failed to build mock app");
    let home = data_dir.join("home");
    std::fs::create_dir_all(&home).expect("temp home");
    let terminals = TerminalsConfig {
        shell: Some("/bin/sh".into()),
        integration: false,
        home: Some(home),
        ..TerminalsConfig::default()
    };
    ramuri_app::setup_core_with(
        app.handle(),
        data_dir.to_path_buf(),
        None,
        Some(terminals),
        None,
        None,
    );
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("failed to build mock window");
    (app, webview)
}

fn invoke(webview: &WebviewWindow<tauri::test::MockRuntime>, cmd: &str, args: Value) -> Value {
    match try_invoke(webview, cmd, args) {
        Ok(body) => body,
        Err(err) => panic!("{cmd} failed: {err}"),
    }
}

/// Like [`invoke`], but returns the command's error payload as JSON.
fn try_invoke(
    webview: &WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    args: Value,
) -> Result<Value, Value> {
    let response = get_ipc_response(
        webview,
        tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    );
    response.map(|body| body.deserialize().expect("response is JSON"))
}

/// A repo with one commit, built with isolated git config.
fn git_repo(dir: &Path) {
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?} failed");
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("README.md"), "hello\n").unwrap();
    git(&["add", "README.md"]);
    git(&["commit", "-q", "-m", "init"]);
}

#[test]
fn get_settings_returns_defaults() {
    let data = TempDir::new().unwrap();
    let (_app, webview) = app(data.path());

    let settings = invoke(&webview, "get_settings", json!({}));

    assert_eq!(settings["ui"]["sidebarWidth"], json!(350));
}

#[test]
fn add_then_list() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (app, webview) = app(data.path());
    let (tx, rx) = mpsc::channel::<Value>();
    app.listen_any("repos-added", move |event| {
        let payload = serde_json::from_str(event.payload()).expect("payload is JSON");
        let _ = tx.send(payload);
    });

    let result = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    assert_eq!(result["added"].as_array().unwrap().len(), 1, "{result}");

    let repos = invoke(&webview, "list_repos", json!({}));
    assert_eq!(repos.as_array().unwrap().len(), 1, "{repos}");

    let added = rx.recv_timeout(TIMEOUT).expect("repos-added was emitted");
    assert_eq!(added["added"].as_array().unwrap().len(), 1, "{added}");
}

#[test]
fn get_fatal_is_none_when_healthy() {
    let data = TempDir::new().unwrap();
    let (_app, webview) = app(data.path());

    assert_eq!(invoke(&webview, "get_fatal", json!({})), Value::Null);
}

fn entry_of<'a>(activity: &'a Value, id: &Value) -> &'a Value {
    activity
        .as_array()
        .unwrap()
        .iter()
        .find(|e| &e["repoId"] == id)
        .expect("entry for the repo")
}

/// The service applies a patch asynchronously: poll (bounded) until the
/// repo's activity has the expected kind.
fn wait_for_kind(
    webview: &WebviewWindow<tauri::test::MockRuntime>,
    id: &Value,
    kind: &str,
) -> Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let activity = invoke(webview, "get_activity", json!({}));
        if entry_of(&activity, id)["activity"]["kind"] == json!(kind) {
            return activity;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "activity never became {kind}: {activity}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn activate_then_get_activity() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (_app, webview) = app(data.path());
    let result = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let id = result["added"][0]["id"].clone();

    invoke(&webview, "deactivate_repo", json!({ "repoId": id }));
    let activity = wait_for_kind(&webview, &id, "inactive");
    assert_eq!(
        entry_of(&activity, &id)["activity"]["kind"],
        json!("inactive")
    );

    invoke(&webview, "activate_repo", json!({ "repoId": id }));
    let activity = wait_for_kind(&webview, &id, "active");
    let entry = entry_of(&activity, &id);
    assert!(
        entry["activity"]["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("manual")),
        "{activity}"
    );
}

#[test]
fn stage_then_worktree_files() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    std::fs::write(repo.path().join("new.txt"), "new\n").unwrap();
    let (_app, webview) = app(data.path());
    let result = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let id = result["added"][0]["id"].clone();

    let out = invoke(
        &webview,
        "stage",
        json!({ "repoId": id, "paths": ["new.txt"] }),
    );
    assert_eq!(out["exitCode"], json!(0), "{out}");

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let files = invoke(&webview, "get_worktree_files", json!({ "repoId": id }));
        let staged = files["files"]
            .as_array()
            .and_then(|f| f.iter().find(|f| f["path"] == json!("new.txt")))
            .is_some_and(|f| f["indexStatus"] == json!("A"));
        if staged {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "never staged: {files}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn generator_job_event_emitted() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (app, webview) = app(data.path());
    let (tx, rx) = mpsc::channel::<Value>();
    app.listen_any("generator-job", move |event| {
        let payload = serde_json::from_str(event.payload()).expect("payload is JSON");
        let _ = tx.send(payload);
    });
    let result = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let id = result["added"][0]["id"].clone();

    invoke(
        &webview,
        "generate_commit_message",
        json!({ "repoId": id, "amend": false }),
    );

    let event = rx.recv_timeout(TIMEOUT).expect("generator-job emitted");
    assert_eq!(event["phase"]["kind"], json!("failed"), "{event}");
    assert_eq!(event["phase"]["failKind"], json!("notFound"), "{event}");
}

#[test]
fn history_wire_shape() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (_app, webview) = app(data.path());
    let result = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let id = result["added"][0]["id"].clone();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let history = loop {
        let h = invoke(
            &webview,
            "get_branch_history",
            json!({ "repoId": id, "branch": "main", "cursor": null }),
        );
        if !h["groups"].as_array().unwrap().is_empty() {
            break h;
        }
        assert!(std::time::Instant::now() < deadline, "no history: {h}");
        std::thread::sleep(Duration::from_millis(20));
    };

    assert!(history["version"].is_number(), "{history}");
    assert_eq!(history["nextCursor"], Value::Null, "{history}");
    let groups = history["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1, "{history}");
    assert_eq!(groups[0]["kind"], json!("log"), "{history}");
    assert_eq!(groups[0]["total"], json!(1), "{history}");
    let commits = groups[0]["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 1);
    let c = commits[0].as_object().unwrap();
    for k in ["sha", "parents", "subject", "authorName", "authorTime"] {
        assert!(c.contains_key(k), "missing {k}: {history}");
    }
    assert_eq!(c.len(), 5, "{history}");
}

/// Polls until the repo's first scan has produced snapshot data.
fn wait_for_data(webview: &WebviewWindow<tauri::test::MockRuntime>, id: &Value) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let snapshots = invoke(webview, "get_snapshots", json!({}));
        let loaded = snapshots
            .as_array()
            .unwrap()
            .iter()
            .any(|s| &s["repoId"] == id && !s["data"].is_null());
        if loaded {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "never scanned: {snapshots}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs git in `dir` with isolated config.
fn git_in(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn push_then_snapshot_ahead_zero() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    let origin = TempDir::new().unwrap();
    git_repo(repo.path());
    git_in(origin.path(), &["init", "-q", "--bare", "-b", "main"]);
    let origin_path = origin.path().to_str().unwrap();
    git_in(repo.path(), &["remote", "add", "origin", origin_path]);
    git_in(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    std::fs::write(repo.path().join("more.txt"), "more\n").unwrap();
    git_in(repo.path(), &["add", "more.txt"]);
    git_in(repo.path(), &["commit", "-q", "-m", "more"]);
    let (app, webview) = app(data.path());
    let (tx, rx) = mpsc::channel::<Value>();
    app.listen_any("repo-snapshot", move |event| {
        let payload = serde_json::from_str(event.payload()).expect("payload is JSON");
        let _ = tx.send(payload);
    });
    let result = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let id = result["added"][0]["id"].clone();
    wait_for_data(&webview, &id);

    invoke(
        &webview,
        "push_branch",
        json!({ "repoId": id, "branch": "main" }),
    );

    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let snapshot = rx.recv_timeout(left).expect("snapshot with ahead 0");
        let main = snapshot["data"]["localBranches"]
            .as_array()
            .and_then(|b| b.iter().find(|b| b["name"] == json!("main")));
        if main.is_some_and(|b| b["upstream"]["ahead"] == json!(0)) {
            return;
        }
    }
}

#[test]
fn op_error_wire_shape() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (_app, webview) = app(data.path());
    let result = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let id = result["added"][0]["id"].clone();
    wait_for_data(&webview, &id);

    let err = try_invoke(
        &webview,
        "pull_branch",
        json!({ "repoId": id, "branch": "main", "stashFirst": false }),
    )
    .expect_err("no upstream");

    assert_eq!(
        err,
        json!({ "kind": "other", "message": "No upstream", "stderr": "", "remote": null })
    );
}

#[test]
fn open_settings_with_section_emits_event() {
    let data = TempDir::new().unwrap();
    let (app, webview) = app(data.path());
    let (tx, rx) = mpsc::channel::<Value>();
    app.listen_any("settings-focus-section", move |event| {
        let payload = serde_json::from_str(event.payload()).expect("payload is JSON");
        let _ = tx.send(payload);
    });
    invoke(&webview, "open_settings", json!({}));

    invoke(&webview, "open_settings", json!({ "section": "tools" }));

    let payload = rx.recv_timeout(TIMEOUT).expect("event emitted");
    assert_eq!(payload, json!({ "section": "tools" }));
}

#[test]
fn open_github_url_rejects_other_hosts() {
    let data = TempDir::new().unwrap();
    let (_app, webview) = app(data.path());
    let err = try_invoke(
        &webview,
        "open_github_url",
        json!({ "url": "https://evil.example/github.com" }),
    )
    .expect_err("not a GitHub URL");
    assert_eq!(err, json!("Not a GitHub URL"));
}

#[test]
fn test_app_has_no_github_service() {
    let data = TempDir::new().unwrap();
    let (_app, webview) = app(data.path());
    // `GhMissing` is the no-service shape; a running service would probe `gh`.
    let auth = invoke(&webview, "get_github_auth", json!({}));
    assert_eq!(auth, json!({ "kind": "ghMissing" }));
}

#[test]
fn github_commands_signed_out_shapes() {
    let data = TempDir::new().unwrap();
    let (_app, webview) = app(data.path());
    let err = try_invoke(&webview, "get_open_prs", json!({ "repoId": 1 })).expect_err("no service");
    assert_eq!(err, json!({ "kind": "signedOut" }));
    let err = try_invoke(
        &webview,
        "create_pr_url",
        json!({ "repoId": 1, "branch": "x" }),
    )
    .expect_err("hidden");
    assert_eq!(err, json!({ "kind": "hidden" }));
}

/// Raw body of a command that returns `tauri::ipc::Response`.
fn invoke_raw(
    webview: &WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    args: Value,
) -> Vec<u8> {
    let response = get_ipc_response(
        webview,
        tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    );
    match response {
        Ok(tauri::ipc::InvokeResponseBody::Raw(bytes)) => bytes,
        other => panic!("{cmd}: expected a raw body, got {other:?}"),
    }
}

#[test]
fn open_list_close_roundtrip() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (app, webview) = app(data.path());
    let (tx, rx) = mpsc::channel::<Value>();
    app.listen_any("terminals-changed", move |event| {
        let _ = tx.send(serde_json::from_str(event.payload()).expect("payload is JSON"));
    });
    let added = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let repo_id = added["added"][0]["id"].clone();

    let terminal_id = invoke(&webview, "open_terminal", json!({ "repoId": repo_id }));
    let opened = invoke(&webview, "list_terminals", json!({}));
    // Close before asserting: a failed assertion must not leave the shell running.
    invoke(
        &webview,
        "close_terminal",
        json!({ "terminalId": terminal_id }),
    );
    let list = invoke(&webview, "list_terminals", json!({}));
    assert!(terminal_id.is_string(), "{terminal_id}");
    assert_eq!(opened["terminals"].as_array().unwrap().len(), 1, "{opened}");
    assert_eq!(list["terminals"].as_array().unwrap().len(), 0, "{list}");

    let mut events = vec![rx.recv_timeout(TIMEOUT).expect("terminals-changed")];
    while let Ok(event) = rx.recv_timeout(Duration::from_millis(300)) {
        events.push(event);
    }
    assert!(events.len() >= 2, "{events:?}");
    assert_eq!(events.last().unwrap()["rev"], list["rev"]);
}

#[test]
fn get_buffer_after_write() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (_app, webview) = app(data.path());
    let added = invoke(&webview, "add_repos", json!({ "paths": [repo.path()] }));
    let repo_id = added["added"][0]["id"].clone();
    let terminal_id = invoke(&webview, "open_terminal", json!({ "repoId": repo_id }));

    invoke(
        &webview,
        "write_terminal",
        // The echoed command line does not contain `42`; only the shell's output does.
        json!({ "terminalId": terminal_id, "data": "echo $((40+2))\n" }),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut header_ok = true;
    let found = loop {
        let raw = invoke_raw(
            &webview,
            "get_terminal_buffer",
            json!({ "terminalId": terminal_id }),
        );
        header_ok &= raw.len() >= 8;
        if raw.len() >= 8 && String::from_utf8_lossy(&raw[8..]).contains("42") {
            break true;
        }
        if std::time::Instant::now() > deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    invoke(
        &webview,
        "close_terminal",
        json!({ "terminalId": terminal_id }),
    );
    assert!(header_ok, "header present");
    assert!(found, "buffer contains 42");
}

#[test]
fn open_terminal_link_rejects_other_schemes() {
    let data = TempDir::new().unwrap();
    let (_app, webview) = app(data.path());

    let err = try_invoke(
        &webview,
        "open_terminal_link",
        json!({ "url": "file:///etc/passwd" }),
    )
    .expect_err("file scheme is rejected");

    assert_eq!(err, json!("Not a web link"));
}

/// Adds a repo and waits for its first scan.
fn add_scanned(webview: &WebviewWindow<tauri::test::MockRuntime>, repo: &Path) -> Value {
    let result = invoke(webview, "add_repos", json!({ "paths": [repo] }));
    let id = result["added"][0]["id"].clone();
    wait_for_data(webview, &id);
    id
}

#[test]
fn get_repo_stats_roundtrip() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let (_app, webview) = app(data.path());
    let id = add_scanned(&webview, repo.path());

    let stats = invoke(&webview, "get_repo_stats", json!({ "repoId": id }));

    assert!(stats["version"].is_number(), "{stats}");
    assert_eq!(stats["baseCommits"], json!(1), "{stats}");
    assert!(stats["gitSizeBytes"].as_u64().unwrap() > 0, "{stats}");
    assert_eq!(stats["remotes"], json!([]), "{stats}");
}

#[test]
fn get_branch_details_roundtrip() {
    let data = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    git_repo(repo.path());
    let sha = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(repo.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    let (_app, webview) = app(data.path());
    let id = add_scanned(&webview, repo.path());

    let details = invoke(
        &webview,
        "get_branch_details",
        json!({ "repoId": id, "shas": [sha] }),
    );

    assert!(details["version"].is_number(), "{details}");
    assert_eq!(
        details["commits"][&sha]["subject"],
        json!("init"),
        "{details}"
    );
}

#[test]
fn list_containers_without_docker_is_empty() {
    let dir = TempDir::new().unwrap();
    let (_app, webview) = app(dir.path());
    let list = invoke(&webview, "list_containers", json!({}));
    assert_eq!(list["groups"], json!([]), "{list}");
}
