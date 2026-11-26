//! Work-tree scan: staged / unstaged / untracked / conflicted counts and changed paths from
//! `git status --porcelain=v2 -z`, line counts from `git diff-index`
//! `--numstat -z`, and the stash count from the `refs/stash` reflog.
//!
//! All CLI reads go through `ProcEnv::git_read` and never take `index.lock`:
//! `--no-optional-locks` keeps `git status` from writing the refreshed index, and the line
//! counts use the plumbing diff commands because porcelain `git diff` refreshes and writes the
//! index (taking the lock) even with `--no-optional-locks`.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::model::{Head, WorktreeCounts};
use super::scan::{transient, ScanError};
use crate::env::ProcEnv;

/// Counts for the work tree of `root`, leaving out the `exclude` paths (relative to `root`). Lines cover index + work tree vs `HEAD`, from one
/// non-cached `git diff-index`; on an unborn branch (no `HEAD` commit) the same command runs
/// against the empty tree, so nothing is counted twice. Renames are detected (`-M`), so a moved file
/// counts only its edited lines.
pub(super) fn scan_worktree(
    env: &ProcEnv,
    repo: &gix::Repository,
    root: &Path,
    head: &Head,
    exclude: &[PathBuf],
) -> Result<WorktreeCounts, ScanError> {
    // `exclude` holds paths relative to `root`, e.g. nested linked worktrees.
    let mut args: Vec<OsString> = ["status", "--porcelain=v2", "-z", "--untracked-files=all"]
        .map(OsString::from)
        .into();
    if !exclude.is_empty() {
        args.extend(["--", "."].map(OsString::from));
        // `literal`: a folder name with `*`, `?` or `[` must match itself, not as a glob.
        args.extend(exclude.iter().map(|rel| {
            let mut spec = OsString::from(":(exclude,top,literal)");
            spec.push(rel);
            spec
        }));
    }
    let status = run(env, root, &args)?;
    let mut counts = parse_status(&status).map_err(ScanError::Transient)?;

    // Unborn: diff against the empty tree, whose id follows the repo's object format (gix
    // computes it; the crate only enables sha1, so today it is always
    // `4b825dc642cb6eb9a060e54bf8d69288fbee4904`).
    let base = match head {
        Head::Unborn { .. } => repo.object_hash().empty_tree().to_string(),
        _ => "HEAD".to_string(),
    };
    let out = run(
        env,
        root,
        &["diff-index", "-M", "--numstat", "-z", base.as_str()],
    )?;
    let (added, removed) = parse_numstat(&out).map_err(ScanError::Transient)?;
    counts.lines_added = saturate(added);
    counts.lines_removed = saturate(removed);
    Ok(counts)
}

/// Number of entries in the `refs/stash` reflog; 0 when there is no stash. Read with gix;
/// falls back to `git log -g` if gix cannot read the ref or its log.
pub(super) fn stash_count(
    env: &ProcEnv,
    repo: &gix::Repository,
    root: &Path,
) -> Result<u32, ScanError> {
    match stash_count_gix(repo) {
        Some(n) => Ok(n),
        None => {
            let out = run(env, root, &["log", "-g", "--format=%H", "refs/stash"])?;
            let lines = out.split(|b| *b == b'\n').filter(|l| !l.is_empty());
            Ok(saturate(lines.count() as u64))
        }
    }
}

/// `None` when gix fails (the caller falls back to the CLI); `Some(0)` when there is no stash.
fn stash_count_gix(repo: &gix::Repository) -> Option<u32> {
    let Some(r) = repo.try_find_reference("refs/stash").ok()? else {
        return Some(0);
    };
    let mut platform = r.log_iter();
    let Some(entries) = platform.all().ok()? else {
        return Some(0);
    };
    let mut n: u64 = 0;
    for entry in entries {
        entry.ok()?;
        n += 1;
    }
    Some(saturate(n))
}

/// Run a read-only git command; a non-zero exit is a transient scan error.
fn run<S: AsRef<OsStr>>(env: &ProcEnv, root: &Path, args: &[S]) -> Result<Vec<u8>, ScanError> {
    let out = env.git_read(root).args(args).output().map_err(transient)?;
    if !out.status.success() {
        return Err(ScanError::Transient(format!(
            "git {} failed: {}",
            args.first()
                .map(|a| a.as_ref().to_string_lossy())
                .unwrap_or_default(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(out.stdout)
}

fn saturate(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Parse `git status --porcelain=v2 -z` output into the status counts (line counts stay 0).
///
/// - `1 XY sub mH mI mW hH hI path` and `2 XY sub mH mI mW hH hI Xscore path NUL origPath`:
///   staged when X != `.`, unstaged when Y != `.`; a rename is one path (the new one).
/// - `u XY sub m1 m2 m3 mW h1 h2 h3 path`: conflicted.
/// - `? path`: untracked. `! path` (ignored) and `#` headers are skipped.
///
/// `changed_paths` counts distinct paths over all counted entries.
fn parse_status(out: &[u8]) -> Result<WorktreeCounts, String> {
    let mut counts = WorktreeCounts::default();
    let mut paths: HashSet<&[u8]> = HashSet::new();
    let (mut staged, mut unstaged, mut untracked, mut conflicted) = (0u64, 0u64, 0u64, 0u64);

    let mut records = out.split(|b| *b == 0);
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        let bad = || {
            format!(
                "unexpected git status entry: {:?}",
                String::from_utf8_lossy(record)
            )
        };
        match record[0] {
            b'1' | b'2' => {
                // Fields before the path: 8 for `1`, 9 for `2` (extra rename score).
                let fields = if record[0] == b'1' { 8 } else { 9 };
                let mut parts = record.splitn(fields + 1, |b| *b == b' ');
                let xy = parts.nth(1).filter(|xy| xy.len() == 2).ok_or_else(bad)?;
                let path = parts
                    .nth(fields - 2)
                    .filter(|p| !p.is_empty())
                    .ok_or_else(bad)?;
                if record[0] == b'2' {
                    // The original path follows as its own NUL-terminated record.
                    records.next().filter(|p| !p.is_empty()).ok_or_else(bad)?;
                }
                if xy[0] != b'.' {
                    staged += 1;
                }
                if xy[1] != b'.' {
                    unstaged += 1;
                }
                paths.insert(path);
            }
            b'u' => {
                let path = record
                    .splitn(11, |b| *b == b' ')
                    .nth(10)
                    .filter(|p| !p.is_empty())
                    .ok_or_else(bad)?;
                conflicted += 1;
                paths.insert(path);
            }
            b'?' => {
                let path = record.get(2..).filter(|p| !p.is_empty()).ok_or_else(bad)?;
                untracked += 1;
                paths.insert(path);
            }
            b'!' | b'#' => {}
            _ => return Err(bad()),
        }
    }

    counts.staged = saturate(staged);
    counts.unstaged = saturate(unstaged);
    counts.untracked = saturate(untracked);
    counts.conflicted = saturate(conflicted);
    counts.changed_paths = saturate(paths.len() as u64);
    Ok(counts)
}

/// Sum `git diff-index --numstat -z` output into `(added, removed)`. Binary entries (`-`) count 0.
///
/// An entry is `added TAB removed TAB path NUL`; with rename detection it is
/// `added TAB removed TAB NUL old NUL new NUL` (empty path field, then two path records).
fn parse_numstat(out: &[u8]) -> Result<(u64, u64), String> {
    let (mut added, mut removed) = (0u64, 0u64);
    let mut records = out.split(|b| *b == 0);
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        let bad = || {
            format!(
                "unexpected git numstat entry: {:?}",
                String::from_utf8_lossy(record)
            )
        };
        let mut parts = record.splitn(3, |b| *b == b'\t');
        let (Some(a), Some(r), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(bad());
        };
        if path.is_empty() {
            // Rename / copy: skip the old and new path records.
            for _ in 0..2 {
                records.next().filter(|p| !p.is_empty()).ok_or_else(bad)?;
            }
        }
        added = added.saturating_add(count(a).ok_or_else(bad)?);
        removed = removed.saturating_add(count(r).ok_or_else(bad)?);
    }
    Ok((added, removed))
}

/// A numstat count: a decimal number, or `-` for a binary file (0 lines).
fn count(field: &[u8]) -> Option<u64> {
    if field == b"-" {
        return Some(0);
    }
    std::str::from_utf8(field).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{parse_numstat, parse_status};

    const H: &str = "0000000000000000000000000000000000000000";

    fn ordinary(xy: &str, path: &str) -> String {
        format!("1 {xy} N... 100644 100644 100644 {H} {H} {path}\0")
    }

    #[test]
    fn status_ordinary_entries() {
        let out = [
            ordinary("M.", "staged.txt"),
            ordinary(".M", "unstaged.txt"),
            ordinary("MM", "both.txt"),
            ordinary("A.", "added.txt"),
            ordinary(".D", "deleted.txt"),
        ]
        .concat();
        let c = parse_status(out.as_bytes()).unwrap();
        assert_eq!(
            (c.staged, c.unstaged, c.untracked, c.conflicted),
            (3, 3, 0, 0)
        );
        assert_eq!(c.changed_paths, 5);
        assert_eq!((c.lines_added, c.lines_removed), (0, 0));
    }

    #[test]
    fn status_rename_has_two_paths_counts_once() {
        let out = format!(
            "2 RM N... 100644 100644 100644 {H} {H} R100 new name.txt\0old name.txt\0{}",
            ordinary(".M", "other.txt")
        );
        let c = parse_status(out.as_bytes()).unwrap();
        assert_eq!((c.staged, c.unstaged), (1, 2));
        assert_eq!(c.changed_paths, 2);
    }

    #[test]
    fn status_unmerged_entries() {
        let out = format!(
            "u UU N... 100644 100644 100644 100644 {H} {H} {H} conflict file.txt\0\
             u AA N... 000000 100644 100644 100644 {H} {H} {H} both added.txt\0"
        );
        let c = parse_status(out.as_bytes()).unwrap();
        assert_eq!((c.staged, c.unstaged, c.conflicted), (0, 0, 2));
        assert_eq!(c.changed_paths, 2);
    }

    #[test]
    fn status_untracked_and_ignored() {
        let out = "? new.txt\0? dir/other.txt\0! ignored.log\0# branch.oid abc\0";
        let c = parse_status(out.as_bytes()).unwrap();
        assert_eq!((c.untracked, c.staged, c.unstaged), (2, 0, 0));
        assert_eq!(c.changed_paths, 2);
    }

    #[test]
    fn status_spaces_and_non_ascii_paths() {
        let out = format!(
            "{}? dir ă/fișier 1.txt\0{}",
            ordinary(".M", "a b/c d.txt"),
            ordinary("M.", "dir ă/fișier 1.txt")
        );
        let c = parse_status(out.as_bytes()).unwrap();
        assert_eq!((c.staged, c.unstaged, c.untracked), (1, 1, 1));
        // `dir ă/fișier 1.txt` appears twice (tracked entry and untracked: impossible in
        // practice, but it proves paths are compared whole, spaces included).
        assert_eq!(c.changed_paths, 2);
    }

    #[test]
    fn status_empty_and_malformed() {
        assert_eq!(parse_status(b"").unwrap().changed_paths, 0);
        assert!(parse_status(b"1 M.\0").is_err());
        assert!(parse_status(b"x what\0").is_err());
        // A rename missing its original path record.
        let truncated = format!("2 R. N... 100644 100644 100644 {H} {H} R100 new.txt");
        assert!(parse_status(truncated.as_bytes()).is_err());
    }

    #[test]
    fn numstat_plain_binary_and_rename() {
        let out = "3\t1\ta b.txt\0-\t-\tbin.dat\0\
                   2\t0\t\0old ă.txt\0new ș.txt\0\
                   1\t4\tlast.txt\0";
        assert_eq!(parse_numstat(out.as_bytes()).unwrap(), (6, 5));
        assert_eq!(parse_numstat(b"").unwrap(), (0, 0));
    }

    #[test]
    fn numstat_malformed() {
        assert!(parse_numstat(b"x\t1\ta.txt\0").is_err());
        assert!(parse_numstat(b"1\t1\0").is_err());
        assert!(parse_numstat(b"1\t1\t\0only-old.txt\0").is_err());
    }
}
