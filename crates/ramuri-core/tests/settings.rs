use std::fs;

use ramuri_core::settings::{
    load_settings, update_settings, ExternalEditor, PullMode, Settings, SidebarStyle, Theme,
};
use serde_json::json;

#[test]
fn defaults_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let s = load_settings(dir.path());
    assert_eq!(s.ui.sidebar_width, 350);
    assert_eq!(s, Settings::default());
}

#[test]
fn unknown_fields_ignored() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("settings.json"),
        r#"{"schema":1,"data":{"future":1,"ui":{"sidebarWidth":400}}}"#,
    )
    .unwrap();
    let s = load_settings(dir.path());
    assert_eq!(s.ui.sidebar_width, 400);
}

#[test]
fn missing_fields_default() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("settings.json"),
        r#"{"schema":1,"data":{}}"#,
    )
    .unwrap();
    assert_eq!(load_settings(dir.path()), Settings::default());
}

#[test]
fn corrupt_is_quarantined() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("settings.json"), "not json {{{").unwrap();
    assert_eq!(load_settings(dir.path()), Settings::default());
    assert!(dir.path().join("settings.json.bak").exists());
    assert!(!dir.path().join("settings.json").exists());
}

#[test]
fn patch_merges_nested() {
    let dir = tempfile::tempdir().unwrap();
    let mut current = Settings::default();
    current.ui.last_selection = Some(json!({"kind": "repo", "id": "abc"}));
    let next = update_settings(dir.path(), &current, json!({"ui":{"sidebarWidth":300}})).unwrap();
    assert_eq!(next.ui.sidebar_width, 300);
    assert_eq!(
        next.ui.last_selection,
        Some(json!({"kind": "repo", "id": "abc"}))
    );
}

#[test]
fn width_clamped() {
    let dir = tempfile::tempdir().unwrap();
    let next = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"ui":{"sidebarWidth":9999}}),
    )
    .unwrap();
    assert_eq!(next.ui.sidebar_width, 560);
}

#[test]
fn patch_persists() {
    let dir = tempfile::tempdir().unwrap();
    let next = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"ui":{"sidebarWidth":420,"lastSelection":{"kind":"none"}}}),
    )
    .unwrap();
    assert_eq!(load_settings(dir.path()), next);
    assert_eq!(next.ui.sidebar_width, 420);
}

fn write_data(dir: &std::path::Path, data: &str) {
    fs::write(
        dir.join("settings.json"),
        format!(r#"{{"schema":1,"data":{data}}}"#),
    )
    .unwrap();
}

#[test]
fn activity_window_clamped() {
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), "{}");
    assert_eq!(load_settings(dir.path()).activity_window_days, 2);
    write_data(dir.path(), r#"{"activityWindowDays":0}"#);
    assert_eq!(load_settings(dir.path()).activity_window_days, 1);
    write_data(dir.path(), r#"{"activityWindowDays":99}"#);
    assert_eq!(load_settings(dir.path()).activity_window_days, 30);
    let next = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"activityWindowDays": 0}),
    )
    .unwrap();
    assert_eq!(next.activity_window_days, 1);
}

#[test]
fn theme_default_system() {
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), "{}");
    assert_eq!(load_settings(dir.path()).theme, Theme::System);
    write_data(dir.path(), r#"{"theme":"dark"}"#);
    assert_eq!(load_settings(dir.path()).theme, Theme::Dark);
    write_data(dir.path(), r#"{"theme":"neon"}"#);
    assert_eq!(load_settings(dir.path()).theme, Theme::System);
    assert_eq!(serde_json::to_value(Theme::Light).unwrap(), json!("light"));
}

#[test]
fn sidebar_defaults() {
    let d = Settings::default();
    assert!(d.ui.repo_order.is_empty());
    assert!(d.ui.inactive_collapsed);
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), r#"{"ui":{"sidebarWidth":400}}"#);
    let s = load_settings(dir.path());
    assert_eq!(s.ui.sidebar_width, 400);
    assert!(s.ui.repo_order.is_empty());
    assert!(s.ui.inactive_collapsed);
}

mod branch_view {
    use ramuri_core::settings::{update_settings, CommitGenerator, Settings, StagedPosition};
    use serde_json::json;

    fn patched(current: &Settings, patch: serde_json::Value) -> Settings {
        let dir = tempfile::tempdir().unwrap();
        update_settings(dir.path(), current, patch).unwrap()
    }

    #[test]
    fn notify_cache_expiring_defaults_true() {
        assert!(Settings::default().agents_notify_cache_expiring);
        let s = patched(
            &Settings::default(),
            json!({ "agentsNotifyCacheExpiring": false }),
        );
        assert!(!s.agents_notify_cache_expiring);
    }

    #[test]
    fn notify_waiting_defaults_false() {
        assert!(!Settings::default().agents_notify_waiting);
        let s = patched(&Settings::default(), json!({ "agentsNotifyWaiting": true }));
        assert!(s.agents_notify_waiting);
    }

    #[test]
    fn line_wrap_defaults_true() {
        assert!(Settings::default().line_wrap);
        let s = patched(&Settings::default(), json!({ "lineWrap": false }));
        assert!(!s.line_wrap);
    }

    #[test]
    fn font_size_defaults_13() {
        assert_eq!(Settings::default().font_size, 13);
        let s = patched(&Settings::default(), json!({ "fontSize": 16 }));
        assert_eq!(s.font_size, 16);
    }

    #[test]
    fn font_size_clamps_to_7_20() {
        assert_eq!(
            patched(&Settings::default(), json!({ "fontSize": 3 })).font_size,
            7
        );
        assert_eq!(
            patched(&Settings::default(), json!({ "fontSize": 30 })).font_size,
            20
        );
    }

    fn names(s: &Settings) -> Vec<&str> {
        s.file_groups.iter().map(|g| g.name.as_str()).collect()
    }

    #[test]
    fn branch_view_defaults() {
        let s = Settings::default();
        assert_eq!(s.staged_position, StagedPosition::Below);
        assert_eq!(s.file_groups_collapse_threshold, 10);
        assert_eq!(s.generator, CommitGenerator::None);
        assert_eq!(
            names(&s),
            ["Unit tests", "E2E tests", "Config", "Docs", "Source"]
        );
        assert!(s.file_groups[4].patterns.is_empty());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"schema":1,"data":{"activityWindowDays":3}}"#,
        )
        .unwrap();
        let old = ramuri_core::settings::load_settings(dir.path());
        assert_eq!(old.file_groups, s.file_groups);
        assert_eq!(old.file_groups_collapse_threshold, 10);
    }

    #[test]
    fn file_groups_patch_replaces_list() {
        let s = patched(
            &Settings::default(),
            json!({"fileGroups": [{"name": "Web", "patterns": ["web/"]}, {"name": "Rest", "patterns": []}]}),
        );
        assert_eq!(names(&s), ["Web", "Rest"]);
        assert_eq!(s.file_groups[0].patterns, ["web/"]);
    }

    #[test]
    fn source_appended_when_last_has_patterns() {
        let s = patched(
            &Settings::default(),
            json!({"fileGroups": [{"name": "Web", "patterns": ["web/"]}]}),
        );
        assert_eq!(names(&s), ["Web", "Source"]);
        let s = patched(&Settings::default(), json!({"fileGroups": []}));
        assert_eq!(s.file_groups, Settings::default().file_groups);
        let s = patched(
            &Settings::default(),
            json!({"fileGroups": [{"name": "Docs", "patterns": ["  ", "*.md"]}]}),
        );
        assert_eq!(s.file_groups[0].patterns, ["*.md"]);
    }

    #[test]
    fn threshold_clamped() {
        let s = patched(
            &Settings::default(),
            json!({"fileGroupsCollapseThreshold": 0}),
        );
        assert_eq!(s.file_groups_collapse_threshold, 1);
        let s = patched(
            &Settings::default(),
            json!({"fileGroupsCollapseThreshold": 5000}),
        );
        assert_eq!(s.file_groups_collapse_threshold, 999);
    }

    #[test]
    fn generator_model_per_cli() {
        let mut cur = Settings::default();
        cur.generator_model.claude = "opus".into();
        let s = patched(&cur, json!({"generatorModel": {"codex": "o4"}}));
        assert_eq!(s.generator_model.claude, "opus");
        assert_eq!(s.generator_model.codex, "o4");
        let s = patched(&cur, json!({"generator": "gemini"}));
        assert_eq!(s.generator, CommitGenerator::None);
    }
}

#[test]
fn docker_show_compose_files_defaults_on() {
    assert!(Settings::default().docker_show_compose_files);
    let old: Settings = serde_json::from_value(json!({ "schema": 1 })).unwrap();
    assert!(old.docker_show_compose_files);
}

#[test]
fn docker_show_compose_files_patch_persists() {
    let dir = tempfile::tempdir().unwrap();
    let next = update_settings(
        dir.path(),
        &Settings::default(),
        json!({ "dockerShowComposeFiles": false }),
    )
    .unwrap();
    assert!(!next.docker_show_compose_files);
    assert!(!load_settings(dir.path()).docker_show_compose_files);
}

mod agents {
    use ramuri_core::settings::{update_settings, Settings};
    use serde_json::json;

    fn patched(patch: serde_json::Value) -> Settings {
        let dir = tempfile::tempdir().unwrap();
        update_settings(dir.path(), &Settings::default(), patch).unwrap()
    }

    #[test]
    fn agents_defaults() {
        let s = Settings::default();
        assert!(s.agents_show_cache_timer);
        assert!(!s.ui.agents_hint_dismissed);
    }

    #[test]
    fn agents_show_defaults() {
        let s = Settings::default();
        assert!(s.agents_show_cache_warm);
        assert!(s.agents_show_open);
        assert!(!s.agents_show_desktop);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["agentsShowCacheWarm"], true);
        assert_eq!(json["agentsShowOpen"], true);
        assert_eq!(json["agentsShowDesktop"], false);
        assert!(json.get("agentsKeepFinished").is_none());
        assert!(json.get("agentsKeepMinutes").is_none());
    }

    #[test]
    fn agents_show_patch() {
        assert!(patched(json!({"agentsShowDesktop": true})).agents_show_desktop);
        assert!(!patched(json!({"agentsShowCacheWarm": false})).agents_show_cache_warm);
    }
}

#[test]
fn agents_claude_dirs_default_empty_and_old_file_loads() {
    assert!(Settings::default().agents_claude_dirs.is_empty());
    let dir = tempfile::tempdir().unwrap();
    write_data(
        dir.path(),
        r#"{"agentsKeepFinished":"minutes","agentsKeepMinutes":10}"#,
    );
    let s = load_settings(dir.path());
    assert!(s.agents_claude_dirs.is_empty());
    assert!(s.agents_show_cache_warm && s.agents_show_open && !s.agents_show_desktop);
}

#[test]
fn agents_claude_dirs_trimmed_and_deduped() {
    let dir = tempfile::tempdir().unwrap();
    let home = std::env::var("HOME").unwrap();
    let s = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"agentsClaudeDirs": [
            "  /a/claude2 ", "", "   ", "/a/claude2", "~/x", format!("{home}/x"), "/b"
        ]}),
    )
    .unwrap();
    assert_eq!(s.agents_claude_dirs, vec!["/a/claude2", "~/x", "/b"]);
}

#[test]
fn expand_home_only_expands_leading_tilde_slash() {
    use ramuri_core::settings::expand_home;
    use std::path::{Path, PathBuf};
    let home = Some(Path::new("/h"));
    assert_eq!(expand_home("~/c", home), PathBuf::from("/h/c"));
    assert_eq!(expand_home("~", home), PathBuf::from("/h"));
    assert_eq!(expand_home("/x/~/c", home), PathBuf::from("/x/~/c"));
    assert_eq!(expand_home("~bob/c", home), PathBuf::from("~bob/c"));
    assert_eq!(expand_home("~/c", None), PathBuf::from("~/c"));
}

#[test]
fn sidebar_style_default_list() {
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), "{}");
    assert_eq!(load_settings(dir.path()).sidebar_style, SidebarStyle::List);
    write_data(dir.path(), r#"{"sidebarStyle":"blocks"}"#);
    assert_eq!(
        load_settings(dir.path()).sidebar_style,
        SidebarStyle::Blocks
    );
    write_data(dir.path(), r#"{"sidebarStyle":"cards"}"#);
    assert_eq!(load_settings(dir.path()).sidebar_style, SidebarStyle::List);
    assert_eq!(
        serde_json::to_value(SidebarStyle::Blocks).unwrap(),
        json!("blocks")
    );
}

#[test]
fn bad_pull_mode_keeps_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), r#"{"pullMode":5,"ui":{"sidebarWidth":400}}"#);
    let s = load_settings(dir.path());
    assert_eq!(s.pull_mode, PullMode::Merge);
    assert_eq!(s.ui.sidebar_width, 400);
    assert!(!dir.path().join("settings.json.bak").exists());
}

#[test]
fn bad_editor_kind_keeps_other_settings() {
    for bad in [
        r#"{"kind":"vim"}"#,
        r#"{"kind":"custom"}"#,
        r#""code""#,
        "7",
    ] {
        let dir = tempfile::tempdir().unwrap();
        write_data(
            dir.path(),
            &format!(r#"{{"externalEditor":{bad},"pullMode":"rebase"}}"#),
        );
        let s = load_settings(dir.path());
        assert_eq!(s.external_editor, None, "{bad}");
        assert_eq!(s.pull_mode, PullMode::Rebase, "{bad}");
        assert!(!dir.path().join("settings.json.bak").exists(), "{bad}");
    }
}

#[test]
fn valid_editor_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    write_data(
        dir.path(),
        r#"{"externalEditor":{"kind":"custom","command":"ed {file}"}}"#,
    );
    assert_eq!(
        load_settings(dir.path()).external_editor,
        Some(ExternalEditor::Custom {
            command: "ed {file}".into()
        })
    );
    let dir = tempfile::tempdir().unwrap();
    write_data(
        dir.path(),
        r#"{"externalEditor":{"kind":"known","id":"vscode"}}"#,
    );
    assert_eq!(
        load_settings(dir.path()).external_editor,
        Some(ExternalEditor::Known {
            id: "vscode".into()
        })
    );
}

#[test]
fn agents_codex_dirs_default_empty_and_round_trips() {
    assert!(Settings::default().agents_codex_dirs.is_empty());
    let dir = tempfile::tempdir().unwrap();
    write_data(dir.path(), r#"{"agentsKeepMinutes":10}"#);
    assert!(load_settings(dir.path()).agents_codex_dirs.is_empty());
    let s = update_settings(
        dir.path(),
        &Settings::default(),
        json!({"agentsCodexDirs": [" /a/codex2 ", "", "/a/codex2", "/b"]}),
    )
    .unwrap();
    assert_eq!(s.agents_codex_dirs, vec!["/a/codex2", "/b"]);
    assert_eq!(
        load_settings(dir.path()).agents_codex_dirs,
        vec!["/a/codex2", "/b"]
    );
}
