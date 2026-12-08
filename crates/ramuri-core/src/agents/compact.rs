//! Claude Code's auto-compact settings of one config dir, as far as they are on disk.
//!
//! Read from `<dir>/settings.json` (`autoCompactEnabled`, `autoCompactWindow`,
//! `modelSettings.<model>.autoCompactWindow`), with `autoCompactEnabled` falling back to the
//! legacy global config (`~/.claude.json` for `~/.claude`, else `<dir>/.claude.json`).
//! Not visible here: the `DISABLE_AUTO_COMPACT` / `CLAUDE_CODE_AUTO_COMPACT_WINDOW` env of
//! the `claude` process, project settings files, and the number behind `"auto"`, which
//! Claude Code gets from the server.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Smallest `autoCompactWindow` Claude Code accepts.
const MIN_WINDOW: u64 = 100_000;

/// (mtime, size) of each file read, to skip re-reading unchanged files.
pub type Stamp = [Option<(SystemTime, u64)>; 2];

/// Auto-compact settings of one Claude dir.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompactConfig {
    /// `autoCompactEnabled`; `None` when no file sets it (Claude Code's default: on).
    pub enabled: Option<bool>,
    /// Top-level `autoCompactWindow` in tokens; `None` when absent, `"auto"` or invalid.
    pub window: Option<u64>,
    /// `modelSettings.<key>.autoCompactWindow` by key; `None` for `"auto"` (which overrides
    /// the top-level value for that model).
    pub per_model: HashMap<String, Option<u64>>,
}

impl CompactConfig {
    /// Where a session of `model` auto-compacts, capped by its `window`; `None` when
    /// auto-compact is off or no explicit window is set (the context is then measured
    /// against the model window).
    pub fn limit(&self, model: &str, window: u64) -> Option<u64> {
        if self.enabled == Some(false) {
            return None;
        }
        let family = model_family(model);
        let per_model = self
            .per_model
            .get(model)
            .or_else(|| family.and_then(|f| self.per_model.get(f)));
        let tokens = match per_model {
            Some(v) => *v,
            None => self.window,
        };
        tokens.map(|t| t.min(window))
    }
}

/// `opus` of `claude-opus-5-5`: the alias key Claude Code also accepts in `modelSettings`.
/// shortcut: exact id or family alias only; dated, `[1m]` and Bedrock spellings of a key are not matched.
fn model_family(model: &str) -> Option<&str> {
    let at = model.find("claude-")?;
    let family = model[at + "claude-".len()..].split('-').next()?;
    (!family.is_empty() && family.parse::<u32>().is_err()).then_some(family)
}

fn window_value(v: &serde_json::Value) -> Option<u64> {
    v.as_u64().filter(|n| *n >= MIN_WINDOW)
}

/// The legacy global config of `dir`: `~/.claude.json` for `~/.claude`, else inside `dir`.
fn global_config(dir: &Path, home: Option<&Path>) -> PathBuf {
    match home {
        Some(h) if dir == h.join(".claude") => h.join(".claude.json"),
        _ => dir.join(".claude.json"),
    }
}

fn files(dir: &Path, home: Option<&Path>) -> [PathBuf; 2] {
    [dir.join("settings.json"), global_config(dir, home)]
}

/// Current stamp of the files [`read`] looks at.
pub fn stamp(dir: &Path, home: Option<&Path>) -> Stamp {
    files(dir, home).map(|p| {
        fs::metadata(&p)
            .ok()
            .map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
    })
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Reads the auto-compact settings of `dir`; missing or malformed files count as unset.
pub fn read(dir: &Path, home: Option<&Path>) -> CompactConfig {
    let [settings_path, global_path] = files(dir, home);
    let settings = read_json(&settings_path).unwrap_or_default();
    let enabled = settings
        .get("autoCompactEnabled")
        .and_then(|v| v.as_bool())
        .or_else(|| {
            read_json(&global_path)?
                .get("autoCompactEnabled")?
                .as_bool()
        });
    let per_model = settings
        .get("modelSettings")
        .and_then(|m| m.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), window_value(v.get("autoCompactWindow")?))))
                .collect()
        })
        .unwrap_or_default();
    CompactConfig {
        enabled,
        window: settings.get("autoCompactWindow").and_then(window_value),
        per_model,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
    }

    #[test]
    fn nothing_set_means_no_limit() {
        let dir = tempfile::tempdir().unwrap();
        let c = read(dir.path(), None);
        assert_eq!(c, CompactConfig::default());
        assert_eq!(c.limit("claude-opus-5-5", 1_000_000), None);
    }

    #[test]
    fn top_level_window_capped_by_model_window() {
        let dir = tempfile::tempdir().unwrap();
        write(
            &dir.path().join("settings.json"),
            r#"{"autoCompactWindow": 400000}"#,
        );
        let c = read(dir.path(), None);
        assert_eq!(c.limit("claude-opus-5-5", 1_000_000), Some(400_000));
        assert_eq!(c.limit("claude-haiku-4-5", 200_000), Some(200_000));
    }

    #[test]
    fn per_model_beats_top_level_and_auto_clears_it() {
        let dir = tempfile::tempdir().unwrap();
        write(
            &dir.path().join("settings.json"),
            r#"{"autoCompactWindow": 400000, "modelSettings": {
                "claude-opus-5-5": {"autoCompactWindow": 600000},
                "sonnet": {"autoCompactWindow": "auto"},
                "haiku": {"effortLevel": "low"}}}"#,
        );
        let c = read(dir.path(), None);
        assert_eq!(c.limit("claude-opus-5-5", 1_000_000), Some(600_000));
        assert_eq!(c.limit("claude-sonnet-5-5", 1_000_000), None);
        assert_eq!(c.limit("claude-haiku-5-5", 1_000_000), Some(400_000));
    }

    #[test]
    fn auto_and_too_small_are_unset() {
        let dir = tempfile::tempdir().unwrap();
        write(
            &dir.path().join("settings.json"),
            r#"{"autoCompactWindow": "auto"}"#,
        );
        assert_eq!(read(dir.path(), None).window, None);
        write(
            &dir.path().join("settings.json"),
            r#"{"autoCompactWindow": 5000}"#,
        );
        assert_eq!(read(dir.path(), None).window, None);
    }

    #[test]
    fn disabled_means_no_limit_and_legacy_config_counts() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude");
        fs::create_dir(&dir).unwrap();
        write(
            &dir.join("settings.json"),
            r#"{"autoCompactWindow": 400000}"#,
        );
        write(
            &home.path().join(".claude.json"),
            r#"{"autoCompactEnabled": false}"#,
        );
        let c = read(&dir, Some(home.path()));
        assert_eq!(c.enabled, Some(false));
        assert_eq!(c.limit("claude-opus-5-5", 1_000_000), None);
        // settings.json wins over the legacy file.
        write(
            &dir.join("settings.json"),
            r#"{"autoCompactWindow": 400000, "autoCompactEnabled": true}"#,
        );
        assert_eq!(
            read(&dir, Some(home.path())).limit("claude-opus-5-5", 1_000_000),
            Some(400_000)
        );
    }
}
