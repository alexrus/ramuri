//! BranchKite core: repo registry, snapshots, settings, persistence.

pub mod env;

pub use env::{resolve_login_env, EnvError, ProcEnv};
