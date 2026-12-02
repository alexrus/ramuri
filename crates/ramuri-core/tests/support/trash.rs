//! A recording Trash for tests: never touches the real macOS Trash.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ramuri_core::runtime::TrashFn;

/// Moves each path into its own temp dir (never deletes) and records it.
pub struct TestTrash {
    pub dir: tempfile::TempDir,
    pub calls: Arc<Mutex<Vec<PathBuf>>>,
}

impl TestTrash {
    pub fn new() -> TestTrash {
        TestTrash {
            dir: tempfile::tempdir().unwrap(),
            calls: Arc::default(),
        }
    }

    pub fn func(&self) -> TrashFn {
        let dir = self.dir.path().to_path_buf();
        let calls = self.calls.clone();
        Arc::new(move |path: &Path| -> io::Result<()> {
            calls.lock().unwrap().push(path.to_path_buf());
            fs::rename(path, dir.join(path.file_name().unwrap()))
        })
    }

    /// Contents of file `name` moved here, if any.
    pub fn holds(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.path().join(name)).ok()
    }
}

/// A Trash that refuses every call, for tests that must not trash anything.
pub fn no_trash() -> TrashFn {
    Arc::new(|path: &Path| {
        Err(io::Error::other(format!(
            "unexpected trash call: {}",
            path.display()
        )))
    })
}
