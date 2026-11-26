//! Finds the generator CLIs on the login-shell `PATH`.

use std::path::PathBuf;

use serde::Serialize;

use crate::env::ProcEnv;

/// Where each generator CLI is; `None` when it is not on `PATH`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GeneratorAvailability {
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub claude: Option<PathBuf>,
    #[cfg_attr(feature = "ts", ts(type = "string | null"))]
    pub codex: Option<PathBuf>,
}

/// Looks up `claude` and `codex` on `env.path` (stats only, runs nothing).
pub fn detect(env: &ProcEnv) -> GeneratorAvailability {
    GeneratorAvailability {
        claude: env.find_executable("claude"),
        codex: env.find_executable("codex"),
    }
}
