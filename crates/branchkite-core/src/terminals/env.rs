//! Environment of a terminal shell.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::runtime::runner::APP_GIT_ENV;

/// The shell's environment: `base` (the app's process env) with `PATH`
/// replaced by the login `path`, the terminal variables set, `LANG` only
/// when absent, and the app's own Git variables removed (a key is dropped
/// only when its value equals the app's, so a user's own setting survives).
pub fn shell_env(
    base: Vec<(OsString, OsString)>,
    path: &OsStr,
    shell: &Path,
) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = base
        .into_iter()
        .filter(|(key, value)| {
            !OVERRIDDEN.iter().any(|k| key == k)
                && !APP_GIT_ENV.iter().any(|(k, v)| key == k && value == v)
        })
        .collect();
    let has_lang = env.iter().any(|(key, _)| key == "LANG");
    env.push(("PATH".into(), path.into()));
    env.push(("SHELL".into(), shell.as_os_str().into()));
    env.push(("TERM".into(), "xterm-256color".into()));
    env.push(("COLORTERM".into(), "truecolor".into()));
    env.push(("TERM_PROGRAM".into(), "BranchKite".into()));
    if !has_lang {
        env.push(("LANG".into(), "en_US.UTF-8".into()));
    }
    env
}

/// Keys `shell_env` always sets itself.
const OVERRIDDEN: [&str; 5] = ["PATH", "SHELL", "TERM", "COLORTERM", "TERM_PROGRAM"];

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        items
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    }

    fn get<'a>(env: &'a [(OsString, OsString)], key: &str) -> Option<&'a str> {
        let mut found = env.iter().filter(|(k, _)| k == key);
        let value = found.next().map(|(_, v)| v.to_str().unwrap());
        assert!(found.next().is_none(), "{key} set twice");
        value
    }

    #[test]
    fn shell_env_has_term_vars() {
        let base = pairs(&[("PATH", "/usr/bin"), ("TERM", "dumb"), ("HOME", "/h")]);
        let env = shell_env(
            base,
            OsStr::new("/login/bin:/usr/bin"),
            Path::new("/bin/zsh"),
        );
        assert_eq!(get(&env, "PATH"), Some("/login/bin:/usr/bin"));
        assert_eq!(get(&env, "SHELL"), Some("/bin/zsh"));
        assert_eq!(get(&env, "TERM"), Some("xterm-256color"));
        assert_eq!(get(&env, "COLORTERM"), Some("truecolor"));
        assert_eq!(get(&env, "TERM_PROGRAM"), Some("BranchKite"));
        assert_eq!(get(&env, "HOME"), Some("/h"));
    }

    #[test]
    fn shell_env_strips_app_git_vars() {
        let base = pairs(&[("GIT_TERMINAL_PROMPT", "0"), ("LC_MESSAGES", "fr_FR")]);
        let env = shell_env(base, OsStr::new("/usr/bin"), Path::new("/bin/zsh"));
        assert_eq!(get(&env, "GIT_TERMINAL_PROMPT"), None);
        assert_eq!(get(&env, "LC_MESSAGES"), Some("fr_FR"));
    }

    #[test]
    fn shell_env_lang_only_when_unset() {
        let kept = shell_env(
            pairs(&[("LANG", "ro_RO.UTF-8")]),
            OsStr::new("/usr/bin"),
            Path::new("/bin/zsh"),
        );
        assert_eq!(get(&kept, "LANG"), Some("ro_RO.UTF-8"));
        let added = shell_env(Vec::new(), OsStr::new("/usr/bin"), Path::new("/bin/zsh"));
        assert_eq!(get(&added, "LANG"), Some("en_US.UTF-8"));
    }
}
