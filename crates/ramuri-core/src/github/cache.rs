//! Per-repo GitHub status cache: `repos/<id>/github.json`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::model::{GitHubRepoStatus, RepoSlug};
use crate::ids::RepoId;
use crate::persist::{quarantine, read_json, write_json_atomic, LoadOutcome};
use crate::repo_state::repo_dir;

/// File name inside `repos/<id>/`.
pub const GITHUB_FILE: &str = "github.json";
/// Newest schema this build understands.
pub const GITHUB_SCHEMA: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CachedStatus {
    pub owner: String,
    pub name: String,
    pub status: GitHubRepoStatus,
}

fn cache_path(dir: &Path, id: RepoId) -> PathBuf {
    repo_dir(dir, id).join(GITHUB_FILE)
}

/// Writes the status of repo `id` atomically, creating `repos/<id>/`.
pub fn save(dir: &Path, id: RepoId, slug: &RepoSlug, status: &GitHubRepoStatus) -> io::Result<()> {
    let path = cache_path(dir, id);
    fs::create_dir_all(repo_dir(dir, id))?;
    let cached = CachedStatus {
        owner: slug.owner.clone(),
        name: slug.name.clone(),
        status: status.clone(),
    };
    write_json_atomic(&path, GITHUB_SCHEMA, &cached)
}

/// Reads the cache. A corrupt file is quarantined to `github.json.bak`.
pub fn load(dir: &Path, id: RepoId) -> Option<CachedStatus> {
    let path = cache_path(dir, id);
    match read_json::<CachedStatus>(&path, GITHUB_SCHEMA) {
        LoadOutcome::Loaded(c) => Some(c),
        LoadOutcome::Missing => None,
        LoadOutcome::Corrupt => {
            if let Err(e) = quarantine(&path) {
                eprintln!("Ramuri: could not quarantine {}: {e}", path.display());
            }
            None
        }
    }
}

/// The cached status as stale, or `None` when `origin` is absent or differs
/// (ignoring case) from the cached `owner/name`. The caller then runs
/// `apply_merged` against the current tips.
pub fn restore(cached: CachedStatus, origin: Option<&RepoSlug>) -> Option<GitHubRepoStatus> {
    let origin = origin?;
    if !origin.owner.eq_ignore_ascii_case(&cached.owner)
        || !origin.name.eq_ignore_ascii_case(&cached.name)
    {
        return None;
    }
    let mut status = cached.status;
    status.stale = true;
    Some(status)
}
