//! The "Asking the user" section Ramuri adds to `<claude dir>/CLAUDE.md`
//! together with its hooks: Claude then asks through a tool, which Ramuri
//! shows as waiting. Only the text between the markers is ever touched.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::Path;

use super::install::{resolve, write_text, InstallError};

const BEGIN: &str = "<!-- ramuri:begin";
const END: &str = "<!-- ramuri:end -->";

/// The section Install writes (current version).
pub const BLOCK: &str = "<!-- ramuri:begin v1 — managed by Ramuri, removed on Remove -->
## Asking the user

When you need a decision, approval or answer from the user, ask it with the AskUserQuestion tool (or the `ask` field of `wrap_up` in the Claude desktop app). Never end a turn with a question written only as plain text: Ramuri shows the session as waiting only when the question goes through a tool.
<!-- ramuri:end -->";

/// The section Install writes into a Codex home's `AGENTS.md`.
pub const CODEX_BLOCK: &str = "<!-- ramuri:begin v1 — managed by Ramuri, removed on Remove -->
## Asking the user

When you need a decision, approval or answer from the user, ask it with the request_user_input tool when it is available. Never end a turn with a question written only as plain text: Ramuri shows the session as waiting only when the question goes through a tool.
<!-- ramuri:end -->";

/// Byte range of the first complete begin…end pair (any version); of several
/// begin markers before one end marker, the last one opens the block, so a
/// stray begin marker is never swallowed.
fn find_block(text: &str) -> Option<Range<usize>> {
    let mut from = 0;
    while let Some(i) = text[from..].find(END) {
        let end = from + i;
        if let Some(start) = text[from..end].rfind(BEGIN) {
            return Some(from + start..end + END.len());
        }
        from = end + END.len();
    }
    None
}

/// Text of `target`, `None` when it does not exist.
fn load(target: &Path) -> Result<Option<String>, InstallError> {
    match fs::read_to_string(target) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The current Claude section is in the file at `path`.
pub fn has_current(path: &Path) -> bool {
    has_current_block(path, BLOCK)
}

/// `block` is the Ramuri section of the file at `path`.
pub fn has_current_block(path: &Path, block: &str) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    find_block(&text).is_some_and(|r| &text[r] == block)
}

/// The current Claude or Codex section is in the file at `path`: one file
/// may serve both tools (`AGENTS.md` symlinked to `CLAUDE.md`), and either
/// section asks through a tool.
pub fn has_either_current(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    find_block(&text).is_some_and(|r| is_current(&text[r]))
}

fn is_current(section: &str) -> bool {
    section == BLOCK || section == CODEX_BLOCK
}

/// Writes the current Claude section; see [`install_block`].
pub fn install(path: &Path) -> Result<(), InstallError> {
    install_block(path, BLOCK)
}

/// Replaces any Ramuri section with `block`, or appends it after a blank
/// line; creates the file when missing. Writes only on change. A current
/// Claude or Codex section is kept as it is (see [`has_either_current`]), so
/// a file shared by both tools is not rewritten by each Install in turn.
pub fn install_block(path: &Path, block: &str) -> Result<(), InstallError> {
    let (target, _) = resolve(path)?;
    let old = load(&target)?;
    let text = old.as_deref().unwrap_or_default();
    let new = match find_block(text) {
        Some(r) if is_current(&text[r.clone()]) => return Ok(()),
        Some(r) => format!("{}{block}{}", &text[..r.start], &text[r.end..]),
        None if text.is_empty() => format!("{block}\n"),
        None => {
            let sep = if text.ends_with("\n\n") {
                ""
            } else if text.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            };
            format!("{text}{sep}{block}\n")
        }
    };
    if old.as_deref() == Some(new.as_str()) {
        return Ok(());
    }
    write_text(&target, old.is_some(), &new)
}

/// Removes the Ramuri section, with the blank line before it and its line
/// break; a file without one is left untouched.
pub fn remove(path: &Path) -> Result<(), InstallError> {
    let (target, _) = resolve(path)?;
    let Some(text) = load(&target)? else {
        return Ok(());
    };
    let Some(r) = find_block(&text) else {
        return Ok(());
    };
    let start = if text[..r.start].ends_with("\n\n") {
        r.start - 1
    } else {
        r.start
    };
    let end = if text[r.end..].starts_with('\n') {
        r.end + 1
    } else {
        r.end
    };
    let new = format!("{}{}", &text[..start], &text[end..]);
    write_text(&target, true, &new)
}
