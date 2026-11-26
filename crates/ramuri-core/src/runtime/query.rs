//! Versioned on-demand queries (spec: Snapshot, "Every query runs through
//! the repo's actor and returns the snapshot version it was computed
//! against").
//!
//! A query is a blocking closure over a [`QueryCtx`]. The actor releases it
//! to `spawn_blocking` at once, or parks it while a write's git child runs
//! and releases it when that write ends. Queries never wait for a scan,
//! never take a limiter slot and run in parallel with each other.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tokio::sync::oneshot;

use crate::env::ProcEnv;
use crate::runtime::runner::RunError;
use crate::runtime::watch::RepoDirs;

/// A query result and the snapshot version current when the actor released
/// the query to run.
///
/// `version` means "at least snapshot `version`", not an exact match: a
/// query parked while a write runs is released when the write's git child
/// finishes, before the post-write scan publishes, so its result may already
/// reflect changes that a later snapshot reports.
///
/// On the wire it is `{ version, ...fields of T }`: every query returns a
/// named struct whose fields carry the spec's names (for example
/// `WorktreeFiles { files }` serializes as `{ version, files }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Versioned<T> {
    pub version: u64,
    #[serde(flatten)]
    pub value: T,
}

/// What a query reads the repo with.
///
/// `root` and `git_dir` are both canonical whenever the repo's
/// [`RepoDirs`] resolve (from the actor's last scan, or on demand before
/// the first scan finished). Only when the repo cannot be opened are they
/// the registered root and `root/.git`, unnormalized.
#[derive(Clone, Copy, Debug)]
pub struct QueryCtx<'a> {
    pub env: &'a ProcEnv,
    /// The repo's work-tree root.
    pub root: &'a Path,
    /// The repo's git dir (a linked worktree's own git dir).
    pub git_dir: &'a Path,
}

/// Owned inputs of a released query; [`QueryCtx`] borrows from them.
pub(crate) struct QueryInputs {
    pub env: ProcEnv,
    /// The registered root.
    pub root: PathBuf,
    /// The actor's resolved dirs; `None` resolves them on the blocking pool.
    pub dirs: Option<RepoDirs>,
    pub version: u64,
}

impl QueryInputs {
    /// `(root, git_dir)`: canonical [`RepoDirs`] when they resolve (blocking
    /// gix open when the actor has none), else the root and `root/.git`.
    fn paths(self) -> (ProcEnv, PathBuf, PathBuf) {
        let dirs = self.dirs.or_else(|| {
            gix::open(&self.root)
                .ok()
                .and_then(|repo| RepoDirs::resolve(&self.root, &repo).ok())
        });
        match dirs {
            Some(dirs) => (self.env, dirs.root, dirs.git_dir),
            None => {
                let git_dir = self.root.join(".git");
                (self.env, self.root, git_dir)
            }
        }
    }
}

/// A type-erased query: runs the closure and replies to its caller.
pub(crate) struct QueryJob(Box<dyn FnOnce(QueryInputs) + Send>);

impl std::fmt::Debug for QueryJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QueryJob")
    }
}

impl QueryJob {
    /// Wraps `f`; the receiver gets its versioned result, or
    /// `QueryPanicked` when `f` panics. A job dropped unrun (actor stopped)
    /// closes the receiver.
    pub fn new<T: Send + 'static>(
        f: impl FnOnce(&QueryCtx) -> T + Send + 'static,
    ) -> (QueryJob, oneshot::Receiver<Result<Versioned<T>, RunError>>) {
        let (tx, rx) = oneshot::channel();
        let job = QueryJob(Box::new(move |inputs: QueryInputs| {
            let version = inputs.version;
            let (env, root, git_dir) = inputs.paths();
            let ctx = QueryCtx {
                env: &env,
                root: &root,
                git_dir: &git_dir,
            };
            let result = catch_unwind(AssertUnwindSafe(|| f(&ctx)))
                .map(|value| Versioned { version, value })
                .map_err(|panic| RunError::QueryPanicked(panic_message(&*panic)));
            let _ = tx.send(result);
        }));
        (job, rx)
    }

    /// Runs the query on the blocking pool. The task is detached: a query
    /// still running at shutdown finishes and replies normally.
    pub fn release(self, inputs: QueryInputs) {
        drop(tokio::task::spawn_blocking(move || (self.0)(inputs)));
    }
}

fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "query panicked".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize)]
    struct WorktreeFiles {
        files: Vec<&'static str>,
    }

    #[test]
    fn serializes_flat() {
        let v = Versioned {
            version: 7,
            value: WorktreeFiles { files: vec!["a"] },
        };
        assert_eq!(
            serde_json::to_value(&v).unwrap(),
            serde_json::json!({ "version": 7, "files": ["a"] })
        );
    }
}
