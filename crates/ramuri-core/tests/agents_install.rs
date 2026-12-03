use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use ramuri_core::agents::install::{
    hook_command, install, preview, remove, status, InstallError, HOOK_EVENTS,
};
use ramuri_core::agents::HooksStatus;
use serde_json::{json, Value};

fn read(p: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn install_into_missing_file_creates_it() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("claude/settings.json");
    assert_eq!(status(&settings), HooksStatus::NotInstalled);
    install(&settings, &tmp.path().join("events")).unwrap();
    assert_eq!(status(&settings), HooksStatus::Installed);
    let v = read(&settings);
    for e in HOOK_EVENTS {
        assert_eq!(v["hooks"][e].as_array().unwrap().len(), 1, "{e}");
    }
    assert!(fs::read_to_string(&settings).unwrap().ends_with('\n'));
    assert!(preview(&tmp.path().join("events")).contains("ramuri-agent-hook v1"));
}

const ORIGINAL: &str = r#"{"model":"x","hooks":{"Stop":[{"hooks":[{"type":"command","command":"say done"}]}]},"env":{"A":"1"}}"#;

#[test]
fn install_keeps_user_hooks_and_key_order() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    fs::write(&settings, ORIGINAL).unwrap();
    install(&settings, &tmp.path().join("events")).unwrap();
    let v = read(&settings);
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["model", "hooks", "env"]);
    let stop = v["hooks"]["Stop"].as_array().unwrap();
    assert_eq!(stop.len(), 2);
    assert_eq!(stop[0]["hooks"][0]["command"], "say done");
}

#[test]
fn remove_deletes_only_ours() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    fs::write(&settings, ORIGINAL).unwrap();
    install(&settings, &tmp.path().join("events")).unwrap();
    remove(&settings).unwrap();
    let original: Value = serde_json::from_str(ORIGINAL).unwrap();
    assert_eq!(read(&settings), original);
    assert_eq!(status(&settings), HooksStatus::NotInstalled);
}

#[test]
fn remove_drops_empty_hooks_object() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    fs::write(&settings, r#"{"model":"x"}"#).unwrap();
    install(&settings, &tmp.path().join("events")).unwrap();
    remove(&settings).unwrap();
    assert_eq!(read(&settings), json!({"model":"x"}));
    remove(&tmp.path().join("missing.json")).unwrap();
}

#[test]
fn install_writes_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    fs::write(&settings, ORIGINAL).unwrap();
    install(&settings, &tmp.path().join("events")).unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path().join("settings.json.bak")).unwrap(),
        ORIGINAL
    );
}

#[test]
fn install_through_symlink_writes_target() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("dotfiles-settings.json");
    fs::write(&target, ORIGINAL).unwrap();
    let link = tmp.path().join("settings.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    install(&link, &tmp.path().join("events")).unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(status(&target), HooksStatus::Installed);
    assert_eq!(status(&link), HooksStatus::Installed);
}

#[test]
fn not_json_refuses_and_leaves_file() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    fs::write(&settings, "{ // comment").unwrap();
    let err = install(&settings, &tmp.path().join("events")).unwrap_err();
    assert!(matches!(err, InstallError::NotJson(_)));
    assert!(matches!(remove(&settings), Err(InstallError::NotJson(_))));
    assert_eq!(fs::read_to_string(&settings).unwrap(), "{ // comment");
    assert_eq!(status(&settings), HooksStatus::Unreadable);
    assert!(!tmp.path().join("settings.json.bak").exists());
}

#[test]
fn outdated_marker_detected_and_reinstalled() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    fs::write(
        &settings,
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"true # ramuri-agent-hook v0"}]}]}}"#,
    )
    .unwrap();
    assert_eq!(status(&settings), HooksStatus::Outdated);
    install(&settings, &tmp.path().join("events")).unwrap();
    assert_eq!(status(&settings), HooksStatus::Installed);
    let text = fs::read_to_string(&settings).unwrap();
    assert!(!text.contains("hook v0"));
    assert_eq!(
        read(&settings)["hooks"]["Stop"].as_array().unwrap().len(),
        1
    );
}

fn run_hook(dir: &Path, input: &str) -> std::process::ExitStatus {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(hook_command(dir))
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait().unwrap()
}

#[test]
fn hook_command_writes_drop_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("drop dir");
    assert!(run_hook(&dir, r#"{"x":1}"#).success());
    let files: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].extension().unwrap(), "json");
    assert_eq!(fs::read_to_string(&files[0]).unwrap(), r#"{"x":1}"#);

    let ro = tmp.path().join("ro");
    fs::create_dir(&ro).unwrap();
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o500)).unwrap();
    let ok = run_hook(&ro.join("events"), "{}").success();
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(ok);
}

#[test]
fn install_through_dangling_symlink_writes_target() {
    let tmp = tempfile::tempdir().unwrap();
    let dots = tmp.path().join("dots");
    fs::create_dir(&dots).unwrap();
    let link = tmp.path().join("settings.json");
    std::os::unix::fs::symlink("dots/settings.json", &link).unwrap();
    install(&link, &tmp.path().join("events")).unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(status(&dots.join("settings.json")), HooksStatus::Installed);
    remove(&link).unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(read(&dots.join("settings.json")), json!({}));
}

#[test]
fn install_with_dangling_symlink_to_missing_dir_refuses() {
    let tmp = tempfile::tempdir().unwrap();
    let link = tmp.path().join("settings.json");
    std::os::unix::fs::symlink("nodir/settings.json", &link).unwrap();
    let err = install(&link, &tmp.path().join("events")).unwrap_err();
    assert!(matches!(err, InstallError::Io(_)));
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        fs::read_link(&link).unwrap(),
        Path::new("nodir/settings.json")
    );
    assert!(!tmp.path().join("nodir").exists());
}

#[test]
fn second_install_keeps_first_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    fs::write(&settings, ORIGINAL).unwrap();
    let events = tmp.path().join("events");
    install(&settings, &events).unwrap();
    remove(&settings).unwrap();
    install(&settings, &events).unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path().join("settings.json.bak")).unwrap(),
        ORIGINAL
    );
}

#[test]
fn install_without_pre_tool_use_is_outdated() {
    // Installs made before Ramuri listened to PreToolUse must ask for a reinstall.
    let tmp = tempfile::tempdir().unwrap();
    let settings = tmp.path().join("settings.json");
    let events = tmp.path().join("events");
    install(&settings, &events).unwrap();
    let mut v = read(&settings);
    v["hooks"]
        .as_object_mut()
        .unwrap()
        .shift_remove("PreToolUse");
    fs::write(&settings, v.to_string()).unwrap();
    assert_eq!(status(&settings), HooksStatus::Outdated);
    install(&settings, &events).unwrap();
    assert_eq!(status(&settings), HooksStatus::Installed);
    assert!(HOOK_EVENTS.contains(&"PreToolUse"));
}
