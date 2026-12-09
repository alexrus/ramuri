use std::fs;

use ramuri_core::agents::claude_md::{
    has_current, has_current_block, install, install_block, remove, BLOCK, CODEX_BLOCK,
};

const V0: &str = "<!-- ramuri:begin v0 — old -->\nold rule\n<!-- ramuri:end -->";

#[test]
fn install_creates_missing_file() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("claude/CLAUDE.md");
    assert!(!has_current(&p));
    install(&p).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), format!("{BLOCK}\n"));
    assert!(has_current(&p));
    assert!(BLOCK.contains("## Asking the user"));
}

#[test]
fn install_appends_after_blank_line() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, "# Mine\n").unwrap();
    install(&p).unwrap();
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        format!("# Mine\n\n{BLOCK}\n")
    );
    assert!(tmp.path().join("CLAUDE.md.bak").exists());
}

#[test]
fn install_no_trailing_newline() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, "# Mine").unwrap();
    install(&p).unwrap();
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        format!("# Mine\n\n{BLOCK}\n")
    );
}

#[test]
fn reinstall_does_not_duplicate() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, "# Mine\n").unwrap();
    install(&p).unwrap();
    let once = fs::read_to_string(&p).unwrap();
    install(&p).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), once);
}

#[test]
fn replaces_old_version_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, format!("# Top\n\n{V0}\n\n# Bottom\n")).unwrap();
    assert!(!has_current(&p));
    install(&p).unwrap();
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        format!("# Top\n\n{BLOCK}\n\n# Bottom\n")
    );
    assert!(has_current(&p));
}

#[test]
fn remove_restores_original() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, "# Mine\n").unwrap();
    install(&p).unwrap();
    remove(&p).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), "# Mine\n");
    assert!(!has_current(&p));
}

#[test]
fn remove_keeps_text_after_block() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, format!("# Top\n\n{BLOCK}\n\n# Bottom\n")).unwrap();
    remove(&p).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), "# Top\n\n# Bottom\n");
}

#[test]
fn remove_without_block_is_noop() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, "# Mine\n").unwrap();
    remove(&p).unwrap();
    remove(&tmp.path().join("missing.md")).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), "# Mine\n");
    assert!(!tmp.path().join("CLAUDE.md.bak").exists());
    assert!(!tmp.path().join("missing.md").exists());
}

#[test]
fn stray_begin_marker_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, "<!-- ramuri:begin v1 -->\nmine\n").unwrap();
    install(&p).unwrap();
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        format!("<!-- ramuri:begin v1 -->\nmine\n\n{BLOCK}\n")
    );
    assert!(has_current(&p));
}

#[test]
fn install_through_symlink_keeps_link() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("dots-CLAUDE.md");
    fs::write(&target, "# Mine\n").unwrap();
    let link = tmp.path().join("CLAUDE.md");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    install(&link).unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(fs::read_to_string(&target).unwrap().contains(BLOCK));
    assert!(has_current(&link));
}

#[test]
fn has_current_false_for_v0() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    fs::write(&p, format!("{V0}\n")).unwrap();
    assert!(!has_current(&p));
}

#[test]
fn codex_block_installs_into_agents_md() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("AGENTS.md");
    fs::write(&p, "# Mine\n").unwrap();
    assert!(!has_current_block(&p, CODEX_BLOCK));
    install_block(&p, CODEX_BLOCK).unwrap();
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        format!("# Mine\n\n{CODEX_BLOCK}\n")
    );
    assert!(has_current_block(&p, CODEX_BLOCK));
    assert!(!has_current(&p));
    assert!(CODEX_BLOCK.contains("request_user_input"));
    remove(&p).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), "# Mine\n");
}
