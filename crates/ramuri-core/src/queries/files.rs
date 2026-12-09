//! Every browsable file in the work tree: tracked plus untracked, minus ignored.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::branch_view::git;
use crate::runtime::QueryCtx;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FileListing {
    /// Relative to the work-tree root, `/`-separated, sorted, unique.
    pub paths: Vec<String>,
}

pub fn list_files(ctx: &QueryCtx) -> io::Result<FileListing> {
    let args = ["ls-files", "-co", "--exclude-standard", "-z"].map(OsStr::new);
    let raw = git::read(ctx, &args)?;
    let mut paths: Vec<String> = raw
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect();
    // A conflicted path appears once per index stage.
    paths.sort();
    paths.dedup();
    Ok(FileListing { paths })
}

const MAX_BYTES: u64 = 1024 * 1024;
const BINARY_PROBE: usize = 8 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum FileContent {
    Text { text: String },
    NotUtf8 { size: u64 },
    Binary { size: u64 },
    TooLarge { size: u64 },
    Missing,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum MarkKind {
    Added,
    Modified,
    Deleted,
}

/// 1-based lines of the file on disk. `Deleted` has `count: 0` and `start`
/// is the line after which lines were removed (0 = before line 1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GutterMark {
    pub kind: MarkKind,
    pub start: u32,
    pub count: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct LastCommit {
    /// Short sha.
    pub sha: String,
    pub subject: String,
    pub author: String,
    /// ISO-8601.
    pub time: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FileView {
    pub content: FileContent,
    /// `None` only for `Missing`.
    pub stamp: Option<String>,
    pub marks: Vec<GutterMark>,
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "path escapes the work tree",
    )
}

/// Absolute path of `path` inside the work tree; refuses absolute paths, `..`,
/// the `.git` directory and symlinks that leave the root.
pub(crate) fn resolve_in_root(ctx: &QueryCtx, path: &str) -> io::Result<PathBuf> {
    let rel = Path::new(path);
    if rel.is_absolute() || rel.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(denied());
    }
    // Case-insensitive: `.GIT` is the same directory on a default macOS volume.
    let first = rel.components().find(|c| !matches!(c, Component::CurDir));
    if matches!(first, Some(Component::Normal(n)) if n.eq_ignore_ascii_case(".git")) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "path is inside .git",
        ));
    }
    let root = ctx.root.canonicalize()?;
    let full = root.join(rel);
    let canon = match full.canonicalize() {
        Ok(p) => p,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // Deleted file or directory: canonicalize the nearest existing ancestor.
            let mut anc = full.as_path();
            let canon = loop {
                let Some(parent) = anc.parent() else {
                    return Err(e);
                };
                anc = parent;
                match anc.canonicalize() {
                    Ok(c) => break c,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            };
            canon.join(full.strip_prefix(anc).expect("ancestor of full"))
        }
        Err(e) => return Err(e),
    };
    if canon.starts_with(&root) {
        Ok(canon)
    } else {
        Err(denied())
    }
}

/// Changes when the file's length or mtime does.
pub(crate) fn stamp_of(meta: &std::fs::Metadata) -> String {
    let ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("{}:{ns}", meta.len())
}

pub(crate) fn parse_marks(unified0: &str) -> Vec<GutterMark> {
    // "-3,2" / "+5" -> (start, count); an omitted count means 1.
    fn range(s: &str) -> Option<(u32, u32)> {
        let s = s.get(1..)?;
        match s.split_once(',') {
            Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    }
    unified0
        .lines()
        .filter_map(|l| {
            let mut it = l.strip_prefix("@@ ")?.split(' ');
            let (_, old) = range(it.next()?)?;
            let (start, new) = range(it.next()?)?;
            let kind = match (old, new) {
                (0, _) => MarkKind::Added,
                (_, 0) => MarkKind::Deleted,
                _ => MarkKind::Modified,
            };
            Some(GutterMark {
                kind,
                start,
                count: new,
            })
        })
        .collect()
}

fn read_content(full: &Path, meta: &std::fs::Metadata) -> io::Result<FileContent> {
    let size = meta.len();
    if size > MAX_BYTES {
        return Ok(FileContent::TooLarge { size });
    }
    let mut bytes = Vec::with_capacity(size as usize);
    std::fs::File::open(full)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes[..bytes.len().min(BINARY_PROBE)].contains(&0) {
        return Ok(FileContent::Binary { size });
    }
    Ok(match String::from_utf8(bytes) {
        Ok(text) => FileContent::Text { text },
        Err(_) => FileContent::NotUtf8 { size },
    })
}

pub fn file_view(ctx: &QueryCtx, path: &str) -> io::Result<FileView> {
    let full = resolve_in_root(ctx, path)?;
    let (content, stamp) = match std::fs::metadata(&full) {
        Ok(meta) => (read_content(&full, &meta)?, Some(stamp_of(&meta))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (FileContent::Missing, None),
        Err(e) => return Err(e),
    };
    let born = git::head_exists(ctx)?;
    let marks = if born && matches!(content, FileContent::Text { .. }) {
        let args = ["diff", "HEAD", "-U0", "--no-color", "--"].map(OsStr::new);
        let out = git::read(ctx, &[&args[..], &[OsStr::new(path)]].concat())?;
        parse_marks(&String::from_utf8_lossy(&out))
    } else {
        Vec::new()
    };
    Ok(FileView {
        content,
        stamp,
        marks,
    })
}

/// Last commit touching `path`; `None` when untracked or HEAD is unborn.
pub fn last_commit_for_path(ctx: &QueryCtx, path: &str) -> io::Result<Option<LastCommit>> {
    resolve_in_root(ctx, path)?;
    if !git::head_exists(ctx)? {
        return Ok(None);
    }
    let args = ["log", "-1", "--format=%h%x00%s%x00%an%x00%aI", "--"].map(OsStr::new);
    let out = git::read(ctx, &[&args[..], &[OsStr::new(path)]].concat())?;
    let out = String::from_utf8_lossy(&out);
    let mut f = out.trim_end().split('\0');
    Ok(match (f.next(), f.next(), f.next(), f.next()) {
        (Some(sha), Some(subject), Some(author), Some(time)) => Some(LastCommit {
            sha: sha.into(),
            subject: subject.into(),
            author: author.into(),
            time: time.into(),
        }),
        _ => None,
    })
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum WriteOutcome {
    Saved {
        stamp: String,
    },
    /// The disk changed since the view; `stamp` is the current one (`None`: file gone).
    Conflict {
        stamp: Option<String>,
    },
}

/// Overwrites an existing file in place, only if its stamp is still `expected_stamp`.
/// Never creates a file.
pub fn write_file(
    ctx: &QueryCtx,
    path: &str,
    text: &str,
    expected_stamp: &str,
) -> io::Result<WriteOutcome> {
    let full = resolve_in_root(ctx, path)?;
    let meta = match std::fs::metadata(&full) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(WriteOutcome::Conflict { stamp: None })
        }
        Err(e) => return Err(e),
    };
    if meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is a directory",
        ));
    }
    let current = stamp_of(&meta);
    if current != expected_stamp {
        return Ok(WriteOutcome::Conflict {
            stamp: Some(current),
        });
    }
    // In place: keeps permissions and hard links. Not atomic.
    std::fs::write(&full, text)?;
    Ok(WriteOutcome::Saved {
        stamp: stamp_of(&std::fs::metadata(&full)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_marks_kinds_and_omitted_counts() {
        let d =
            "@@ -2 +2 @@\n-a\n+b\n@@ -4,0 +5 @@\n+n\n@@ -3,2 +2,0 @@\n-x\n-y\n@@ -1,0 +1,3 @@\n";
        let m = |kind, start, count| GutterMark { kind, start, count };
        assert_eq!(
            parse_marks(d),
            vec![
                m(MarkKind::Modified, 2, 1),
                m(MarkKind::Added, 5, 1),
                m(MarkKind::Deleted, 2, 0),
                m(MarkKind::Added, 1, 3),
            ]
        );
    }
}
