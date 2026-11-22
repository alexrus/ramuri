//! Remote operations: fetch, pull, push and their error types.

pub mod classify;
pub mod error;
pub mod run;

pub use classify::{classify, fetch_failed_remote, message_for};
pub use error::{GitErrorKind, OpError};
pub use run::{run_op, OpKind, OpOpts};
