//! File diff queries for the work tree, the index and commits.

use std::ffi::OsStr;
use std::io;

use crate::diff::{parse_file_diff, DiffSide, FileDiff, DIFF_READ_CAP, FULL_DIFF_READ_CAP};
use crate::queries::worktree_files::MAX_UNTRACKED_READ;
use crate::runtime::QueryCtx;

use super::git;

/// Flags shared by every diff: no color, no external drivers, renames,
/// textconv, and prefixes / submodule format pinned against user config
/// (`diff.noprefix`, `diff.mnemonicPrefix`, `diff.submodule`).
pub(crate) const COMMON: [&str; 8] = [
    "diff",
    "--no-color",
    "--no-ext-diff",
    "-M",
    "--textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--submodule=short",
];

/// Runs the diff and parses it. Output past the read cap (`DIFF_READ_CAP`, or
/// `FULL_DIFF_READ_CAP` when `full`) stops git: the diff keeps its header
/// (paths, status) and reads as `too_large` with an unknown `line_count` (0).
fn run(ctx: &QueryCtx, args: &[&OsStr], ok_codes: &[i32], full: bool) -> io::Result<FileDiff> {
    // Unquoted paths in headers (only tab, quote, newline, backslash stay escaped).
    let mut all: Vec<&OsStr> = vec![OsStr::new("-c"), OsStr::new("core.quotepath=false")];
    all.extend_from_slice(args);
    let cap = if full {
        FULL_DIFF_READ_CAP
    } else {
        DIFF_READ_CAP
    };
    let out = git::read_capped(ctx, &all, ok_codes, cap)?;
    if !out.truncated {
        return Ok(parse_file_diff(&out.bytes, full));
    }
    let mut diff = parse_file_diff(&out.bytes, false);
    diff.too_large = true;
    diff.hunks.clear();
    diff.line_count = 0;
    Ok(diff)
}

fn os<'a>(v: &'a [&'a str]) -> Vec<&'a OsStr> {
    v.iter().map(OsStr::new).collect()
}

/// Diff of one file in the work tree (`Unstaged`: index to work tree,
/// `Staged`: HEAD to index, `Untracked`: against nothing). A path that no
/// longer exists gives an empty diff, not an error.
pub fn file_diff(
    ctx: &QueryCtx,
    path: &str,
    orig_path: Option<&str>,
    side: DiffSide,
    full: bool,
) -> io::Result<FileDiff> {
    let mut args = os(&COMMON);
    let empty;
    let ok: &[i32] = match side {
        DiffSide::Unstaged => &[],
        DiffSide::Staged => {
            args.push(OsStr::new("--cached"));
            if !git::head_exists(ctx)? {
                empty = git::empty_tree(ctx)?;
                args.push(OsStr::new(&empty));
            }
            &[]
        }
        DiffSide::Untracked => {
            let Ok(meta) = std::fs::symlink_metadata(ctx.root.join(path)) else {
                return Ok(FileDiff::empty());
            };
            if !full && meta.is_file() && meta.len() > MAX_UNTRACKED_READ {
                return Ok(unread_untracked(path, meta.len()));
            }
            args.push(OsStr::new("--no-index"));
            &[1]
        }
    };
    args.push(OsStr::new("--"));
    match side {
        DiffSide::Untracked => args.push(OsStr::new("/dev/null")),
        DiffSide::Staged => args.extend(orig_path.map(OsStr::new)),
        DiffSide::Unstaged => {}
    }
    args.push(OsStr::new(path));
    let mut diff = run(ctx, &args, ok, full)?;
    if diff.binary {
        diff.binary_size = match side {
            DiffSide::Staged => {
                let spec = diff.new_path.as_ref().map(|p| format!(":{p}"));
                let old = diff.old_path.as_ref().map(|p| format!("HEAD:{p}"));
                object_size(ctx, spec.or(old))
            }
            DiffSide::Unstaged => match &diff.new_path {
                Some(p) => file_size(ctx, p),
                None => object_size(ctx, diff.old_path.as_ref().map(|p| format!(":{p}"))),
            },
            DiffSide::Untracked => file_size(ctx, path),
        };
    }
    Ok(diff)
}

/// What a commit is diffed against: its first parent, or the empty tree for
/// a root commit.
pub(super) fn diff_base(ctx: &QueryCtx, sha: &str) -> io::Result<String> {
    let parent_spec = format!("{sha}^1");
    let parent = git::read_allow(
        ctx,
        &os(&["rev-parse", "--verify", "-q", &parent_spec]),
        &[1],
    )?;
    let parent = String::from_utf8_lossy(&parent).trim().to_owned();
    if parent.is_empty() {
        git::empty_tree(ctx)
    } else {
        Ok(parent)
    }
}

/// Diff of one file in a commit against its first parent (the empty tree for
/// a root commit).
pub fn commit_file_diff(
    ctx: &QueryCtx,
    sha: &str,
    path: &str,
    orig_path: Option<&str>,
    full: bool,
) -> io::Result<FileDiff> {
    let base = diff_base(ctx, sha)?;
    let mut args = os(&COMMON);
    args.push(OsStr::new(&base));
    args.push(OsStr::new(sha));
    args.push(OsStr::new("--"));
    args.extend(orig_path.map(OsStr::new));
    args.push(OsStr::new(path));
    let mut diff = run(ctx, &args, &[], full)?;
    if diff.binary {
        diff.binary_size = match &diff.new_path {
            Some(p) => object_size(ctx, Some(format!("{sha}:{p}"))),
            None => object_size(ctx, diff.old_path.as_ref().map(|p| format!("{base}:{p}"))),
        };
    }
    Ok(diff)
}

/// Same rule as the listing: an untracked file this large is not read unless
/// the full diff is asked for. Its line count is unknown (0); the UI shows
/// the size from `binary_size`.
fn unread_untracked(path: &str, size: u64) -> FileDiff {
    FileDiff {
        new_path: Some(path.to_owned()),
        status: 'A',
        binary_size: Some(size),
        too_large: true,
        ..FileDiff::empty()
    }
}

fn file_size(ctx: &QueryCtx, rel: &str) -> Option<u64> {
    std::fs::symlink_metadata(ctx.root.join(rel))
        .ok()
        .map(|m| m.len())
}

/// `git cat-file -s <spec>`; `None` when the object does not exist.
fn object_size(ctx: &QueryCtx, spec: Option<String>) -> Option<u64> {
    let spec = spec?;
    let out = git::read(ctx, &os(&["cat-file", "-s", &spec])).ok()?;
    String::from_utf8_lossy(&out).trim().parse().ok()
}
