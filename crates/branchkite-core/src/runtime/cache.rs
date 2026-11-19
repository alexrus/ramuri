//! Snapshot disk cache: `repos/<id>/snapshot.json`, last good data + scan time.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::RepoId;
use crate::persist::{read_json, write_json_atomic, LoadOutcome};
use crate::repo_state::repo_dir;
use crate::snapshot::RepoData;

/// File name of the cache inside `repos/<id>/`.
pub const SNAPSHOT_FILE: &str = "snapshot.json";
/// Newest snapshot-cache schema this build understands.
pub const SNAPSHOT_SCHEMA: u32 = 1;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CachedRef<'a> {
    data: &'a RepoData,
    #[serde(with = "time::serde::rfc3339")]
    scanned_at: OffsetDateTime,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cached {
    data: RepoData,
    #[serde(with = "time::serde::rfc3339")]
    scanned_at: OffsetDateTime,
}

fn cache_path(dir: &Path, id: RepoId) -> PathBuf {
    repo_dir(dir, id).join(SNAPSHOT_FILE)
}

/// Writes the cache of repo `id` in `dir` atomically, creating `repos/<id>/`.
pub fn save(dir: &Path, id: RepoId, data: &RepoData, scanned_at: OffsetDateTime) -> io::Result<()> {
    let path = cache_path(dir, id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    write_json_atomic(&path, SNAPSHOT_SCHEMA, &CachedRef { data, scanned_at })
}

/// Reads the cache of repo `id` in `dir`. Missing gives `None`; a corrupt file is
/// deleted (best effort) and gives `None`, so the repo shows `FirstLoad`.
pub fn load(dir: &Path, id: RepoId) -> Option<(RepoData, OffsetDateTime)> {
    let path = cache_path(dir, id);
    match read_json::<Cached>(&path, SNAPSHOT_SCHEMA) {
        LoadOutcome::Loaded(c) => Some((c.data, c.scanned_at)),
        LoadOutcome::Missing => None,
        LoadOutcome::Corrupt => {
            let _ = fs::remove_file(&path);
            None
        }
    }
}
