//! Docker Compose containers per repo: model and state classification.

pub mod inspect;
pub mod mapping;
pub mod model;

pub use inspect::{parse_inspect, PortBinding, RawContainer};
pub use mapping::assign_groups;
pub use model::{
    classify, counts_as_running, group_tone, ComposeGroup, ContainerInfo, ContainerKey,
    ContainerList, ContainerState, GroupTone, RawState,
};

use std::path::PathBuf;

/// Docker service failure; `Display` is the string sent over IPC.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DockerError {
    #[error("Docker is not available")]
    NotAvailable,
    #[error("Unknown container")]
    UnknownContainer,
    #[error("Unknown compose group")]
    UnknownGroup,
    #[error("Compose file missing: {0}")]
    ComposeFileMissing(PathBuf),
    #[error("docker failed{}: {stderr}", code.map(|c| format!(" (exit {c})")).unwrap_or_default())]
    Command { code: Option<i32>, stderr: String },
    #[error("Could not run docker: {0}")]
    Spawn(String),
}
