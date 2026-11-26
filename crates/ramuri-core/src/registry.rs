//! Repo registry persisted in `registry.json`: which work trees Ramuri tracks.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::persist::{quarantine, read_json, write_json_atomic, LoadOutcome};
use crate::repo_state::{delete_repo_files, REPOS_DIR};

/// File name of the registry inside the persistence dir.
pub const REGISTRY_FILE: &str = "registry.json";
/// Newest registry schema this build understands.
pub const REGISTRY_SCHEMA: u32 = 1;

/// One tracked repo (a work tree; a linked worktree is its own entry).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoInfo {
    pub id: RepoId,
    /// Canonical work-tree root.
    pub root: PathBuf,
    /// Root dir name.
    pub name: String,
    /// SHA of the oldest root commit reachable from HEAD; `None` on an unborn HEAD.
    pub identity: Option<String>,
    /// Main repo this linked worktree hangs under; `None` for a top-level entry.
    #[serde(default)]
    pub parent: Option<RepoId>,
}

/// Why a path passed to [`Registry::add_repos`] was not added.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum SkipReason {
    NotGit,
    Bare,
    AlreadyAdded,
    NotFound,
}

/// A path that was not added, with the reason.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: SkipReason,
}

/// Outcome of [`Registry::add_repos`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct AddResult {
    pub added: Vec<RepoInfo>,
    pub skipped: Vec<Skipped>,
    /// Set when writing `registry.json` failed. The additions still stand in memory
    /// and are written again by the next successful persist.
    pub persist_error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("not a git work tree")]
    NotGit,
    #[error("not the same repository")]
    NotSameRepository,
    #[error("repository already added")]
    AlreadyAdded,
    #[error("unknown repo id {0}")]
    UnknownId(RepoId),
    #[error("registry persistence failed: {0}")]
    Io(#[from] io::Error),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct RegistryData {
    next_id: u64,
    repos: Vec<RepoInfo>,
}

impl Default for RegistryData {
    fn default() -> Self {
        RegistryData {
            next_id: 1,
            repos: Vec::new(),
        }
    }
}

/// Root resolution outcome for one input path.
enum Resolved {
    Root(PathBuf),
    Skip(SkipReason),
}

/// The set of tracked repos, backed by `<dir>/registry.json`.
#[derive(Debug)]
pub struct Registry {
    dir: PathBuf,
    env: ProcEnv,
    data: RegistryData,
}

impl Registry {
    /// Loads `<dir>/registry.json`. A missing file gives an empty registry; a corrupt
    /// file is quarantined to `registry.json.bak` and the registry starts empty.
    pub fn load(dir: &Path, env: ProcEnv) -> Registry {
        let path = dir.join(REGISTRY_FILE);
        let mut data = match read_json::<RegistryData>(&path, REGISTRY_SCHEMA) {
            LoadOutcome::Loaded(d) => d,
            LoadOutcome::Missing => RegistryData::default(),
            LoadOutcome::Corrupt => {
                // Best effort: if the rename fails we still start empty.
                let _ = quarantine(&path);
                RegistryData::default()
            }
        };
        // Never hand out an id that an entry or a leftover `repos/<id>/` dir already uses,
        // even after a reset or with a stale `next_id`.
        let used = data
            .repos
            .iter()
            .map(|r| r.id.0)
            .chain(state_dir_ids(dir))
            .max();
        if let Some(max) = used {
            data.next_id = data.next_id.max(max.saturating_add(1));
        }
        let mut registry = Registry {
            dir: dir.to_path_buf(),
            env,
            data,
        };
        registry.fill_missing_identities();
        registry
    }

    /// Recomputes `identity` for entries added on an unborn HEAD whose root still exists,
    /// so `locate_repo` can check them once they have commits. Persists only on change;
    /// a persist failure is ignored (the values are recomputed on the next load).
    fn fill_missing_identities(&mut self) {
        let mut changed = false;
        for idx in 0..self.data.repos.len() {
            let repo = &self.data.repos[idx];
            if repo.identity.is_some() || !repo.root.is_dir() {
                continue;
            }
            if let Some(identity) = self.identity(&repo.root) {
                self.data.repos[idx].identity = Some(identity);
                changed = true;
            }
        }
        if changed {
            let _ = self.persist();
        }
    }

    /// Adds every path that resolves to a new non-bare work tree, in input order,
    /// and persists once at the end.
    pub fn add_repos(&mut self, paths: &[PathBuf]) -> AddResult {
        let mut added = Vec::new();
        let mut skipped = Vec::new();
        for path in paths {
            let root = match self.resolve_root(path) {
                Resolved::Root(r) => r,
                Resolved::Skip(reason) => {
                    skipped.push(Skipped {
                        path: path.clone(),
                        reason,
                    });
                    continue;
                }
            };
            if self.data.repos.iter().any(|r| r.root == root) {
                skipped.push(Skipped {
                    path: path.clone(),
                    reason: SkipReason::AlreadyAdded,
                });
                continue;
            }
            let id = RepoId(self.data.next_id);
            self.data.next_id += 1;
            let info = RepoInfo {
                id,
                name: dir_name(&root),
                identity: self.identity(&root),
                parent: None,
                root,
            };
            self.data.repos.push(info.clone());
            added.push(info);
        }
        let persist_error = if added.is_empty() {
            None
        } else {
            self.persist().err().map(|e| e.to_string())
        };
        AddResult {
            added,
            skipped,
            persist_error,
        }
    }

    /// Drops the entry and deletes `repos/<id>/` (best effort). Never touches the repo's own
    /// files.
    pub fn remove_repo(&mut self, id: RepoId) -> Result<(), RegistryError> {
        let idx = self.index_of(id)?;
        let removed = self.data.repos.remove(idx);
        if let Err(e) = self.persist() {
            self.data.repos.insert(idx, removed);
            return Err(e.into());
        }
        // Best effort: the entry is gone and persisted, and `next_id` never reuses `id`, so
        // a leftover `repos/<id>/` is harmless.
        let _ = delete_repo_files(&self.dir, id);
        Ok(())
    }

    /// Re-points entry `id` at `new_path`, which must be the same repository
    /// (equal identity; any repo when the stored identity is `None`).
    pub fn locate_repo(&mut self, id: RepoId, new_path: &Path) -> Result<RepoInfo, RegistryError> {
        let idx = self.index_of(id)?;
        let root = match self.resolve_root(new_path) {
            Resolved::Root(r) => r,
            Resolved::Skip(_) => return Err(RegistryError::NotGit),
        };
        if self.data.repos.iter().any(|r| r.id != id && r.root == root) {
            return Err(RegistryError::AlreadyAdded);
        }
        let identity = self.identity(&root);
        let stored = &self.data.repos[idx];
        if stored.identity.is_some() && stored.identity != identity {
            return Err(RegistryError::NotSameRepository);
        }
        let updated = RepoInfo {
            id,
            name: dir_name(&root),
            identity,
            parent: self.data.repos[idx].parent,
            root,
        };
        let previous = std::mem::replace(&mut self.data.repos[idx], updated.clone());
        if let Err(e) = self.persist() {
            self.data.repos[idx] = previous;
            return Err(e.into());
        }
        Ok(updated)
    }

    /// Registers `root` (a linked worktree path reported by git) as a child of `parent`.
    /// An existing entry for the same root is adopted: its `parent` is set, its id kept.
    pub fn add_child(&mut self, root: &Path, parent: RepoId) -> Result<RepoInfo, RegistryError> {
        self.index_of(parent)?;
        let root = fs::canonicalize(root).map_err(|_| RegistryError::NotGit)?;
        if let Some(idx) = self.data.repos.iter().position(|r| r.root == root) {
            let previous = self.data.repos[idx].clone();
            self.data.repos[idx].parent = Some(parent);
            let updated = self.data.repos[idx].clone();
            if let Err(e) = self.persist() {
                self.data.repos[idx] = previous;
                return Err(e.into());
            }
            return Ok(updated);
        }
        let id = RepoId(self.data.next_id);
        let info = RepoInfo {
            id,
            name: dir_name(&root),
            identity: self.identity(&root),
            parent: Some(parent),
            root,
        };
        self.data.next_id += 1;
        self.data.repos.push(info.clone());
        if let Err(e) = self.persist() {
            self.data.repos.pop();
            self.data.next_id -= 1;
            return Err(e.into());
        }
        Ok(info)
    }

    /// Entries whose `parent` is `parent`, in insertion order.
    pub fn children_of(&self, parent: RepoId) -> Vec<RepoInfo> {
        self.data
            .repos
            .iter()
            .filter(|r| r.parent == Some(parent))
            .cloned()
            .collect()
    }

    /// The entry with `id`, if any.
    pub fn get(&self, id: RepoId) -> Option<&RepoInfo> {
        self.data.repos.iter().find(|r| r.id == id)
    }

    /// All entries in insertion order.
    pub fn list_repos(&self) -> Vec<RepoInfo> {
        self.data.repos.clone()
    }

    fn index_of(&self, id: RepoId) -> Result<usize, RegistryError> {
        self.data
            .repos
            .iter()
            .position(|r| r.id == id)
            .ok_or(RegistryError::UnknownId(id))
    }

    fn persist(&self) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        write_json_atomic(&self.dir.join(REGISTRY_FILE), REGISTRY_SCHEMA, &self.data)
    }

    /// Canonicalizes `path`; it resolves only if it is exactly a work-tree root.
    fn resolve_root(&self, path: &Path) -> Resolved {
        let canonical = match fs::canonicalize(path) {
            Ok(p) => p,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Resolved::Skip(SkipReason::NotFound)
            }
            Err(_) => return Resolved::Skip(SkipReason::NotGit),
        };
        let out = match self
            .env
            .git_read(&canonical)
            .args(["rev-parse", "--is-bare-repository", "--show-toplevel"])
            .output()
        {
            Ok(o) => o,
            Err(_) => return Resolved::Skip(SkipReason::NotGit),
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut lines = stdout.lines();
        // In a bare repo `--show-toplevel` fails after `--is-bare-repository` printed "true".
        if lines.next() == Some("true") {
            return Resolved::Skip(SkipReason::Bare);
        }
        if !out.status.success() {
            return Resolved::Skip(SkipReason::NotGit);
        }
        match lines.next().filter(|l| !l.is_empty()) {
            // Canonicalize again: git may report /var where the canonical form is /private/var.
            // Only the root itself counts: a folder inside a repo is not a repo.
            Some(top) => match fs::canonicalize(top) {
                Ok(root) if root == canonical => Resolved::Root(root),
                _ => Resolved::Skip(SkipReason::NotGit),
            },
            None => Resolved::Skip(SkipReason::NotGit),
        }
    }

    /// Oldest root commit reachable from HEAD; `None` on an unborn HEAD or any failure.
    fn identity(&self, root: &Path) -> Option<String> {
        let out = self
            .env
            .git_read(root)
            .args(["rev-list", "--max-parents=0", "HEAD"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        // rev-list prints newest first, so the oldest root commit is the last line.
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .rfind(|l| !l.is_empty())
            .map(str::to_string)
    }
}

fn dir_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned())
}

/// Numeric dir names under `<dir>/repos/`; empty when the dir is missing or unreadable.
fn state_dir_ids(dir: &Path) -> Vec<u64> {
    let Ok(entries) = fs::read_dir(dir.join(REPOS_DIR)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse::<u64>().ok())
        .collect()
}
