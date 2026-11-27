//! Filesystem discovery of Docker Compose projects inside a repo.
//!
//! Pure filesystem work, no Docker calls: finds folders holding a compose
//! file so they can be shown before they ever ran.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::cli::ComposeConfig;
use crate::ids::RepoId;

/// Base compose file names, in Compose's lookup order.
pub const BASE_NAMES: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];

/// Override compose file names, in Compose's lookup order.
pub const OVERRIDE_NAMES: [&str; 4] = [
    "compose.override.yaml",
    "compose.override.yml",
    "docker-compose.override.yaml",
    "docker-compose.override.yml",
];

const ENV_NAME: &str = ".env";

/// A folder holding a compose project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDir {
    /// Canonical project folder.
    pub dir: PathBuf,
    /// Base file, then the override file when present; canonical paths.
    pub files: Vec<PathBuf>,
    /// `.env` next to the compose file, when present.
    pub env_file: Option<PathBuf>,
}

/// A discovered project with its resolved config (or the error that stopped it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovered {
    pub repo_id: RepoId,
    /// Canonical project folder.
    pub dir: PathBuf,
    /// Canonical compose files of the project.
    pub files: Vec<PathBuf>,
    pub result: Result<ComposeConfig, String>,
}

/// Modification times of a project's files, then its env file (`None` if missing).
pub type Fingerprint = Vec<Option<SystemTime>>;

/// True for file names that affect a compose project: base, override or `.env`.
pub fn is_compose_related(name: &OsStr) -> bool {
    name == OsStr::new(ENV_NAME)
        || BASE_NAMES.iter().any(|n| name == OsStr::new(n))
        || OVERRIDE_NAMES.iter().any(|n| name == OsStr::new(n))
}

/// Mtimes of `files` then `env_file`; `None` for anything missing.
pub fn fingerprint(p: &ProjectDir) -> Fingerprint {
    p.files
        .iter()
        .chain(p.env_file.iter())
        .map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok())
        .collect()
}

/// Find compose project folders under `root`, sorted by `dir`.
///
/// Honors git ignore rules and skips nested repos (folders with their own
/// `.git`, file or folder). Hidden folders such as `.devcontainer` are searched.
pub fn find_project_dirs(root: &Path) -> Vec<ProjectDir> {
    let Ok(root) = root.canonicalize() else {
        return Vec::new();
    };
    let walk_root = root.clone();
    let walker = ignore::WalkBuilder::new(&root)
        .hidden(false)
        .require_git(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(move |e| {
            if !e.file_type().is_some_and(|t| t.is_dir()) {
                return true;
            }
            if e.file_name() == OsStr::new(".git") {
                return false;
            }
            e.path() == walk_root || !e.path().join(".git").exists()
        })
        .build();

    let mut out: Vec<ProjectDir> = walker
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_dir()))
        .filter_map(|e| project_in(e.path()))
        .collect();
    out.sort_by(|a, b| a.dir.cmp(&b.dir));
    out
}

fn project_in(dir: &Path) -> Option<ProjectDir> {
    let file_in = |names: &[&str]| {
        names
            .iter()
            .map(|n| dir.join(n))
            .find(|p| p.is_file())
            .and_then(|p| p.canonicalize().ok())
    };
    let base = file_in(&BASE_NAMES)?;
    let mut files = vec![base];
    files.extend(file_in(&OVERRIDE_NAMES));
    let env_file = Some(dir.join(ENV_NAME))
        .filter(|p| p.is_file())
        .and_then(|p| p.canonicalize().ok());
    Some(ProjectDir {
        dir: dir.canonicalize().ok()?,
        files,
        env_file,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn touch(root: &Path, rel: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "services: {}\n").unwrap();
    }

    fn dirs(root: &Path) -> Vec<PathBuf> {
        find_project_dirs(root).into_iter().map(|p| p.dir).collect()
    }

    #[test]
    fn finds_root_and_nested_projects() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "compose.yaml");
        touch(t.path(), "infra/db/docker-compose.yml");
        let c = t.path().canonicalize().unwrap();
        assert_eq!(dirs(t.path()), vec![c.clone(), c.join("infra/db")]);
    }

    #[test]
    fn base_lookup_order_and_override() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "docker-compose.yml");
        touch(t.path(), "compose.yaml");
        touch(t.path(), "compose.override.yml");
        let c = t.path().canonicalize().unwrap();
        let found = find_project_dirs(t.path());
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].files,
            vec![c.join("compose.yaml"), c.join("compose.override.yml")]
        );
    }

    #[test]
    fn override_only_is_not_a_project() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "docker-compose.override.yml");
        assert!(find_project_dirs(t.path()).is_empty());
    }

    #[test]
    fn skips_ignored_and_nested_repos() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join(".gitignore"), "node_modules/\n").unwrap();
        touch(t.path(), "node_modules/x/compose.yaml");
        fs::create_dir_all(t.path().join("sub/.git")).unwrap();
        touch(t.path(), "sub/compose.yaml");
        touch(t.path(), "wt/compose.yaml");
        fs::write(t.path().join("wt/.git"), "gitdir: /elsewhere\n").unwrap();
        touch(t.path(), ".devcontainer/compose.yaml");
        let c = t.path().canonicalize().unwrap();
        assert_eq!(dirs(t.path()), vec![c.join(".devcontainer")]);
    }

    #[test]
    fn env_file_and_fingerprint() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "compose.yaml");
        assert_eq!(find_project_dirs(t.path())[0].env_file, None);
        touch(t.path(), ".env");
        let p = find_project_dirs(t.path()).remove(0);
        let c = t.path().canonicalize().unwrap();
        assert_eq!(p.env_file, Some(c.join(".env")));
        let before = fingerprint(&p);
        assert_eq!(before.len(), 2);
        let f = fs::File::options()
            .write(true)
            .open(c.join(".env"))
            .unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(60))
            .unwrap();
        assert_ne!(before, fingerprint(&p));
    }

    #[test]
    fn custom_names_ignored() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "docker-compose.dev.yml");
        assert!(find_project_dirs(t.path()).is_empty());
    }

    #[test]
    fn related_names() {
        assert!(is_compose_related(OsStr::new(".env")));
        assert!(is_compose_related(OsStr::new("compose.override.yml")));
        assert!(!is_compose_related(OsStr::new("docker-compose.dev.yml")));
    }
}
