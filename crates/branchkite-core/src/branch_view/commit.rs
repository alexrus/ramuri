//! Details of one commit: message, authorship and changed files.

use std::ffi::OsStr;
use std::io;

use serde::{Deserialize, Serialize};

use crate::runtime::QueryCtx;

use super::diff_query::diff_base;
use super::git;
use super::groups::FileGroupMatcher;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct CommitFile {
    /// New path for a rename.
    pub path: String,
    pub orig_path: Option<String>,
    /// `A`, `M`, `D`, `R`, `T`.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub status: char,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
    /// Index into `Settings.file_groups`.
    pub group: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct CommitInfo {
    pub sha: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    /// Unix seconds.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub author_time: i64,
    /// Unix seconds.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub committer_time: i64,
    pub subject: String,
    pub body: String,
    /// Changes against the first parent (the empty tree for a root).
    pub files: Vec<CommitFile>,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_owned())
}

/// Details of `sha`. Merge commits list changes against the first parent.
pub fn commit_info(ctx: &QueryCtx, sha: &str, groups: &FileGroupMatcher) -> io::Result<CommitInfo> {
    if sha.is_empty() || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a commit id: {sha}"),
        ));
    }
    let raw = git::read(
        ctx,
        &[
            "show",
            "-s",
            "-z",
            "--no-show-signature",
            "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%ct%x1f%B",
            sha,
        ]
        .map(OsStr::new),
    )?;
    let text = String::from_utf8_lossy(&raw);
    let text = text.trim_end_matches('\0');
    let mut f = text.splitn(7, '\x1f');
    let mut next = || f.next().ok_or_else(|| bad("truncated commit header"));
    let full = next()?.to_owned();
    let parents = next()?.split_whitespace().map(str::to_owned).collect();
    let author_name = next()?.to_owned();
    let author_email = next()?.to_owned();
    let author_time = next()?.parse().map_err(|_| bad("author time"))?;
    let committer_time = next()?.parse().map_err(|_| bad("commit time"))?;
    let message = next()?;
    let subject = message.lines().next().unwrap_or("").trim().to_owned();
    let body = message
        .split_once("\n\n")
        .map_or("", |(_, rest)| rest)
        .trim()
        .to_owned();
    let base = diff_base(ctx, &full)?;
    let diff = git::read(
        ctx,
        &[
            "diff-tree",
            "-r",
            "-z",
            "-M",
            "--raw",
            "--numstat",
            &base,
            &full,
        ]
        .map(OsStr::new),
    )?;
    let mut files = parse_files(&diff);
    for f in &mut files {
        f.group = groups.group_of(&f.path);
    }
    Ok(CommitInfo {
        sha: full,
        parents,
        author_name,
        author_email,
        author_time,
        committer_time,
        subject,
        body,
        files,
    })
}

/// Parses `diff-tree -z --raw --numstat` output: raw records
/// (`:modes shas STATUS NUL path [NUL newpath]`) then numstat records
/// (`added TAB removed TAB path`, or `added TAB removed TAB NUL old NUL new`
/// for a rename).
fn parse_files(raw: &[u8]) -> Vec<CommitFile> {
    let text = String::from_utf8_lossy(raw);
    let mut toks = text.split('\0').filter(|t| !t.is_empty()).peekable();
    let mut files: Vec<CommitFile> = Vec::new();
    while let Some(tok) = toks.next() {
        if tok.starts_with(':') {
            let status = tok.rsplit(' ').next().and_then(|s| s.chars().next());
            let Some(status) = status else { continue };
            let Some(first) = toks.next() else { break };
            let (path, orig_path) = if matches!(status, 'R' | 'C') {
                match toks.next() {
                    Some(new) => (new.to_owned(), Some(first.to_owned())),
                    None => break,
                }
            } else {
                (first.to_owned(), None)
            };
            files.push(CommitFile {
                path,
                orig_path,
                status,
                added: 0,
                removed: 0,
                binary: false,
                group: 0,
            });
        } else {
            let mut p = tok.splitn(3, '\t');
            let (Some(a), Some(r), Some(path)) = (p.next(), p.next(), p.next()) else {
                continue;
            };
            let path = if path.is_empty() {
                // Rename: old and new paths follow as their own records.
                toks.next();
                match toks.next() {
                    Some(new) => new.to_owned(),
                    None => break,
                }
            } else {
                path.to_owned()
            };
            if let Some(file) = files.iter_mut().find(|f| f.path == path) {
                match (a.parse(), r.parse()) {
                    (Ok(a), Ok(r)) => (file.added, file.removed) = (a, r),
                    _ => file.binary = true,
                }
            }
        }
    }
    files
}
