//! Shell integration: zsh / bash / fish emit OSC 133 command start
//! (`133;C`) and command end with the exit status (`133;D;<code>`), without
//! touching the user's dotfiles.
//!
//! `install` writes the app's startup files once per app start; `launch`
//! gives the shell arguments and environment edits for one terminal.
//! - zsh: `ZDOTDIR` points to our folder, whose `.zshenv` / `.zprofile` /
//!   `.zshrc` / `.zlogin` each source the user's counterpart (from their
//!   `ZDOTDIR`, passed in `BRANCHKITE_ORIG_ZDOTDIR`, else `$HOME`); the last
//!   one leaves the user's `ZDOTDIR` in place.
//! - bash: `--rcfile` (bash ignores it in a login shell, so the rc file
//!   reads the login files itself) with a `DEBUG` trap and `PROMPT_COMMAND`.
//! - fish: `--init-command` sourcing `fish_preexec` / `fish_postexec` hooks.
//! - Anything else: a plain login shell, no marks.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// Folder under the app data dir holding the files.
const DIR_NAME: &str = "shell-integration";

/// Relative path and content of every installed file.
const FILES: [(&str, &str); 6] = [
    ("zsh/.zshenv", include_str!("integration/zsh/.zshenv")),
    ("zsh/.zprofile", include_str!("integration/zsh/.zprofile")),
    ("zsh/.zshrc", include_str!("integration/zsh/.zshrc")),
    ("zsh/.zlogin", include_str!("integration/zsh/.zlogin")),
    ("bash/rc.bash", include_str!("integration/bash/rc.bash")),
    ("fish/init.fish", include_str!("integration/fish/init.fish")),
];

/// Writes the integration files to `<data_dir>/shell-integration/`,
/// overwriting older copies. `None` on any I/O error: integration is off
/// and terminals start as plain login shells.
pub fn install(data_dir: &Path) -> Option<PathBuf> {
    let dir = data_dir.join(DIR_NAME);
    write_files(&dir).ok()?;
    Some(dir)
}

fn write_files(dir: &Path) -> io::Result<()> {
    for (rel, content) in FILES {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, content)?;
    }
    Ok(())
}

/// Arguments for `shell` and the matching edits of `base_env`, chosen by
/// the shell's file name. `dir` is what `install` returned; `None` (or an
/// unknown shell) gives a plain login shell (`-l`) and no env edits.
pub fn launch(
    shell: &Path,
    dir: Option<&Path>,
    base_env: &mut Vec<(OsString, OsString)>,
) -> Vec<OsString> {
    let name = shell.file_name().and_then(|n| n.to_str()).unwrap_or("");
    match (name, dir) {
        ("zsh", Some(dir)) => {
            let orig = env_value(base_env, "ZDOTDIR")
                .filter(|v| !v.is_empty())
                .or_else(|| env_value(base_env, "HOME"));
            base_env.retain(|(k, _)| k != "ZDOTDIR" && k != "BRANCHKITE_ORIG_ZDOTDIR");
            base_env.push(("ZDOTDIR".into(), dir.join("zsh").into_os_string()));
            if let Some(orig) = orig {
                base_env.push(("BRANCHKITE_ORIG_ZDOTDIR".into(), orig));
            }
            vec!["-l".into()]
        }
        ("bash", Some(dir)) => vec![
            "--rcfile".into(),
            dir.join("bash/rc.bash").into_os_string(),
            "-i".into(),
        ],
        ("fish", Some(dir)) => {
            let mut cmd = b"source '".to_vec();
            cmd.extend(fish_quote(
                dir.join("fish/init.fish").as_os_str().as_bytes(),
            ));
            cmd.push(b'\'');
            vec![
                "-l".into(),
                "--init-command".into(),
                OsString::from_vec(cmd),
            ]
        }
        _ => vec!["-l".into()],
    }
}

/// The last value of `key` (the one a process would see).
fn env_value(env: &[(OsString, OsString)], key: &str) -> Option<OsString> {
    env.iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

/// Escapes `\` and `'` for a fish single-quoted string.
fn fish_quote(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &b in bytes {
        if b == b'\\' || b == b'\'' {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}
