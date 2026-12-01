//! Checks that a repo-relative path, with symlinks resolved, stays inside
//! the repository. Callers run their lexical checks (no `..`, not absolute)
//! first; this catches a symlink inside the repo that points outside it.

use std::path::Path;

/// `true` when `root.join(rel)`, with symlinks resolved, is under the
/// canonical `root`. A path that does not exist yet is judged by its deepest
/// existing ancestor, so `link/new.txt` under a link to outside is rejected.
pub(crate) fn resolves_inside(root: &Path, rel: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let mut probe = root.join(rel);
    // Walk up to the deepest ancestor that exists (a dangling symlink counts
    // as existing, and its canonicalize then fails: rejected).
    while std::fs::symlink_metadata(&probe).is_err() {
        if !probe.pop() {
            return false;
        }
    }
    probe
        .canonicalize()
        .is_ok_and(|real| real.starts_with(&root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    struct Fixture {
        _root: tempfile::TempDir,
        _outside: tempfile::TempDir,
        root: std::path::PathBuf,
    }

    /// `root/a.txt`, `root/dir/`, `root/l -> outside/f`, `root/d -> outside/`,
    /// `root/l2 -> root/a.txt`.
    fn fixture() -> Fixture {
        let root_dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = root_dir.path().to_path_buf();
        fs::write(root.join("a.txt"), "a").unwrap();
        fs::create_dir(root.join("dir")).unwrap();
        fs::write(outside.path().join("f"), "f").unwrap();
        symlink(outside.path().join("f"), root.join("l")).unwrap();
        symlink(outside.path(), root.join("d")).unwrap();
        symlink(root.join("a.txt"), root.join("l2")).unwrap();
        Fixture {
            _root: root_dir,
            _outside: outside,
            root,
        }
    }

    #[test]
    fn plain_file_inside() {
        let f = fixture();
        assert!(resolves_inside(&f.root, Path::new("a.txt")));
    }

    #[test]
    fn missing_file_inside() {
        let f = fixture();
        assert!(resolves_inside(&f.root, Path::new("dir/new.txt")));
        assert!(resolves_inside(&f.root, Path::new("nope/deeper/new.txt")));
    }

    #[test]
    fn link_to_outside_file() {
        let f = fixture();
        assert!(!resolves_inside(&f.root, Path::new("l")));
    }

    #[test]
    fn file_under_link_to_outside_dir() {
        let f = fixture();
        assert!(!resolves_inside(&f.root, Path::new("d/f")));
    }

    #[test]
    fn missing_file_under_link_to_outside_dir() {
        let f = fixture();
        assert!(!resolves_inside(&f.root, Path::new("d/new.txt")));
    }

    #[test]
    fn link_to_inside_file() {
        let f = fixture();
        assert!(resolves_inside(&f.root, Path::new("l2")));
    }

    #[test]
    fn root_itself_is_a_symlink() {
        let f = fixture();
        let links = tempfile::tempdir().unwrap();
        let linked_root = links.path().join("repo");
        symlink(&f.root, &linked_root).unwrap();
        assert!(resolves_inside(&linked_root, Path::new("a.txt")));
        assert!(!resolves_inside(&linked_root, Path::new("d/f")));
    }
}
