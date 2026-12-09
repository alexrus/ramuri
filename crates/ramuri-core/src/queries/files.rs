//! Every browsable file in the work tree: tracked plus untracked, minus ignored.

use std::ffi::OsStr;
use std::io;

use serde::{Deserialize, Serialize};

use crate::branch_view::git;
use crate::runtime::QueryCtx;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct FileListing {
    /// Relative to the work-tree root, `/`-separated, sorted, unique.
    pub paths: Vec<String>,
}

pub fn list_files(ctx: &QueryCtx) -> io::Result<FileListing> {
    let args = ["ls-files", "-co", "--exclude-standard", "-z"].map(OsStr::new);
    let raw = git::read(ctx, &args)?;
    let mut paths: Vec<String> = raw
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect();
    // A conflicted path appears once per index stage.
    paths.sort();
    paths.dedup();
    Ok(FileListing { paths })
}
