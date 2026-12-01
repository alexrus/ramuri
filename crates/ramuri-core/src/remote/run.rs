//! Wrapper over `RepoHandle::run_git` that classifies failures.

use std::ffi::OsString;

use crate::runtime::actor::RepoHandle;
use crate::runtime::{GitOutput, JobKind, RunOpts};

use super::classify::{classify, message_for};
use super::{GitErrorKind, OpError};

/// What a git run is for; drives the job kind and error classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Fetch,
    Pull,
    /// Fast-forward of a non-active branch via fetch.
    PullNonActive,
    Push,
    Merge,
    Other,
}

impl OpKind {
    pub fn job_kind(self) -> JobKind {
        match self {
            OpKind::Fetch => JobKind::Fetch,
            OpKind::Push => JobKind::Push,
            OpKind::Pull | OpKind::PullNonActive => JobKind::Pull,
            OpKind::Merge | OpKind::Other => JobKind::Other,
        }
    }
}

/// Options of [`run_op`].
#[derive(Clone, Debug, Default)]
pub struct OpOpts {
    pub stdin: Option<Vec<u8>>,
    /// Started automatically (auto-fetch).
    pub auto: bool,
    /// Remote the op targets, for messages and [`OpError::remote`].
    pub remote: Option<String>,
    /// Upstream branch, for the `Diverged` message.
    pub upstream: Option<String>,
    pub extra_env: Vec<(OsString, OsString)>,
}

pub(crate) fn run_opts(o: &OpOpts, op: OpKind) -> RunOpts {
    let mut env: Vec<(OsString, OsString)> = vec![("LC_ALL".into(), "C".into())];
    env.extend(o.extra_env.iter().cloned());
    RunOpts {
        kind: op.job_kind(),
        auto: o.auto,
        stdin: o.stdin.clone(),
        env,
        timeout: o.auto.then_some(crate::runtime::tuning::AUTO_FETCH_TIMEOUT),
    }
}

fn other(message: &str, remote: &Option<String>) -> OpError {
    OpError {
        kind: GitErrorKind::Other,
        message: message.to_string(),
        stderr: String::new(),
        remote: remote.clone(),
        cancelled: false,
    }
}

/// Runs git through the repo's write queue; non-zero exits become a
/// classified [`OpError`]. The index is checked for unmerged entries (-> `Conflicts`)
/// only for `Pull`, `Merge` and `Other`; never for `Fetch`, `PullNonActive`, `Push`.
pub async fn run_op(
    h: &RepoHandle,
    op: OpKind,
    args: Vec<OsString>,
    o: OpOpts,
) -> Result<GitOutput, OpError> {
    let (_, done) = h.run_git(args, run_opts(&o, op));
    let out = done.await.map_err(OpError::from)?;
    if out.cancelled {
        return Err(OpError {
            cancelled: true,
            ..other("Cancelled", &o.remote)
        });
    }
    if out.timed_out {
        return Err(other("Timed out", &o.remote));
    }
    if out.exit_code == Some(0) {
        return Ok(out);
    }
    // Only ops that can leave a merge or rebase stopped look at the index: for
    // fetch / push, an index already mid-merge must not turn a network or auth
    // failure into `Conflicts`.
    let unmerged = matches!(op, OpKind::Pull | OpKind::Merge | OpKind::Other)
        && h.query(has_unmerged)
            .await
            .map(|v| v.value)
            // A failed query (e.g. repo removed) only loses the Conflicts hint;
            // the stderr classification still applies.
            .unwrap_or(false);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let kind = classify(op, &stderr, unmerged);
    let mut message = message_for(kind, o.remote.as_deref(), o.upstream.as_deref(), &stderr);
    if message.is_empty() {
        message = exit_message(out.exit_code);
    }
    Err(OpError {
        kind,
        message,
        stderr,
        remote: o.remote,
        cancelled: false,
    })
}

/// Message for a failure with no stderr.
fn exit_message(exit_code: Option<i32>) -> String {
    match exit_code {
        Some(code) => format!("git exited with code {code}"),
        None => "git was terminated".to_string(),
    }
}

/// Refuses (kind `Other`) when the index has unmerged entries, e.g. after
/// a conflicting `stash apply` with no operation in progress: git would
/// fail, and the failure would read as a fresh `Conflicts`.
pub(crate) async fn refuse_unmerged(h: &RepoHandle) -> Result<(), OpError> {
    if h.query(has_unmerged).await?.value {
        return Err(OpError::other("Resolve the conflicts first"));
    }
    Ok(())
}

/// True when the index has unmerged entries.
fn has_unmerged(ctx: &crate::runtime::QueryCtx) -> bool {
    ctx.env
        .git_read(ctx.root)
        .args(["ls-files", "-u", "-z"])
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_message_fallbacks() {
        assert_eq!(exit_message(Some(128)), "git exited with code 128");
        assert_eq!(exit_message(None), "git was terminated");
    }

    #[test]
    fn lc_all_c_set() {
        let o = run_opts(
            &OpOpts {
                auto: true,
                ..OpOpts::default()
            },
            OpKind::Push,
        );
        assert!(o.env.contains(&("LC_ALL".into(), "C".into())));
        assert_eq!(o.kind, JobKind::Push);
        assert!(o.auto);
    }

    #[test]
    fn timeout_only_for_auto() {
        let auto = run_opts(
            &OpOpts {
                auto: true,
                ..OpOpts::default()
            },
            OpKind::Fetch,
        );
        assert_eq!(
            auto.timeout,
            Some(crate::runtime::tuning::AUTO_FETCH_TIMEOUT)
        );
        let manual = run_opts(&OpOpts::default(), OpKind::Fetch);
        assert_eq!(manual.timeout, None);
        let push = run_opts(&OpOpts::default(), OpKind::Push);
        assert_eq!(push.timeout, None);
    }
}
