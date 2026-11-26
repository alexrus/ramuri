//! External editor: finds the known editors and launches one on a file.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::env::ProcEnv;
use crate::settings::ExternalEditor;

/// A built-in editor: its CLI name on `PATH` equals its id.
pub struct EditorSpec {
    pub id: &'static str,
    pub name: &'static str,
    /// CLI inside the app bundle, relative to an applications dir.
    pub bundle_cli: &'static str,
}

pub const KNOWN_EDITORS: &[EditorSpec] = &[
    EditorSpec {
        id: "code",
        name: "VS Code",
        bundle_cli: "Visual Studio Code.app/Contents/Resources/app/bin/code",
    },
    EditorSpec {
        id: "cursor",
        name: "Cursor",
        bundle_cli: "Cursor.app/Contents/Resources/app/bin/cursor",
    },
    EditorSpec {
        id: "zed",
        name: "Zed",
        bundle_cli: "Zed.app/Contents/MacOS/cli",
    },
    EditorSpec {
        id: "subl",
        name: "Sublime Text",
        bundle_cli: "Sublime Text.app/Contents/SharedSupport/bin/subl",
    },
];

/// A known editor and whether it was found on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct KnownEditor {
    pub id: String,
    pub name: String,
    pub found: bool,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EditorError {
    #[error("No external editor set")]
    NotSet,
    /// The editor's display name (or the command for a custom editor).
    #[error("Couldn't open {0}")]
    NotFound(String),
    #[error("{0}")]
    Spawn(String),
}

/// The applications dirs searched in production: `/Applications`, `~/Applications`.
pub fn default_app_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    dirs
}

fn resolve_spec(env: &ProcEnv, app_dirs: &[PathBuf], spec: &EditorSpec) -> Option<PathBuf> {
    env.find_executable(spec.id).or_else(|| {
        app_dirs
            .iter()
            .map(|d| d.join(spec.bundle_cli))
            .find(|p| p.is_file())
    })
}

/// The CLI of the known editor `id`, if installed.
pub fn resolve_known(env: &ProcEnv, app_dirs: &[PathBuf], id: &str) -> Option<PathBuf> {
    let spec = KNOWN_EDITORS.iter().find(|s| s.id == id)?;
    resolve_spec(env, app_dirs, spec)
}

/// Each known editor with its CLI: on `env.path` first, then the app bundle
/// under each of `app_dirs`. Stats only, runs nothing.
pub fn detect_with(env: &ProcEnv, app_dirs: &[PathBuf]) -> Vec<(KnownEditor, Option<PathBuf>)> {
    KNOWN_EDITORS
        .iter()
        .map(|spec| {
            let resolved = resolve_spec(env, app_dirs, spec);
            let editor = KnownEditor {
                id: spec.id.into(),
                name: spec.name.into(),
                found: resolved.is_some(),
            };
            (editor, resolved)
        })
        .collect()
}

/// The command line that opens `abs_file`. `resolved` is the known editor's CLI.
pub fn editor_argv(
    editor: &ExternalEditor,
    resolved: Option<&Path>,
    abs_file: &Path,
) -> Result<Vec<OsString>, EditorError> {
    match editor {
        ExternalEditor::None => Err(EditorError::NotSet),
        ExternalEditor::Known { id } => {
            let spec = KNOWN_EDITORS.iter().find(|s| s.id == id);
            let name = spec.map_or(id.as_str(), |s| s.name);
            let cli = resolved.ok_or_else(|| EditorError::NotFound(name.into()))?;
            Ok(vec![
                cli.as_os_str().to_owned(),
                abs_file.as_os_str().to_owned(),
            ])
        }
        ExternalEditor::Custom { command } => {
            let words = shell_words::split(command)
                .map_err(|e| EditorError::Spawn(format!("Invalid editor command: {e}")))?;
            if words.is_empty() {
                return Err(EditorError::NotSet);
            }
            let file = abs_file.as_os_str();
            let mut has_placeholder = false;
            let mut argv: Vec<OsString> = words
                .iter()
                .map(|w| {
                    if !w.contains("{file}") {
                        return OsString::from(w);
                    }
                    has_placeholder = true;
                    let mut out = OsString::new();
                    for (i, part) in w.split("{file}").enumerate() {
                        if i > 0 {
                            out.push(file);
                        }
                        out.push(part);
                    }
                    out
                })
                .collect();
            if !has_placeholder {
                argv.push(file.to_owned());
            }
            Ok(argv)
        }
    }
}

/// Starts `argv` detached: no shell, cwd `cwd`, `PATH = env.path`, null stdio, its
/// own process group. A thread reaps the child; nothing waits for the editor.
pub fn spawn_detached(env: &ProcEnv, cwd: &Path, argv: &[OsString]) -> Result<(), EditorError> {
    let (program, args) = argv.split_first().ok_or(EditorError::NotSet)?;
    let name = Path::new(program)
        .file_name()
        .unwrap_or(program)
        .to_string_lossy()
        .into_owned();
    let mut child = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .env("PATH", &env.path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => EditorError::NotFound(name),
            _ => EditorError::Spawn(format!("Couldn't open {name}: {e}")),
        })?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
