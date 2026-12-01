//! Unified-diff model of one file and its parser (spec 3: file diffs).

mod parse;

use serde::{Deserialize, Serialize};

pub use parse::parse_file_diff;

/// Diffs with more lines than this are replaced by a placeholder unless the
/// caller asks for the full diff.
pub const LARGE_DIFF_LINES: u32 = 5_000;
/// Lines longer than this (in chars) are cut; `DiffLine::truncated` is set.
pub const MAX_LINE_CHARS: usize = 1_000;
/// Bytes of `git diff` output read when the full diff is not asked for; past
/// it git is stopped and the diff reads as `too_large` with `line_count` 0.
/// Sized for `LARGE_DIFF_LINES` lines of `MAX_LINE_CHARS` 4-byte UTF-8 chars
/// (plus prefix and newline), so a diff under the line limit still renders.
pub const DIFF_READ_CAP: usize =
    LARGE_DIFF_LINES as usize * (MAX_LINE_CHARS * 4 + 16) + 64 * 1024;
/// Bytes of `git diff` output read even when the full diff is asked for.
pub const FULL_DIFF_READ_CAP: usize = 50 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum LineKind {
    Context,
    Add,
    Del,
    NoNewline,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    /// Line content without the `+` / `-` / space prefix.
    pub text: String,
    /// The text was cut at `MAX_LINE_CHARS` (the UI adds "…").
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct Hunk {
    /// The `@@ -a,b +c,d @@ ...` line.
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct SubmoduleChange {
    pub old_sha: Option<String>,
    pub new_sha: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct ModeChange {
    pub old: String,
    pub new: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FileDiff {
    /// `None` for an added file.
    pub old_path: Option<String>,
    /// `None` for a deleted file.
    pub new_path: Option<String>,
    /// `A`dded, `D`eleted, `M`odified, `R`enamed, `C`opied, `U`nmerged (a
    /// conflicted path: combined diff, no hunks); `' '` for an empty diff.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub status: char,
    pub binary: bool,
    /// Size in bytes of the new side (the old side when deleted); binary files,
    /// and untracked files too large to read (`too_large` with `line_count` 0).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub binary_size: Option<u64>,
    pub submodule: Option<SubmoduleChange>,
    pub mode_change: Option<ModeChange>,
    pub hunks: Vec<Hunk>,
    /// Context + added + deleted lines.
    pub line_count: u32,
    /// Over `LARGE_DIFF_LINES` and not requested in full: `hunks` is empty.
    /// An untracked file over the listing's read limit is not read at all:
    /// `line_count` is 0 (unknown) and `binary_size` holds its size.
    pub too_large: bool,
}

impl FileDiff {
    pub fn empty() -> FileDiff {
        FileDiff {
            old_path: None,
            new_path: None,
            status: ' ',
            binary: false,
            binary_size: None,
            submodule: None,
            mode_change: None,
            hunks: Vec::new(),
            line_count: 0,
            too_large: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FileDiffResult {
    pub diff: FileDiff,
}

/// Which version of a file the work-tree diff shows.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum DiffSide {
    Unstaged,
    Staged,
    Untracked,
}
