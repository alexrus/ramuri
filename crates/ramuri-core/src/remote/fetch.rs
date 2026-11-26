//! `git fetch --all --prune`.

use crate::runtime::RepoHandle;

use super::push::remote_names;
use super::{fetch_failed_remote, message_for, run_op, GitErrorKind, OpError, OpKind, OpOpts};

/// Fetches every remote, pruning remote-tracking refs that vanished
/// (local branches are never touched). `auto`: started by the timer.
pub async fn fetch(h: &RepoHandle, auto: bool) -> Result<(), OpError> {
    let args = vec![
        "fetch".into(),
        "--all".into(),
        "--prune".into(),
        "--progress".into(),
    ];
    match run_op(
        h,
        OpKind::Fetch,
        args,
        OpOpts {
            auto,
            ..OpOpts::default()
        },
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(mut err) => {
            err.remote = fetch_failed_remote(&err.stderr);
            // git names the failing remote only when it fetched several; with one, that is it.
            if err.remote.is_none() {
                if let Ok(names) = remote_names(h).await {
                    if let [only] = names.as_slice() {
                        err.remote = Some(only.clone());
                    }
                }
            }
            if matches!(err.kind, GitErrorKind::Auth | GitErrorKind::Network) {
                err.message = message_for(err.kind, err.remote.as_deref(), None, &err.stderr);
            }
            Err(err)
        }
    }
}
