//! Conflict-marker parsing of a work-tree file.

use std::io;

use serde::{Deserialize, Serialize};

use crate::diff::MAX_LINE_CHARS;
use crate::runtime::QueryCtx;

/// Files larger than this are not parsed.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Which part of a conflict block a line belongs to.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum ConflictRegion {
    /// Outside any conflict block.
    Common,
    /// Our side of a block.
    Ours,
    /// The merge base (diff3 style).
    Base,
    /// Their side of a block.
    Theirs,
    /// A `<<<<<<<`, `|||||||`, `=======` or `>>>>>>>` line.
    Marker,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ConflictLine {
    pub text: String,
    pub region: ConflictRegion,
    /// The text was cut at `MAX_LINE_CHARS` (the UI adds "...").
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ConflictFile {
    pub lines: Vec<ConflictLine>,
    /// The file is over 8 MiB; `lines` is empty.
    pub too_large: bool,
}

/// True when `line` is a 7-char `marker` run followed by a space or the end.
fn is_marker(line: &str, marker: char) -> bool {
    let mut chars = line.chars();
    (0..7).all(|_| chars.next() == Some(marker)) && matches!(chars.next(), None | Some(' '))
}

fn cut(s: &str) -> (String, bool) {
    match s.char_indices().nth(MAX_LINE_CHARS) {
        Some((i, _)) => (s[..i].to_owned(), true),
        None => (s.to_owned(), false),
    }
}

/// Splits `text` into lines tagged by conflict region. An opener with no
/// closing `>>>>>>>` after it leaves itself and the rest `Common`.
pub fn parse_conflict(text: &str) -> Vec<ConflictLine> {
    let raw: Vec<&str> = text.lines().collect();
    let mut out = Vec::with_capacity(raw.len());
    let mut region = ConflictRegion::Common;
    let last_closer = raw.iter().rposition(|l| is_marker(l, '>'));
    for (i, line) in raw.iter().enumerate() {
        let tag = if region == ConflictRegion::Common {
            if is_marker(line, '<') && last_closer.is_some_and(|c| i < c) {
                region = ConflictRegion::Ours;
                ConflictRegion::Marker
            } else {
                ConflictRegion::Common
            }
        } else if is_marker(line, '|') && region == ConflictRegion::Ours {
            region = ConflictRegion::Base;
            ConflictRegion::Marker
        } else if is_marker(line, '=')
            && matches!(region, ConflictRegion::Ours | ConflictRegion::Base)
        {
            region = ConflictRegion::Theirs;
            ConflictRegion::Marker
        } else if is_marker(line, '>') && region != ConflictRegion::Common {
            region = ConflictRegion::Common;
            ConflictRegion::Marker
        } else {
            region
        };
        let (text, truncated) = cut(line);
        out.push(ConflictLine {
            text,
            region: tag,
            truncated,
        });
    }
    out
}

/// Reads and parses the work-tree file `path` (relative to the repo root).
pub fn conflict_file(ctx: &QueryCtx, path: &str) -> io::Result<ConflictFile> {
    let rel = std::path::Path::new(path);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || !crate::repo_path::resolves_inside(ctx.root, rel)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path must be relative to the repository",
        ));
    }
    let full = ctx.root.join(rel);
    if std::fs::metadata(&full)?.len() > MAX_FILE_BYTES {
        return Ok(ConflictFile {
            lines: Vec::new(),
            too_large: true,
        });
    }
    let bytes = std::fs::read(&full)?;
    Ok(ConflictFile {
        lines: parse_conflict(&String::from_utf8_lossy(&bytes)),
        too_large: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regions(text: &str) -> Vec<ConflictRegion> {
        parse_conflict(text).iter().map(|l| l.region).collect()
    }

    #[test]
    fn conflict_parse_basic() {
        use ConflictRegion::*;
        let t = "top\n<<<<<<< HEAD\no1\no2\n=======\nt1\n>>>>>>> feature\nbottom\n";
        assert_eq!(
            regions(t),
            vec![Common, Marker, Ours, Ours, Marker, Theirs, Marker, Common]
        );
        let lines = parse_conflict(t);
        assert_eq!(lines[1].text, "<<<<<<< HEAD");
        assert_eq!(lines[2].text, "o1");
    }

    #[test]
    fn conflict_parse_diff3() {
        use ConflictRegion::*;
        let t = "<<<<<<< HEAD\no\n||||||| base\nb\n=======\nt\n>>>>>>> x\n";
        assert_eq!(
            regions(t),
            vec![Marker, Ours, Marker, Base, Marker, Theirs, Marker]
        );
    }

    #[test]
    fn conflict_parse_unmatched_marker() {
        use ConflictRegion::*;
        let t = "a\n<<<<<<< HEAD\nb\n=======\nc\n";
        assert_eq!(regions(t), vec![Common; 5]);
    }

    #[test]
    fn conflict_parse_equals_outside_markers() {
        use ConflictRegion::*;
        assert_eq!(regions("Title\n=======\ntext\n"), vec![Common; 3]);
    }

    #[test]
    fn marker_needs_space_or_eol() {
        use ConflictRegion::*;
        assert_eq!(regions("<<<<<<<<\nx\n>>>>>>>>\n"), vec![Common; 3]);
    }

    #[test]
    fn long_lines_truncated() {
        let t = format!("{}\n", "x".repeat(1_500));
        let lines = parse_conflict(&t);
        assert_eq!(lines[0].text.chars().count(), 1_000);
        assert!(lines[0].truncated);
    }
}
