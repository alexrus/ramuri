//! Optional Codex hooks: each one drops the event JSON into a per-home folder
//! under Ramuri's events folder. Only the user's `<codex home>/config.toml` is
//! touched, and only on Install or Remove. The file is edited with `toml_edit`,
//! so comments, key order, `notify` and other tools' hook blocks stay
//! byte-for-byte as they are; Ramuri's entries are the ones whose command
//! carries the `ramuri-agent-hook` marker.
//!
//! Install appends Ramuri's entries at the very end of the file (after any
//! trailing comments that end with a newline). The text before each Ramuri
//! table header is one of:
//! - `""`: the file was empty, or its last line had no newline (first entry);
//! - `"<trailing>\n"`: `<trailing>` is the text that ended the file (comments
//!   and blank lines after the last table, ending in a newline) followed by
//!   Ramuri's blank separator line (first entry);
//! - `"\n"`: Ramuri's blank separator line.
//!
//! Remove deletes Ramuri's tables and keeps every other byte: the text before
//! a removed header moves in front of the next table (or to the end of the
//! file), minus only a final blank separator line.

use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use toml_edit::{value, ArrayOfTables, DocumentMut, Item, Table, TableLike, Value};

use super::install::{resolve, write_text, InstallError, HOOK_FAMILY, HOOK_MARKER};
use super::HooksStatus;

/// Codex events Ramuri listens to.
pub const CODEX_HOOK_EVENTS: [&str; 8] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "Stop",
    "Interrupt",
];
/// Seconds Codex waits for the hook.
const HOOK_TIMEOUT_SECS: i64 = 5;

/// 64-bit FNV-1a.
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Drop folder for the hooks of one Codex home:
/// `<events_dir>/codex/<FNV-1a 64 of the home path, 16 hex digits>`.
pub fn codex_events_dir(events_dir: &Path, home: &Path) -> PathBuf {
    let h = fnv1a64(home.as_os_str().as_bytes());
    events_dir.join("codex").join(format!("{h:016x}"))
}

/// Shell command that stores stdin as a drop file; always exits 0.
pub fn hook_command(drop_dir: &Path) -> String {
    let d = shell_words::quote(&drop_dir.to_string_lossy()).into_owned();
    format!(
        "d={d}; mkdir -p \"$d\" && t=\"$d/.$$.tmp\" && cat > \"$t\" && mv \"$t\" \"$d/$PPID-$$-$(date +%s).json\"; exit 0 # {HOOK_MARKER}"
    )
}

/// One `[[hooks.<Event>]]` element (no matcher, a single command hook) at
/// document position `pos` (its inner table at `pos + 1`).
fn entry(drop_dir: &Path, pos: isize, prefix: String) -> Table {
    let mut hook = Table::new();
    hook.insert("type", value("command"));
    hook.insert("command", value(hook_command(drop_dir)));
    hook.insert("timeout", value(HOOK_TIMEOUT_SECS));
    hook.set_position(Some(pos + 1));
    hook.decor_mut().set_prefix("");
    let mut hooks = ArrayOfTables::new();
    hooks.push(hook);
    let mut entry = Table::new();
    entry.insert("hooks", Item::ArrayOfTables(hooks));
    entry.set_position(Some(pos));
    entry.decor_mut().set_prefix(prefix);
    entry
}

/// Calls `f` on every table below `table` that is written with its own
/// header (`[a]` or `[[a]]`), in no particular order.
fn for_each_header_table(table: &mut Table, f: &mut dyn FnMut(&mut Table)) {
    for (_, item) in table.iter_mut() {
        match item {
            Item::Table(t) => {
                if !t.is_implicit() && !t.is_dotted() {
                    f(t);
                }
                for_each_header_table(t, f);
            }
            Item::ArrayOfTables(a) => {
                for t in a.iter_mut() {
                    f(t);
                    for_each_header_table(t, f);
                }
            }
            _ => {}
        }
    }
}

fn header_positions(doc: &mut DocumentMut) -> Vec<isize> {
    let mut out = Vec::new();
    for_each_header_table(doc.as_table_mut(), &mut |t| {
        if let Some(p) = t.position() {
            out.push(p);
        }
    });
    out.sort_unstable();
    out
}

fn prefix_of(t: &Table) -> &str {
    t.decor().prefix().and_then(|p| p.as_str()).unwrap_or("")
}

/// Appends Ramuri's entries after everything in `doc`, in event order.
/// `ends_without_newline`: the file's last line has no newline.
fn add_ours(
    doc: &mut DocumentMut,
    drop_dir: &Path,
    ends_without_newline: bool,
    bad: &dyn Fn() -> InstallError,
) -> Result<(), InstallError> {
    let trailing = doc.trailing().as_str().unwrap_or("").to_string();
    let body_empty = {
        let mut body = doc.clone();
        body.set_trailing("");
        body.to_string().is_empty()
    };
    // Trailing text without a final newline stays at the very end, after
    // Ramuri's entries; otherwise it goes before them.
    let move_trailing = trailing.ends_with('\n');
    let first_prefix = if body_empty && !move_trailing {
        String::new()
    } else if move_trailing {
        format!("{trailing}\n")
    } else if ends_without_newline && trailing.is_empty() {
        String::new()
    } else {
        "\n".to_string()
    };
    let mut next = header_positions(doc)
        .last()
        .copied()
        .unwrap_or(0)
        .max(doc.as_table().position().unwrap_or(0))
        + 1;
    let hooks = doc
        .entry("hooks")
        .or_insert_with(|| {
            let mut t = Table::new();
            t.set_implicit(true);
            Item::Table(t)
        })
        .as_table_mut()
        .ok_or_else(bad)?;
    for (i, e) in CODEX_HOOK_EVENTS.iter().enumerate() {
        let prefix = if i == 0 {
            first_prefix.clone()
        } else {
            "\n".to_string()
        };
        let en = entry(drop_dir, next, prefix);
        next += 2;
        match hooks.get_mut(e) {
            None => {
                let mut arr = ArrayOfTables::new();
                arr.push(en);
                hooks.insert(e, Item::ArrayOfTables(arr));
            }
            Some(Item::ArrayOfTables(arr)) => arr.push(en),
            Some(Item::Value(Value::Array(arr))) => arr.push(en.into_inline_table()),
            Some(_) => return Err(bad()),
        }
    }
    if move_trailing {
        doc.set_trailing("");
    }
    Ok(())
}

/// TOML of exactly what Install adds.
pub fn preview(drop_dir: &Path) -> String {
    let mut doc = DocumentMut::new();
    let _ = add_ours(&mut doc, drop_dir, false, &|| {
        io::Error::other("unreachable").into()
    });
    doc.to_string()
}

fn is_ours(command: Option<&str>, needle: &str) -> bool {
    command.is_some_and(|c| c.contains(needle))
}

/// Commands of the inner hooks of one `[[hooks.<Event>]]` element.
fn entry_commands(entry: &dyn TableLike) -> Vec<&str> {
    match entry.get("hooks") {
        Some(Item::ArrayOfTables(a)) => a
            .iter()
            .filter_map(|h| h.get("command").and_then(Item::as_str))
            .collect(),
        Some(Item::Value(Value::Array(a))) => a
            .iter()
            .filter_map(|h| h.as_inline_table()?.get("command")?.as_str())
            .collect(),
        _ => Vec::new(),
    }
}

/// Elements of one `hooks.<Event>` array, whichever way it is written.
fn event_entries(item: &Item) -> Vec<&dyn TableLike> {
    match item {
        Item::ArrayOfTables(a) => a.iter().map(|t| t as &dyn TableLike).collect(),
        Item::Value(Value::Array(a)) => a
            .iter()
            .filter_map(|v| v.as_inline_table().map(|t| t as &dyn TableLike))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn status(config_path: &Path) -> HooksStatus {
    let text = match fs::read_to_string(config_path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return HooksStatus::NotInstalled,
        Err(_) => return HooksStatus::Unreadable,
    };
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return HooksStatus::Unreadable;
    };
    let Some(hooks) = doc.get("hooks").and_then(Item::as_table_like) else {
        return HooksStatus::NotInstalled;
    };
    let has = |item: &Item, needle: &str| {
        event_entries(item)
            .iter()
            .any(|en| entry_commands(*en).iter().any(|c| is_ours(Some(c), needle)))
    };
    let all = CODEX_HOOK_EVENTS
        .iter()
        .all(|e| hooks.get(e).is_some_and(|i| has(i, HOOK_MARKER)));
    if all {
        HooksStatus::Installed
    } else if hooks.iter().any(|(_, i)| has(i, HOOK_FAMILY)) {
        HooksStatus::Outdated
    } else {
        HooksStatus::NotInstalled
    }
}

/// `prefix` (whole lines before a table header) without a final blank
/// separator line; any other text is kept as it is, ending in its newline.
fn without_separator(prefix: &str) -> &str {
    let lf = prefix.replace("\r\n", "\n");
    if lf == "\n" || lf.ends_with("\n\n") {
        prefix
            .strip_suffix("\r\n")
            .or_else(|| prefix.strip_suffix('\n'))
            .unwrap_or(prefix)
    } else {
        prefix
    }
}

/// What a removed table carried before its header (minus the one newline
/// that ends the line before it), with the table's position.
type Kept = Vec<(isize, String)>;

fn keep_prefix(t: &Table, kept: &mut Kept) {
    let prefix = prefix_of(t);
    let text = without_separator(prefix);
    if let (Some(pos), false) = (t.position(), text.is_empty()) {
        kept.push((pos, text.to_string()));
    }
}

/// Deletes Ramuri's hooks from one `[[hooks.<Event>]]` element.
/// Returns (changed, element now empty).
fn strip_entry(entry: &mut dyn TableLike, kept: &mut Kept) -> (bool, bool) {
    match entry.get_mut("hooks") {
        Some(Item::ArrayOfTables(inner)) => {
            let mut changed = false;
            let mut i = 0;
            while i < inner.len() {
                let ours = inner
                    .get(i)
                    .is_some_and(|h| is_ours(h.get("command").and_then(Item::as_str), HOOK_FAMILY));
                if ours {
                    keep_prefix(&inner.remove(i), kept);
                    changed = true;
                } else {
                    i += 1;
                }
            }
            (changed, changed && inner.is_empty())
        }
        Some(Item::Value(Value::Array(inner))) => {
            let n = inner.len();
            inner.retain(|h| {
                !is_ours(
                    h.as_inline_table()
                        .and_then(|t| t.get("command"))
                        .and_then(Value::as_str),
                    HOOK_FAMILY,
                )
            });
            let changed = inner.len() != n;
            (changed, changed && inner.is_empty())
        }
        _ => (false, false),
    }
}

#[derive(Default)]
struct Stripped {
    changed: bool,
    /// Ramuri's entries closed a file whose last line had no newline.
    ends_without_newline: bool,
}

/// Delete our entries; drop what that leaves empty. Comments that sat before
/// a removed table move to the next table, or to the end of the file.
fn strip_ours(doc: &mut DocumentMut) -> Stripped {
    let mut kept = Kept::new();
    // Removed `[[hooks.<Event>]]` element with the lowest position.
    let mut first: Option<(isize, bool)> = None;
    let Some(hooks) = doc.get_mut("hooks").and_then(Item::as_table_like_mut) else {
        return Stripped::default();
    };
    let mut changed = false;
    let mut emptied = Vec::new();
    for (name, item) in hooks.iter_mut() {
        let mut touched = false;
        match item {
            Item::ArrayOfTables(arr) => {
                let mut i = 0;
                while i < arr.len() {
                    let (ch, empty) = arr
                        .get_mut(i)
                        .map(|t| strip_entry(t, &mut kept))
                        .unwrap_or_default();
                    touched |= ch;
                    if empty {
                        let t = arr.remove(i);
                        if let Some(pos) = t.position() {
                            if first.is_none_or(|(p, _)| pos < p) {
                                first = Some((pos, prefix_of(&t).is_empty()));
                            }
                        }
                        keep_prefix(&t, &mut kept);
                    } else {
                        i += 1;
                    }
                }
                if touched && arr.is_empty() {
                    emptied.push(name.get().to_string());
                }
            }
            Item::Value(Value::Array(arr)) => {
                let mut i = 0;
                while i < arr.len() {
                    let (ch, empty) = arr
                        .get_mut(i)
                        .and_then(Value::as_inline_table_mut)
                        .map(|t| strip_entry(t, &mut kept))
                        .unwrap_or_default();
                    touched |= ch;
                    if empty {
                        arr.remove(i);
                    } else {
                        i += 1;
                    }
                }
                if touched && arr.is_empty() {
                    emptied.push(name.get().to_string());
                }
            }
            _ => {}
        }
        changed |= touched;
    }
    for name in emptied {
        hooks.remove(&name);
    }
    if !changed {
        return Stripped::default();
    }
    let drop_hooks = hooks.is_empty()
        && doc
            .get("hooks")
            .is_some_and(|h| h.as_table().is_some_and(Table::is_implicit));
    if drop_hooks {
        doc.remove("hooks");
    }
    let positions = header_positions(doc);
    restore_kept(doc, &positions, kept);
    let ends_without_newline = first.is_some_and(|(pos, empty_prefix)| {
        empty_prefix
            && !positions.iter().any(|p| *p > pos)
            && doc.trailing().as_str().unwrap_or("").is_empty()
    });
    Stripped {
        changed,
        ends_without_newline,
    }
}

/// Puts text kept from removed tables in front of the next table still in
/// the file, or at its end when none follows.
fn restore_kept(doc: &mut DocumentMut, positions: &[isize], mut kept: Kept) {
    if kept.is_empty() {
        return;
    }
    kept.sort_by_key(|(p, _)| *p);
    let mut trailing = String::new();
    let mut to_table: Vec<(isize, String)> = Vec::new();
    for (pos, text) in kept {
        match positions.iter().find(|p| **p > pos) {
            Some(target) => match to_table.iter_mut().find(|(p, _)| p == target) {
                Some((_, s)) => s.push_str(&text),
                None => to_table.push((*target, text)),
            },
            None => trailing.push_str(&text),
        }
    }
    for_each_header_table(doc.as_table_mut(), &mut |t| {
        let Some(pos) = t.position() else { return };
        if let Some((_, text)) = to_table.iter().find(|(p, _)| *p == pos) {
            let new = format!("{text}{}", prefix_of(t));
            t.decor_mut().set_prefix(new);
        }
    });
    if !trailing.is_empty() {
        let new = format!("{trailing}{}", doc.trailing().as_str().unwrap_or(""));
        doc.set_trailing(new);
    }
}

/// Line endings and final newline of the file on disk, which `toml_edit`
/// does not keep by itself.
#[derive(Clone, Copy)]
struct Layout {
    crlf: bool,
    ends_without_newline: bool,
}

impl Layout {
    fn of(text: &str) -> Self {
        let lf = text.matches('\n').count();
        Layout {
            crlf: lf > 0 && text.matches("\r\n").count() == lf,
            ends_without_newline: !text.is_empty() && !text.ends_with('\n'),
        }
    }

    fn render(self, doc: &DocumentMut) -> String {
        let mut text = doc.to_string();
        if self.ends_without_newline && text.ends_with('\n') {
            text.pop();
            if text.ends_with('\r') {
                text.pop();
            }
        }
        if self.crlf {
            text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        text
    }
}

/// Reads and parses `target`; `None` when it does not exist. Fails, leaving
/// the file alone, when it is not TOML or when writing it back as parsed
/// would change any byte.
fn load(target: &Path) -> Result<Option<(String, DocumentMut, Layout)>, InstallError> {
    let text = match fs::read_to_string(target) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return Err(InstallError::NotToml(target.display().to_string()));
    };
    let layout = Layout::of(&text);
    if layout.render(&doc) != text {
        return Err(io::Error::other(format!(
            "{} has a layout Ramuri cannot keep byte for byte, so Ramuri left it unchanged",
            target.display()
        ))
        .into());
    }
    Ok(Some((text, doc, layout)))
}

pub fn install(config_path: &Path, drop_dir: &Path) -> Result<(), InstallError> {
    let (target, via_link) = resolve(config_path)?;
    if via_link && !target.parent().is_some_and(Path::is_dir) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("target folder of {} does not exist", config_path.display()),
        )
        .into());
    }
    let loaded = load(&target)?;
    let had_file = loaded.is_some();
    let (original, mut doc, layout) = loaded.unwrap_or_else(|| {
        (
            String::new(),
            DocumentMut::new(),
            Layout {
                crlf: false,
                ends_without_newline: false,
            },
        )
    });
    let stripped = strip_ours(&mut doc);
    let ends_without_newline = if stripped.changed {
        stripped.ends_without_newline
    } else {
        layout.ends_without_newline
    };
    let bad = || InstallError::NotToml(target.display().to_string());
    add_ours(&mut doc, drop_dir, ends_without_newline, &bad)?;
    let text = Layout {
        ends_without_newline: false,
        ..layout
    }
    .render(&doc);
    if had_file && text == original {
        return Ok(());
    }
    write_text(&target, had_file, &text)
}

pub fn remove(config_path: &Path) -> Result<(), InstallError> {
    let (target, _) = resolve(config_path)?;
    let Some((_, mut doc, layout)) = load(&target)? else {
        return Ok(());
    };
    let stripped = strip_ours(&mut doc);
    if stripped.changed {
        let text = Layout {
            ends_without_newline: stripped.ends_without_newline,
            ..layout
        }
        .render(&doc);
        write_text(&target, true, &text)?;
    }
    Ok(())
}
