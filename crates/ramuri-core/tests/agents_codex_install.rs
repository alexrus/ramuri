use std::fs;
use std::path::Path;

use ramuri_core::agents::codex_install::{
    codex_events_dir, hook_command, install, preview, remove, status, CODEX_HOOK_EVENTS,
};
use ramuri_core::agents::install::InstallError;
use ramuri_core::agents::HooksStatus;
use toml_edit::{DocumentMut, Item};

/// Codex config with comments, `notify`, `[features]` and another tool's
/// hook block (Seam) in the middle, followed by more tables.
const SEAM_MIDDLE: &str = r#"# Codex settings
# (edited by hand, keep this comment)

model = "gpt-5-codex"
model_reasoning_effort = "high"   # inline comment
notify = ["/Applications/Seam.app/Contents/MacOS/seam-notify", "--source", "codex"]

[features]
hooks = true

# >>> managed by Seam.app >>> (do not edit by hand)
[[hooks.Stop]]

[[hooks.Stop.hooks]]
type = "command"
command = "/Applications/Seam.app/Contents/MacOS/seam-hook --event stop"
timeout = 10
# <<< managed by Seam.app <<<

[projects."/w/repo"]
trust_level = "trusted"

[tui]
notifications = true
"#;

/// Same shape, but the Seam block is the last table of the file.
const SEAM_LAST: &str = r#"# Codex settings
model = "gpt-5-codex"
notify = ["/Applications/Seam.app/Contents/MacOS/seam-notify", "--source", "codex"]

[features]
hooks = true

# >>> managed by Seam.app >>>
[[hooks.Stop]]
matcher = ""

[[hooks.Stop.hooks]]
type = "command"
command = "/Applications/Seam.app/Contents/MacOS/seam-hook --event stop"
timeout = 10
# <<< managed by Seam.app <<<
"#;

fn setup(text: &str) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("codex/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, text).unwrap();
    let drop_dir = tmp.path().join("events/codex/0123456789abcdef");
    (tmp, config, drop_dir)
}

fn doc(p: &Path) -> DocumentMut {
    fs::read_to_string(p).unwrap().parse().unwrap()
}

/// Commands of every `[[hooks.<event>.hooks]]` entry, in file order.
fn commands(d: &DocumentMut, event: &str) -> Vec<String> {
    let Some(arr) = d
        .get("hooks")
        .and_then(|h| h.get(event))
        .and_then(Item::as_array_of_tables)
    else {
        return Vec::new();
    };
    arr.iter()
        .flat_map(|t| {
            t.get("hooks")
                .and_then(Item::as_array_of_tables)
                .into_iter()
                .flat_map(|a| a.iter())
                .filter_map(|h| h.get("command").and_then(Item::as_str))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn round_trip(original: &str) {
    let (_tmp, config, drop_dir) = setup(original);
    install(&config, &drop_dir).unwrap();
    assert_eq!(status(&config), HooksStatus::Installed);
    assert_ne!(fs::read_to_string(&config).unwrap(), original);
    remove(&config).unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(status(&config), HooksStatus::NotInstalled);
}

#[test]
fn events_dir_hash_is_stable() {
    let a = codex_events_dir(Path::new("/e"), Path::new("/Users/x/.codex"));
    assert_eq!(a, Path::new("/e/codex/1eadc29fb6d5fbbb"));
    let b = codex_events_dir(Path::new("/e"), Path::new("/Users/y/.codex"));
    assert_ne!(a, b);
    let name = b.file_name().unwrap().to_str().unwrap();
    assert_eq!(name.len(), 16);
    assert!(name
        .chars()
        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
    assert_eq!(b.parent().unwrap(), Path::new("/e/codex"));
}

#[test]
fn hook_command_shape() {
    let c = hook_command(Path::new("/tmp/my events/codex/abc"));
    assert_eq!(
        c,
        "d='/tmp/my events/codex/abc'; mkdir -p \"$d\" && t=\"$d/.$$.tmp\" && cat > \"$t\" && mv \"$t\" \"$d/$PPID-$$-$(date +%s).json\"; exit 0 # ramuri-agent-hook v1"
    );
}

#[test]
fn install_then_remove_round_trips() {
    round_trip(SEAM_MIDDLE);
}

#[test]
fn install_then_remove_round_trips_seam_last() {
    round_trip(SEAM_LAST);
}

#[test]
fn round_trips_other_layouts() {
    // No hooks at all, no trailing newline, explicit [hooks] header,
    // trailing comments and blank lines, empty file.
    round_trip("model = \"o3\"\nnotify = [\"x\"]\n");
    round_trip("model = \"o3\"\n\n[features]\nhooks = true");
    round_trip("[hooks]\n\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"say hi\"\n");
    round_trip("a = 1\n\n# trailing comment\n\n\n");
    round_trip("");
    round_trip("a = 1");
    round_trip("a = 1\n# end");
    round_trip("a = 1\n\n# end\n");
    round_trip("# only a comment\n");
    round_trip(&SEAM_MIDDLE.replace('\n', "\r\n"));
    round_trip(&SEAM_LAST.replace('\n', "\r\n"));
    round_trip("a = 1\r\nb = 2");
}

#[test]
fn crlf_file_stays_crlf() {
    let crlf = SEAM_LAST.replace('\n', "\r\n");
    let (_tmp, config, drop_dir) = setup(&crlf);
    install(&config, &drop_dir).unwrap();
    let text = fs::read_to_string(&config).unwrap();
    assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
    assert!(text.starts_with(&crlf));
}

#[test]
fn layout_toml_edit_cannot_keep_is_untouched() {
    let mixed = "a = 1\r\nb = 2\n";
    let (_tmp, config, drop_dir) = setup(mixed);
    assert!(install(&config, &drop_dir).is_err());
    assert_eq!(fs::read_to_string(&config).unwrap(), mixed);
}

#[test]
fn seam_end_comment_stays_before_ramuri_block() {
    let (_tmp, config, drop_dir) = setup(SEAM_LAST);
    install(&config, &drop_dir).unwrap();
    let text = fs::read_to_string(&config).unwrap();
    let end = text.find("# <<< managed by Seam.app <<<").unwrap();
    let ours = text.find("ramuri-agent-hook").unwrap();
    assert!(end < ours, "{text}");
}

#[test]
fn install_keeps_other_hooks() {
    let (_tmp, config, drop_dir) = setup(SEAM_LAST);
    install(&config, &drop_dir).unwrap();
    assert_eq!(status(&config), HooksStatus::Installed);
    let d = doc(&config);
    let stop = commands(&d, "Stop");
    assert_eq!(stop.len(), 2, "{stop:?}");
    assert_eq!(
        stop[0],
        "/Applications/Seam.app/Contents/MacOS/seam-hook --event stop"
    );
    assert_eq!(stop[1], hook_command(&drop_dir));
    for e in CODEX_HOOK_EVENTS {
        assert!(commands(&d, e).contains(&hook_command(&drop_dir)), "{e}");
    }
    let text = fs::read_to_string(&config).unwrap();
    // Everything before Ramuri's first entry is the untouched original.
    assert!(text.starts_with(SEAM_LAST), "{text}");
    assert_eq!(
        d["notify"].as_array().unwrap().len(),
        3,
        "notify must stay as it is"
    );
    // Ramuri's Stop entry: one command hook, timeout 5, no matcher.
    let ours = &d["hooks"]["Stop"]
        .as_array_of_tables()
        .unwrap()
        .get(1)
        .unwrap();
    assert!(ours.get("matcher").is_none());
    let h = ours["hooks"].as_array_of_tables().unwrap();
    assert_eq!(h.len(), 1);
    let h = h.get(0).unwrap();
    assert_eq!(h["type"].as_str(), Some("command"));
    assert_eq!(h["timeout"].as_integer(), Some(5));
}

#[test]
fn install_then_remove_keeps_seam_in_middle_file() {
    let (_tmp, config, drop_dir) = setup(SEAM_MIDDLE);
    install(&config, &drop_dir).unwrap();
    let d = doc(&config);
    assert_eq!(commands(&d, "Stop").len(), 2);
    assert_eq!(
        d["projects"]["/w/repo"]["trust_level"].as_str(),
        Some("trusted")
    );
    assert_eq!(d["tui"]["notifications"].as_bool(), Some(true));
}

#[test]
fn reinstall_is_idempotent() {
    let (_tmp, config, drop_dir) = setup(SEAM_MIDDLE);
    install(&config, &drop_dir).unwrap();
    let once = fs::read_to_string(&config).unwrap();
    install(&config, &drop_dir).unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), once);
    let d = doc(&config);
    let ours = hook_command(&drop_dir);
    for e in CODEX_HOOK_EVENTS {
        let n = commands(&d, e).iter().filter(|c| **c == ours).count();
        assert_eq!(n, 1, "{e}");
    }
    assert_eq!(commands(&d, "Stop").len(), 2);
}

#[test]
fn reinstall_replaces_old_drop_dir_and_version() {
    let (tmp, config, drop_dir) = setup(SEAM_LAST);
    install(&config, &tmp.path().join("old")).unwrap();
    install(&config, &drop_dir).unwrap();
    let d = doc(&config);
    for e in CODEX_HOOK_EVENTS {
        let ramuri: Vec<_> = commands(&d, e)
            .into_iter()
            .filter(|c| c.contains("ramuri-agent-hook"))
            .collect();
        assert_eq!(ramuri, vec![hook_command(&drop_dir)], "{e}");
    }
}

#[test]
fn older_marker_is_outdated() {
    let text = format!(
        "{SEAM_LAST}\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"cat > /x # ramuri-agent-hook v0\"\n"
    );
    let (_tmp, config, drop_dir) = setup(&text);
    assert_eq!(status(&config), HooksStatus::Outdated);
    install(&config, &drop_dir).unwrap();
    assert_eq!(status(&config), HooksStatus::Installed);
    let stop = commands(&doc(&config), "Stop");
    assert!(!stop.iter().any(|c| c.contains("v0")), "{stop:?}");
    remove(&config).unwrap();
    // The Seam closing comment sat before the old entry; it stays.
    assert_eq!(fs::read_to_string(&config).unwrap(), SEAM_LAST);
}

#[test]
fn missing_event_is_outdated() {
    let (_tmp, config, drop_dir) = setup(SEAM_LAST);
    install(&config, &drop_dir).unwrap();
    let mut d = doc(&config);
    d["hooks"].as_table_like_mut().unwrap().remove("Interrupt");
    fs::write(&config, d.to_string()).unwrap();
    assert_eq!(status(&config), HooksStatus::Outdated);
}

#[test]
fn invalid_toml_untouched() {
    let (_tmp, config, drop_dir) = setup("a = [");
    let err = install(&config, &drop_dir).unwrap_err();
    assert!(matches!(err, InstallError::NotToml(_)), "{err:?}");
    assert!(err.to_string().contains("is not valid TOML"));
    assert_eq!(fs::read_to_string(&config).unwrap(), "a = [");
    assert!(matches!(remove(&config), Err(InstallError::NotToml(_))));
    assert_eq!(fs::read_to_string(&config).unwrap(), "a = [");
    assert_eq!(status(&config), HooksStatus::Unreadable);
}

#[test]
fn missing_file_install_creates() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("codex/config.toml");
    let drop_dir = tmp.path().join("events/codex/x");
    install(&config, &drop_dir).unwrap();
    assert_eq!(status(&config), HooksStatus::Installed);
    let text = fs::read_to_string(&config).unwrap();
    assert_eq!(text, preview(&drop_dir));
    let d = doc(&config);
    assert_eq!(d.as_table().len(), 1, "only hooks: {text}");
    for e in CODEX_HOOK_EVENTS {
        assert_eq!(commands(&d, e), vec![hook_command(&drop_dir)], "{e}");
    }
    assert!(!text.contains("[hooks]\n"), "{text}");
    remove(&config).unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), "");
}

#[test]
fn missing_file_status_not_installed() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config.toml");
    assert_eq!(status(&config), HooksStatus::NotInstalled);
    remove(&config).unwrap();
    assert!(!config.exists());
}

#[test]
fn remove_without_ours_leaves_file_alone() {
    let (_tmp, config, _) = setup(SEAM_MIDDLE);
    remove(&config).unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), SEAM_MIDDLE);
    assert!(!config.with_extension("toml.bak").exists());
    assert_eq!(status(&config), HooksStatus::NotInstalled);
}

#[test]
fn preview_is_the_added_toml() {
    let p = preview(Path::new("/d"));
    let d: DocumentMut = p.parse().unwrap();
    for e in CODEX_HOOK_EVENTS {
        assert_eq!(commands(&d, e), vec![hook_command(Path::new("/d"))], "{e}");
    }
    assert!(p.contains("[[hooks.PermissionRequest]]"));
    assert!(p.contains("timeout = 5"));
}

const OLD_CMD: &str = "cat > /x # ramuri-agent-hook v0";

fn remove_gives(input: &str, expected: &str) -> DocumentMut {
    let (_tmp, config, _) = setup(input);
    remove(&config).unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), expected);
    doc(&config)
}

#[test]
fn comment_right_above_removed_entry_keeps_next_header() {
    let input = format!(
        "a = 1\n# note\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"{OLD_CMD}\"\n[tui]\nx = 1\n"
    );
    let d = remove_gives(&input, "a = 1\n# note\n[tui]\nx = 1\n");
    assert_eq!(d["tui"]["x"].as_integer(), Some(1));
    assert!(d.get("x").is_none());
}

#[test]
fn comment_inside_entry_keeps_next_header() {
    let input = format!(
        "[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ncommand = \"a\"\n# mine\n[[hooks.Stop.hooks]]\ncommand = \"{OLD_CMD}\"\n[z]\nk = 1\n"
    );
    let d = remove_gives(
        &input,
        "[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ncommand = \"a\"\n# mine\n[z]\nk = 1\n",
    );
    assert_eq!(d["z"]["k"].as_integer(), Some(1));
    assert_eq!(commands(&d, "Stop"), vec!["a".to_string()]);
}

#[test]
fn comment_above_removed_entry_at_end_keeps_final_newline() {
    let input = format!(
        "a = 1\n# note\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"{OLD_CMD}\"\n"
    );
    remove_gives(&input, "a = 1\n# note\n");
}

#[test]
fn blank_lines_and_comments_around_removed_entry_survive() {
    // Blank line, comment, blank line, then the old entry: only the blank
    // separator line right above the entry goes with it.
    let input = format!(
        "a = 1\n\n# note\n\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ncommand = \"{OLD_CMD}\"\n\n# above tui\n[tui]\nx = 1\n"
    );
    remove_gives(&input, "a = 1\n\n# note\n\n# above tui\n[tui]\nx = 1\n");
}

#[test]
fn reinstall_over_commented_old_entry_then_remove() {
    let input = format!(
        "a = 1\n# note\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"{OLD_CMD}\"\n[tui]\nx = 1\n"
    );
    let (_tmp, config, drop_dir) = setup(&input);
    install(&config, &drop_dir).unwrap();
    assert_eq!(status(&config), HooksStatus::Installed);
    assert_eq!(doc(&config)["tui"]["x"].as_integer(), Some(1));
    remove(&config).unwrap();
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        "a = 1\n# note\n[tui]\nx = 1\n"
    );
}

#[test]
fn round_trips_dotted_and_inline_hooks() {
    round_trip(
        "model = \"o3\"\nhooks.Stop = [{ hooks = [{ type = \"command\", command = \"seam\" }] }]\n",
    );
    round_trip(
        "[hooks]\nStop = [\n  { hooks = [{ type = \"command\", command = \"seam\" }] },\n]\n",
    );
}

#[test]
fn round_trips_hooks_table_with_other_keys() {
    round_trip("[hooks]\nfoo = 1\n\n[tui]\nx = 1\n");
    round_trip("# c\n[hooks]\nfoo = 1\n");
}

#[test]
fn round_trips_comment_at_end_without_newline() {
    round_trip("a = 1\n\n# end without newline");
    round_trip("# only a comment, no newline");
    round_trip(&format!("{SEAM_LAST}# tail"));
}
