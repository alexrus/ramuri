//! Linked worktrees of a main checkout, from `git worktree list --porcelain -z`.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::model::{Head, LinkedWorktree};
use super::scan::{transient, ScanError};
use crate::env::ProcEnv;

/// Linked worktrees of the main checkout at `root`, in the order git prints them. A linked
/// checkout itself lists nothing (the UI shows linked worktrees under the main one only).
pub(super) fn list_linked_worktrees(
    env: &ProcEnv,
    repo: &gix::Repository,
    root: &Path,
) -> Result<Vec<LinkedWorktree>, ScanError> {
    if repo.git_dir() != repo.common_dir() {
        return Ok(Vec::new());
    }
    let out = env
        .git_read(root)
        .args(["worktree", "list", "--porcelain", "-z"])
        .output()
        .map_err(transient)?;
    if !out.status.success() {
        return Err(ScanError::Transient(format!(
            "git worktree failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(parse_worktree_list(&out.stdout))
}

/// Parse porcelain `-z` output: NUL-terminated attribute records, entries separated by an
/// empty record. The first entry is the main checkout and is skipped, as is any entry with
/// neither a branch nor a detached HEAD (e.g. bare), and a detached entry at the null OID
/// (`git worktree add` mid-checkout).
pub(super) fn parse_worktree_list(out: &[u8]) -> Vec<LinkedWorktree> {
    let mut entries: Vec<Vec<&[u8]>> = vec![Vec::new()];
    for record in out.split(|b| *b == 0) {
        if record.is_empty() {
            if entries.last().is_some_and(|e| !e.is_empty()) {
                entries.push(Vec::new());
            }
        } else if let Some(last) = entries.last_mut() {
            last.push(record);
        }
    }
    entries
        .iter()
        .skip(1)
        .filter_map(|e| parse_entry(e))
        .collect()
}

fn parse_entry(records: &[&[u8]]) -> Option<LinkedWorktree> {
    let mut path: Option<PathBuf> = None;
    let mut sha: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut detached = false;
    let (mut prunable, mut locked) = (false, false);
    for record in records {
        // Path bytes are kept as-is (macOS and Linux paths need not be UTF-8).
        if let Some(raw) = record.strip_prefix(b"worktree ") {
            path = Some(PathBuf::from(OsStr::from_bytes(raw)));
            continue;
        }
        let text = String::from_utf8_lossy(record);
        let (key, value) = match text.split_once(' ') {
            Some((k, v)) => (k, Some(v)),
            None => (text.as_ref(), None),
        };
        match (key, value) {
            ("HEAD", Some(v)) => sha = Some(v.to_string()),
            ("branch", Some(v)) => {
                branch = Some(v.strip_prefix("refs/heads/").unwrap_or(v).to_string());
            }
            ("detached", _) => detached = true,
            ("prunable", _) => prunable = true,
            ("locked", _) => locked = true,
            _ => {}
        }
    }
    let head = match (branch, detached, sha) {
        (Some(name), _, _) => Head::Branch { name },
        // `git worktree add` writes the null OID first: skip the half-written entry.
        (None, true, Some(sha)) if sha.bytes().all(|b| b == b'0') => return None,
        (None, true, Some(sha)) => Head::Detached { sha },
        _ => return None,
    };
    let printed = path?;
    let root = printed.canonicalize().unwrap_or(printed);
    Some(LinkedWorktree {
        root,
        head,
        prunable,
        locked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn parses_branch_detached_prunable_locked() {
        let out = format!(
            "worktree /nonexistent/main\0HEAD {SHA}\0branch refs/heads/main\0\0\
             worktree /nonexistent/a\0HEAD {SHA}\0branch refs/heads/fa\0locked\0\0\
             worktree /nonexistent/b\0HEAD {SHA}\0detached\0prunable gitdir file points to non-existent location\0\0\
             worktree /nonexistent/c\0HEAD {SHA}\0branch refs/heads/feat/c\0locked in use\0prunable\0\0"
        );
        let list = parse_worktree_list(out.as_bytes());
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].root, PathBuf::from("/nonexistent/a"));
        assert_eq!(list[0].head, Head::Branch { name: "fa".into() });
        assert!(list[0].locked && !list[0].prunable);
        assert_eq!(list[1].head, Head::Detached { sha: SHA.into() });
        assert!(list[1].prunable && !list[1].locked);
        assert_eq!(
            list[2].head,
            Head::Branch {
                name: "feat/c".into()
            }
        );
        assert!(list[2].locked && list[2].prunable);
    }

    #[test]
    fn entry_without_head_is_skipped() {
        let out = format!(
            "worktree /nonexistent/main\0HEAD {SHA}\0branch refs/heads/main\0\0\
             worktree /nonexistent/bare\0\0"
        );
        assert!(parse_worktree_list(out.as_bytes()).is_empty());
    }

    /// `git worktree add` first writes the null OID to the new HEAD (and locks the entry
    /// "initializing"); that half-written entry is not a worktree yet.
    #[test]
    fn half_written_entry_with_null_head_is_skipped() {
        let null = "0".repeat(40);
        let out = format!(
            "worktree /nonexistent/main\0HEAD {SHA}\0branch refs/heads/main\0\0\
             worktree /nonexistent/new\0HEAD {null}\0detached\0locked initializing\0\0\
             worktree /nonexistent/d\0HEAD {SHA}\0detached\0\0"
        );
        let list = parse_worktree_list(out.as_bytes());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].root, PathBuf::from("/nonexistent/d"));
        assert_eq!(list[0].head, Head::Detached { sha: SHA.into() });
    }
}
