//! Docker Compose containers per repo: model and state classification.

pub mod actions;
pub mod cli;
pub mod discover;
pub mod events;
pub mod inspect;
pub mod logs;
pub mod mapping;
pub mod model;
pub mod service;

pub use actions::{
    can_rebuild, container_argv, container_shell_command, group_argv, ContainerAction, GroupAction,
};
pub use cli::{parse_compose_config, ComposeConfig, ContainerStats, DockerCli};
pub use discover::Discovered;
pub use events::{is_relevant, parse_event, DockerEvent, StopMemory};
pub use inspect::{
    container_details, parse_inspect, ContainerDetails, HealthInfo, MountInfo, NetworkInfo,
    PortBinding, RawContainer,
};
pub use logs::{LogRange, LogStreamId, LogTarget};
pub use mapping::{assign_groups, merge_discovered};
pub use model::{
    classify, counts_as_running, group_tone, ComposeGroup, ContainerInfo, ContainerKey,
    ContainerList, ContainerState, GroupTone, RawState,
};
pub use service::{Containers, DockerConfig};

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
