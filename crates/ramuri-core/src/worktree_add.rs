//! Pure helpers for creating linked worktrees: target folder, the local
//! exclude line, and the `git worktree add` arguments.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Folder under a main checkout's root that holds the worktrees Ramuri creates.
pub const WORKTREES_DIR: &str = ".worktrees";

/// The line written to `.git/info/exclude` so the worktrees never show as
/// untracked files of the main checkout.
const EXCLUDE_LINE: &str = "/.worktrees/";

/// What a new linked worktree checks out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum NewWorktree {
    /// A new branch `name` started at `from`.
    New { name: String, from: String },
    /// An existing local branch.
    Existing { name: String },
    /// A new local branch `name` tracking `<remote>/<name>`.
    Remote { remote: String, name: String },
}

impl NewWorktree {
    /// The local branch the worktree ends up on.
    pub fn branch(&self) -> &str {
        match self {
            NewWorktree::New { name, .. }
            | NewWorktree::Existing { name }
            | NewWorktree::Remote { name, .. } => name,
        }
    }
}

/// `<main_root>/.worktrees/<last "/"-segment of branch>`, with `-2`, `-3`, …
/// appended while that folder already exists.
pub fn worktree_folder(main_root: &Path, branch: &str) -> PathBuf {
    let dir = main_root.join(WORKTREES_DIR);
    let base = branch.rsplit('/').next().unwrap_or(branch);
    let first = dir.join(base);
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{base}-{n}")))
        .find(|p| !p.exists())
        .expect("some suffix is free")
}

/// Appends `/.worktrees/` to `<main_root>/.git/info/exclude` unless a line
/// already equals it. Does nothing when `.git` is not a directory.
pub fn ensure_excluded(main_root: &Path) -> std::io::Result<()> {
    let git = main_root.join(".git");
    if !git.is_dir() {
        return Ok(());
    }
    let info = git.join("info");
    std::fs::create_dir_all(&info)?;
    let file = info.join("exclude");
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    if text.lines().any(|l| l.trim_end() == EXCLUDE_LINE) {
        return Ok(());
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)?;
    if !text.is_empty() && !text.ends_with('\n') {
        out.write_all(b"\n")?;
    }
    writeln!(out, "{EXCLUDE_LINE}")
}

/// Arguments for `git worktree add` creating `spec` at `path`.
pub fn add_args(spec: &NewWorktree, path: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["worktree".into(), "add".into()];
    match spec {
        NewWorktree::New { name, from } => {
            args.extend(["-b".into(), name.into(), path.into(), from.into()]);
        }
        NewWorktree::Existing { name } => {
            args.extend([path.into(), name.into()]);
        }
        NewWorktree::Remote { remote, name } => {
            args.extend([
                "--track".into(),
                "-b".into(),
                name.into(),
                path.into(),
                format!("{remote}/{name}").into(),
            ]);
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_is_last_segment() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            worktree_folder(d.path(), "fix/login-redirect"),
            d.path().join(".worktrees/login-redirect")
        );
    }

    #[test]
    fn folder_suffix_on_collision() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join(".worktrees/x")).unwrap();
        std::fs::create_dir_all(d.path().join(".worktrees/x-2")).unwrap();
        assert_eq!(
            worktree_folder(d.path(), "fix/x"),
            d.path().join(".worktrees/x-3")
        );
    }

    #[test]
    fn exclude_creates_info_dir() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join(".git")).unwrap();
        ensure_excluded(d.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.path().join(".git/info/exclude")).unwrap(),
            "/.worktrees/\n"
        );
    }

    #[test]
    fn exclude_written_once() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join(".git/info")).unwrap();
        let file = d.path().join(".git/info/exclude");
        std::fs::write(&file, "foo").unwrap();
        ensure_excluded(d.path()).unwrap();
        ensure_excluded(d.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "foo\n/.worktrees/\n"
        );
    }

    #[test]
    fn exclude_skipped_when_git_is_a_file() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
        ensure_excluded(d.path()).unwrap();
        assert!(d.path().join(".git").is_file());
        assert!(!d.path().join("info").exists());
    }

    #[test]
    fn args_per_kind() {
        let p = Path::new("/r/.worktrees/x");
        assert_eq!(
            add_args(
                &NewWorktree::New {
                    name: "fix/x".into(),
                    from: "main".into()
                },
                p
            ),
            ["worktree", "add", "-b", "fix/x", "/r/.worktrees/x", "main"].map(OsString::from)
        );
        assert_eq!(
            add_args(
                &NewWorktree::Existing {
                    name: "fix/x".into()
                },
                p
            ),
            ["worktree", "add", "/r/.worktrees/x", "fix/x"].map(OsString::from)
        );
        assert_eq!(
            add_args(
                &NewWorktree::Remote {
                    remote: "origin".into(),
                    name: "fix/x".into()
                },
                p
            ),
            [
                "worktree",
                "add",
                "--track",
                "-b",
                "fix/x",
                "/r/.worktrees/x",
                "origin/fix/x"
            ]
            .map(OsString::from)
        );
    }

    #[test]
    fn branch_is_name_for_every_kind() {
        let new = NewWorktree::New {
            name: "a".into(),
            from: "main".into(),
        };
        let remote = NewWorktree::Remote {
            remote: "origin".into(),
            name: "c".into(),
        };
        assert_eq!(new.branch(), "a");
        assert_eq!(NewWorktree::Existing { name: "b".into() }.branch(), "b");
        assert_eq!(remote.branch(), "c");
    }
}
