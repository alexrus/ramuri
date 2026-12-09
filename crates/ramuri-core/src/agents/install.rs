//! Optional Claude Code hooks: each one drops the event JSON into Ramuri's
//! events folder. Only the user's `<claude dir>/settings.json` is touched, and
//! only on Install or Remove; the user's own settings and hooks stay as they are.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::HooksStatus;

/// Marker (with version) embedded in every command Ramuri adds.
pub const HOOK_MARKER: &str = "ramuri-agent-hook v1";
/// Marker without the version, to find entries of older versions.
pub(crate) const HOOK_FAMILY: &str = "ramuri-agent-hook";
/// Claude Code events Ramuri listens to.
pub const HOOK_EVENTS: [&str; 6] = [
    "UserPromptSubmit",
    "Notification",
    "PreToolUse",
    "PostToolUse",
    "Stop",
    "SessionEnd",
];
/// Seconds Claude Code waits for the hook.
const HOOK_TIMEOUT_SECS: u64 = 5;

#[derive(thiserror::Error, Debug)]
pub enum InstallError {
    #[error("{0} is not plain JSON, so Ramuri left it unchanged")]
    NotJson(String),
    #[error("{0} is not valid TOML, so Ramuri left it unchanged")]
    NotToml(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Shell command that stores stdin as a drop file; always exits 0.
pub fn hook_command(events_dir: &Path) -> String {
    let d = shell_words::quote(&events_dir.to_string_lossy()).into_owned();
    format!(
        "d={d}; mkdir -p \"$d\" && t=\"$d/.$$.tmp\" && cat > \"$t\" && mv \"$t\" \"$d/$$-$(date +%s).json\"; exit 0 # {HOOK_MARKER}"
    )
}

fn entry(events_dir: &Path) -> Value {
    json!({"hooks": [{"type": "command", "command": hook_command(events_dir), "timeout": HOOK_TIMEOUT_SECS}]})
}

/// Pretty JSON of exactly what Install adds.
pub fn preview(events_dir: &Path) -> String {
    let mut events = Map::new();
    for e in HOOK_EVENTS {
        events.insert(e.to_string(), Value::Array(vec![entry(events_dir)]));
    }
    let v = json!({ "hooks": events });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

fn commands(entry: &Value) -> impl Iterator<Item = &str> {
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|h| h.get("command").and_then(Value::as_str))
}

pub fn status(settings_path: &Path) -> HooksStatus {
    let text = match fs::read_to_string(settings_path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return HooksStatus::NotInstalled,
        Err(_) => return HooksStatus::Unreadable,
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return HooksStatus::Unreadable;
    };
    let event_entries = |e: &str| -> Vec<Value> {
        v.get("hooks")
            .and_then(|h| h.get(e))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let has = |e: &str, needle: &str| {
        event_entries(e)
            .iter()
            .any(|en| commands(en).any(|c| c.contains(needle)))
    };
    if HOOK_EVENTS.iter().all(|e| has(e, HOOK_MARKER)) {
        return HooksStatus::Installed;
    }
    let any = v
        .get("hooks")
        .and_then(Value::as_object)
        .is_some_and(|h| h.keys().any(|e| has(e, HOOK_FAMILY)));
    if any {
        HooksStatus::Outdated
    } else {
        HooksStatus::NotInstalled
    }
}

/// Delete our entries; drop what that leaves empty. Returns true when changed.
fn strip_ours(root: &mut Map<String, Value>) -> bool {
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return false;
    };
    let mut changed = false;
    let mut emptied = Vec::new();
    for (name, arr) in hooks.iter_mut() {
        let Some(arr) = arr.as_array_mut() else {
            continue;
        };
        let mut touched = false;
        arr.retain_mut(|en| {
            let Some(inner) = en.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            let n = inner.len();
            inner.retain(|h| {
                !h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|c| c.contains(HOOK_FAMILY))
            });
            let removed = inner.len() != n;
            touched |= removed;
            !removed || !inner.is_empty()
        });
        changed |= touched;
        if touched && arr.is_empty() {
            emptied.push(name.clone());
        }
    }
    for name in emptied {
        hooks.shift_remove(&name);
    }
    if changed && hooks.is_empty() {
        root.shift_remove("hooks");
    }
    changed
}

/// Follows symlinks by hand (also dangling ones) to the file to write.
/// The bool says whether a symlink was crossed.
pub(crate) fn resolve(settings_path: &Path) -> Result<(PathBuf, bool), InstallError> {
    const MAX_HOPS: usize = 40;
    let mut path = settings_path.to_path_buf();
    for hop in 0..=MAX_HOPS {
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => {
                let to = fs::read_link(&path)?;
                path = match path.parent() {
                    Some(parent) if to.is_relative() => parent.join(to),
                    _ => to,
                };
            }
            _ => return Ok((path, hop > 0)),
        }
    }
    Err(io::Error::other("too many levels of symbolic links").into())
}

fn load(target: &Path) -> Result<Option<Map<String, Value>>, InstallError> {
    let text = match fs::read_to_string(target) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => Ok(Some(m)),
        _ => Err(InstallError::NotJson(target.display().to_string())),
    }
}

fn write_back(target: &Path, had_file: bool, root: Map<String, Value>) -> Result<(), InstallError> {
    let mut text = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    text.push('\n');
    write_text(target, had_file, &text)
}

/// Writes `text` to `target` atomically, keeping its permissions; when
/// `had_file` and no `<target>.bak` exists yet, copies the old file there
/// first, so the backup stays the user's file from before Ramuri's first
/// change.
pub(crate) fn write_text(target: &Path, had_file: bool, text: &str) -> Result<(), InstallError> {
    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    if had_file {
        let mut bak = target.as_os_str().to_owned();
        bak.push(".bak");
        let bak = PathBuf::from(bak);
        if !bak.exists() {
            fs::copy(target, bak)?;
        }
    }
    let mut tmp_name = target.file_name().unwrap_or_default().to_owned();
    tmp_name.push(format!(".ramuri-{}.tmp", std::process::id()));
    let tmp = dir.join(tmp_name);
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        if had_file {
            fs::set_permissions(&tmp, fs::metadata(target)?.permissions())?;
        }
        fs::rename(&tmp, target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

pub fn install(settings_path: &Path, events_dir: &Path) -> Result<(), InstallError> {
    let (target, via_link) = resolve(settings_path)?;
    if via_link && !target.parent().is_some_and(Path::is_dir) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "target folder of {} does not exist",
                settings_path.display()
            ),
        )
        .into());
    }
    let loaded = load(&target)?;
    let had_file = loaded.is_some();
    let mut root = loaded.unwrap_or_default();
    strip_ours(&mut root);
    let bad = || InstallError::NotJson(target.display().to_string());
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(bad)?;
    for e in HOOK_EVENTS {
        hooks
            .entry(e)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or_else(bad)?
            .push(entry(events_dir));
    }
    write_back(&target, had_file, root)
}

pub fn remove(settings_path: &Path) -> Result<(), InstallError> {
    let (target, _) = resolve(settings_path)?;
    let Some(mut root) = load(&target)? else {
        return Ok(());
    };
    if strip_ours(&mut root) {
        write_back(&target, true, root)?;
    }
    Ok(())
}
