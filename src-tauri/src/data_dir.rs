//! Where the app keeps its data: `<parent>/Ramuri/`, moved once from the
//! folder used before the rename (`<parent>/BranchKite/`).

use std::fs;
use std::path::{Path, PathBuf};

/// Data folder name.
pub const NEW_NAME: &str = "Ramuri";
/// Data folder name before the product was renamed.
pub const OLD_NAME: &str = "BranchKite";

/// Returns `parent/Ramuri`. If it does not exist yet and `parent/BranchKite`
/// is a folder, renames that folder first. A failed rename is logged and the
/// old folder is left as it is; nothing is ever deleted or created here.
pub fn resolve(parent: &Path) -> PathBuf {
    let new = parent.join(NEW_NAME);
    let old = parent.join(OLD_NAME);
    if !new.exists() && old.is_dir() {
        if let Err(err) = fs::rename(&old, &new) {
            eprintln!("Ramuri: data folder migration failed: {err}");
        }
    }
    new
}
