//! Atomic JSON persistence with a `{ "schema": <u32>, "data": … }` envelope.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Result of reading a persisted file.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadOutcome<T> {
    /// The file does not exist.
    Missing,
    /// The file parsed and its schema is supported.
    Loaded(T),
    /// The file is unreadable, not valid JSON, has the wrong shape,
    /// or carries a schema newer than the caller supports.
    Corrupt,
}

#[derive(Serialize)]
struct EnvelopeRef<'a, T> {
    schema: u32,
    data: &'a T,
}

#[derive(Deserialize)]
struct Envelope<T> {
    schema: u32,
    data: T,
}

/// Writes `{ "schema": schema, "data": data }` to `path` atomically:
/// temp file in the same dir, fsync, then rename over the target.
pub fn write_json_atomic<T: Serialize>(path: &Path, schema: u32, data: &T) -> io::Result<()> {
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let json = serde_json::to_vec_pretty(&EnvelopeRef { schema, data })?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&json)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Reads a file written by [`write_json_atomic`].
///
/// `schema` is the newest schema the caller understands; a file with a
/// higher schema is reported as [`LoadOutcome::Corrupt`].
pub fn read_json<T: DeserializeOwned>(path: &Path, schema: u32) -> LoadOutcome<T> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(_) => return LoadOutcome::Corrupt,
    };
    match serde_json::from_slice::<Envelope<T>>(&bytes) {
        Ok(env) if env.schema <= schema => LoadOutcome::Loaded(env.data),
        _ => LoadOutcome::Corrupt,
    }
}

/// Renames `path` to `<name>.bak` in the same dir, replacing any older
/// backup. Returns the backup path.
pub fn quarantine(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let mut bak_name = name.to_os_string();
    bak_name.push(".bak");
    let bak = path.with_file_name(bak_name);
    fs::rename(path, &bak)?;
    Ok(bak)
}
