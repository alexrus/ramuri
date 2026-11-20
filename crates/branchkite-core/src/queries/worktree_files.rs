//! The work tree's changed files (spec: Selection and switching).

use std::io;

use serde::{Deserialize, Serialize};

use crate::runtime::QueryCtx;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct WorktreeFile {
    /// Relative to the work-tree root; for a rename, the new path.
    pub path: String,
    pub status: FileStatus,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct WorktreeFiles {
    pub files: Vec<WorktreeFile>,
}

/// Every changed file, untracked ones listed one by one, each path once.
pub fn worktree_files(ctx: &QueryCtx) -> io::Result<WorktreeFiles> {
    let out = ctx
        .env
        .git_read(ctx.root)
        .args(["status", "--porcelain=v2", "-z", "--untracked-files=all"])
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    Ok(WorktreeFiles {
        files: parse_porcelain_v2(&out.stdout),
    })
}

fn parse_porcelain_v2(raw: &[u8]) -> Vec<WorktreeFile> {
    let mut files: Vec<WorktreeFile> = Vec::new();
    let mut records = raw.split(|b| *b == 0).filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        let line = String::from_utf8_lossy(record);
        let parsed = match line.as_bytes()[0] {
            b'u' => nth_path(&line, 11).map(|p| (p, FileStatus::Conflicted)),
            b'2' => {
                // The original path is the next record.
                records.next();
                nth_path(&line, 10).map(|p| (p, FileStatus::Renamed))
            }
            b'1' => nth_path(&line, 9).map(|p| (p, xy_status(&line))),
            b'?' => line.strip_prefix("? ").map(|p| (p, FileStatus::Untracked)),
            _ => None,
        };
        if let Some((path, status)) = parsed {
            if !files.iter().any(|f| f.path == path) {
                files.push(WorktreeFile {
                    path: path.to_owned(),
                    status,
                });
            }
        }
    }
    files
}

/// The path after `fields - 1` spaces (the path itself may contain spaces).
fn nth_path(line: &str, fields: usize) -> Option<&str> {
    line.splitn(fields, ' ').nth(fields - 1)
}

/// Status of an ordinary (`1`) entry from its two-letter `XY` code.
fn xy_status(line: &str) -> FileStatus {
    let xy = line.split(' ').nth(1).unwrap_or("..");
    if xy.contains('A') {
        FileStatus::Added
    } else if xy.contains('D') {
        FileStatus::Deleted
    } else {
        FileStatus::Modified
    }
}
