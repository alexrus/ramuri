//! Repo activity: pure rule deciding which repos are "active".

pub mod rule;

pub use rule::{
    compute_activity, ActivityInputs, ActivityReason, RepoActivity, DEACTIVATION_GRACE,
};
