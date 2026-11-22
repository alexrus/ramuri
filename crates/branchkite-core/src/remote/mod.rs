//! Remote operations: fetch, pull, push and their error types.

mod api;
pub mod autofetch;
pub mod classify;
pub mod error;
pub mod fetch;
pub mod pull;
pub mod push;
pub mod run;

pub use classify::{classify, fetch_failed_remote, message_for};
pub use error::{GitErrorKind, OpError};
pub(crate) use run::refuse_unmerged;
pub use run::{run_op, OpKind, OpOpts};
