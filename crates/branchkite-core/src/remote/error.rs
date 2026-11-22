//! Classified errors for remote and merge operations.

use serde::Serialize;

use crate::runtime::RunError;

/// Coarse class of a failed git operation, used by the UI to pick wording.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GitErrorKind {
    /// Credentials missing or refused.
    Auth,
    /// Remote unreachable.
    Network,
    /// Remote refused the update (non-fast-forward, hooks).
    Rejected,
    /// Local changes would be overwritten.
    LocalChanges,
    /// Merge or rebase stopped on conflicts.
    Conflicts,
    /// Local and remote histories diverged.
    Diverged,
    /// Anything else.
    Other,
}

/// A failed remote operation as sent to the frontend.
#[derive(Serialize, Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
#[error("{message}")]
pub struct OpError {
    pub kind: GitErrorKind,
    /// Short human-readable summary.
    pub message: String,
    /// Raw git stderr.
    pub stderr: String,
    /// Remote the operation targeted, when known.
    pub remote: Option<String>,
    /// The git job was cancelled by the user (never sent to the frontend).
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub cancelled: bool,
}

impl OpError {
    /// An `Other` error with only a message.
    pub fn other(message: impl Into<String>) -> OpError {
        OpError {
            kind: GitErrorKind::Other,
            message: message.into(),
            stderr: String::new(),
            remote: None,
            cancelled: false,
        }
    }
}

impl From<RunError> for OpError {
    fn from(err: RunError) -> OpError {
        OpError {
            kind: GitErrorKind::Other,
            message: err.to_string(),
            stderr: String::new(),
            remote: None,
            cancelled: false,
        }
    }
}
