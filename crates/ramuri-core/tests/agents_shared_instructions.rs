//! One instructions file shared by Claude Code and Codex (`AGENTS.md`
//! symlinked to `CLAUDE.md`, or the reverse): either tool's current section
//! counts for both, and Install keeps the one already there.

use std::fs;

use ramuri_core::agents::claude_md::{
    has_either_current, install, install_block, BLOCK, CODEX_BLOCK,
};

#[test]
fn claude_install_keeps_codex_block() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("CLAUDE.md");
    let text = format!("# Mine\n\n{CODEX_BLOCK}\n");
    fs::write(&p, &text).unwrap();
    assert!(has_either_current(&p));
    install(&p).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), text);
}

#[test]
fn codex_install_keeps_claude_block() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("AGENTS.md");
    let text = format!("# Mine\n\n{BLOCK}\n");
    fs::write(&p, &text).unwrap();
    assert!(has_either_current(&p));
    install_block(&p, CODEX_BLOCK).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), text);
}

#[test]
fn either_current_false_without_block_or_for_old_version() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("AGENTS.md");
    assert!(!has_either_current(&p));
    fs::write(&p, "# Mine\n").unwrap();
    assert!(!has_either_current(&p));
    fs::write(&p, "<!-- ramuri:begin v0 -->\nold\n<!-- ramuri:end -->\n").unwrap();
    assert!(!has_either_current(&p));
}
