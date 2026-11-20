//! The work tree's changed files (spec: Selection and switching).

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};

use serde::{Deserialize, Serialize};

use crate::branch_view::git;
use crate::branch_view::groups::FileGroupMatcher;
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

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct LineCounts {
    pub added: u32,
    pub removed: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct WorktreeFile {
    /// Relative to the work-tree root; for a rename, the new path.
    pub path: String,
    /// A rename's old path.
    pub orig_path: Option<String>,
    /// Derived single status (drives the switch dialog).
    pub status: FileStatus,
    /// Porcelain v2 index-side char (`.` unchanged, `?` untracked).
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub index_status: char,
    /// Porcelain v2 work-tree-side char (`.` unchanged, `?` untracked).
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub worktree_status: char,
    pub conflicted: bool,
    pub staged_lines: LineCounts,
    pub unstaged_lines: LineCounts,
    pub binary: bool,
    /// Index into `Settings.file_groups`.
    pub group: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct WorktreeFiles {
    pub files: Vec<WorktreeFile>,
}

/// Untracked files above this size are listed but never read.
pub(crate) const MAX_UNTRACKED_READ: u64 = 8 * 1024 * 1024;
/// A NUL in this many leading bytes marks an untracked file binary.
const BINARY_SNIFF: usize = 8_000;

/// Every changed file, untracked ones listed one by one, each path once.
pub fn worktree_files(ctx: &QueryCtx, groups: &FileGroupMatcher) -> io::Result<WorktreeFiles> {
    let status = git::read(
        ctx,
        &[
            OsStr::new("status"),
            OsStr::new("--porcelain=v2"),
            OsStr::new("-z"),
            OsStr::new("--untracked-files=all"),
        ],
    )?;
    let unstaged = numstat(ctx, &[])?;
    let staged = if git::head_exists(ctx)? {
        numstat(ctx, &["--cached"])?
    } else {
        let empty = git::empty_tree(ctx)?;
        numstat(ctx, &["--cached", &empty])?
    };

    let mut files = parse_porcelain_v2(&status);
    for f in &mut files {
        f.group = groups.group_of(&f.path);
        if f.index_status == '?' {
            let (lines, binary) = count_untracked(&ctx.root.join(&f.path));
            f.unstaged_lines = lines;
            f.binary = binary;
            continue;
        }
        if let Some(n) = staged.get(&f.path) {
            f.staged_lines = n.lines;
            f.binary |= n.binary;
        }
        if let Some(n) = unstaged.get(&f.path) {
            f.unstaged_lines = n.lines;
            f.binary |= n.binary;
        }
    }
    Ok(WorktreeFiles { files })
}

struct Numstat {
    lines: LineCounts,
    binary: bool,
}

/// `git diff [extra...] --numstat -z -M`, keyed by (new) path.
fn numstat(ctx: &QueryCtx, extra: &[&str]) -> io::Result<HashMap<String, Numstat>> {
    let mut args: Vec<&OsStr> = vec![OsStr::new("diff")];
    args.extend(extra.iter().map(OsStr::new));
    args.extend(["--numstat", "-z", "-M"].map(OsStr::new));
    let raw = git::read(ctx, &args)?;
    let mut out = HashMap::new();
    let mut records = raw.split(|b| *b == 0).filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        let line = String::from_utf8_lossy(record);
        let mut parts = line.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // A rename has an empty path here, then the old and new paths.
        let path = if path.is_empty() {
            records.next();
            match records.next() {
                Some(new) => String::from_utf8_lossy(new).into_owned(),
                None => continue,
            }
        } else {
            path.to_owned()
        };
        let binary = added == "-" || removed == "-";
        let count = |s: &str| if binary { 0 } else { s.parse().unwrap_or(0) };
        out.insert(
            path,
            Numstat {
                lines: LineCounts {
                    added: count(added),
                    removed: count(removed),
                },
                binary,
            },
        );
    }
    Ok(out)
}

/// Line count of an untracked file and whether it looks binary. Files over
/// [`MAX_UNTRACKED_READ`] (and anything unreadable or not a regular file)
/// are not read: `{0, 0}`, not binary.
fn count_untracked(path: &std::path::Path) -> (LineCounts, bool) {
    let none = (LineCounts::default(), false);
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return none;
    };
    if !meta.is_file() || meta.len() > MAX_UNTRACKED_READ {
        return none;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    if File::open(path)
        .and_then(|f| f.take(MAX_UNTRACKED_READ).read_to_end(&mut bytes))
        .is_err()
    {
        return none;
    }
    if bytes[..bytes.len().min(BINARY_SNIFF)].contains(&0) {
        return (LineCounts::default(), true);
    }
    let newlines = bytes.iter().filter(|b| **b == b'\n').count();
    let partial = bytes.last().is_some_and(|b| *b != b'\n');
    let added = (newlines + usize::from(partial)).min(u32::MAX as usize) as u32;
    (LineCounts { added, removed: 0 }, false)
}

fn parse_porcelain_v2(raw: &[u8]) -> Vec<WorktreeFile> {
    let mut files: Vec<WorktreeFile> = Vec::new();
    let mut records = raw.split(|b| *b == 0).filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        let line = String::from_utf8_lossy(record);
        let (path, orig_path, status) = match line.as_bytes()[0] {
            b'u' => match nth_path(&line, 11) {
                Some(p) => (p.to_owned(), None, FileStatus::Conflicted),
                None => continue,
            },
            b'2' => {
                // The original path is the next record.
                let orig = records
                    .next()
                    .map(|r| String::from_utf8_lossy(r).into_owned());
                match nth_path(&line, 10) {
                    Some(p) => (p.to_owned(), orig, FileStatus::Renamed),
                    None => continue,
                }
            }
            b'1' => match nth_path(&line, 9) {
                Some(p) => (p.to_owned(), None, xy_status(&line)),
                None => continue,
            },
            b'?' => match line.strip_prefix("? ") {
                Some(p) => (p.to_owned(), None, FileStatus::Untracked),
                None => continue,
            },
            _ => continue,
        };
        if files.iter().any(|f| f.path == path) {
            continue;
        }
        let (index_status, worktree_status) = if status == FileStatus::Untracked {
            ('?', '?')
        } else {
            let mut xy = line.split(' ').nth(1).unwrap_or("..").chars();
            (xy.next().unwrap_or('.'), xy.next().unwrap_or('.'))
        };
        files.push(WorktreeFile {
            path,
            orig_path,
            status,
            index_status,
            worktree_status,
            conflicted: status == FileStatus::Conflicted,
            staged_lines: LineCounts::default(),
            unstaged_lines: LineCounts::default(),
            binary: false,
            group: 0,
        });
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
