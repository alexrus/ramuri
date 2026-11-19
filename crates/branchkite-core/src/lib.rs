//! BranchKite core: repo registry, snapshots, settings, persistence.

pub mod env;
pub mod persist;
pub mod settings;

pub use env::{resolve_login_env, EnvError, ProcEnv};
pub use persist::{quarantine, read_json, write_json_atomic, LoadOutcome};
pub use settings::{load_settings, update_settings, Settings, SettingsError, UiSettings};
