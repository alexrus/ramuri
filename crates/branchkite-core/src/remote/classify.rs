//! Pure classification of git failures into [`GitErrorKind`] and user-facing messages.

use super::run::OpKind;
use super::GitErrorKind;

const AUTH: &[&str] = &[
    "Permission denied (publickey",
    "Authentication failed",
    "could not read Username",
    "terminal prompts disabled",
    "returned error: 401",
    "returned error: 403",
    "Repository not found",
];

const NETWORK: &[&str] = &[
    "Could not resolve host",
    "Connection refused",
    "Connection timed out",
    "Operation timed out",
    "Network is unreachable",
    "Could not read from remote repository",
    "unable to access",
];

const REJECTED: &[&str] = &[
    "[rejected]",
    "non-fast-forward",
    "fetch first",
    "Updates were rejected",
];

const LOCAL_CHANGES: &[&str] = &[
    "would be overwritten by",
    "Please commit your changes or stash them",
    "untracked working tree files would be",
    "You have unstaged changes",
    "Your index contains uncommitted changes",
    "Please commit or stash them",
];

fn has_any(stderr: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| stderr.contains(n))
}

/// Classifies a failed git run. `unmerged`: the index has unmerged entries
/// after the failure (a merge or rebase stopped on conflicts); `run_op` only
/// computes it for `Pull`, `Merge` and `Other` and passes `false` otherwise.
pub fn classify(kind: OpKind, stderr: &str, unmerged: bool) -> GitErrorKind {
    if unmerged {
        return GitErrorKind::Conflicts;
    }
    if has_any(stderr, AUTH) {
        return GitErrorKind::Auth;
    }
    if has_any(stderr, NETWORK) {
        return GitErrorKind::Network;
    }
    if has_any(stderr, REJECTED) {
        match kind {
            OpKind::PullNonActive => return GitErrorKind::Diverged,
            OpKind::Push => return GitErrorKind::Rejected,
            _ => {}
        }
    }
    if has_any(stderr, LOCAL_CHANGES) {
        return GitErrorKind::LocalChanges;
    }
    GitErrorKind::Other
}

/// Short summary for the UI. `Other` is the last 5 non-empty stderr lines.
pub fn message_for(
    kind: GitErrorKind,
    remote: Option<&str>,
    upstream: Option<&str>,
    stderr: &str,
) -> String {
    let remote = remote.unwrap_or("the remote");
    match kind {
        GitErrorKind::Auth => format!("Authentication failed for {remote}"),
        GitErrorKind::Network => format!("Can't reach {remote}"),
        GitErrorKind::Rejected => "Remote has new commits".to_string(),
        GitErrorKind::LocalChanges => "Your local changes would be overwritten".to_string(),
        GitErrorKind::Conflicts => "Conflicts".to_string(),
        GitErrorKind::Diverged => format!(
            "Diverged from {}: switch to it to pull",
            upstream.unwrap_or("upstream")
        ),
        GitErrorKind::Other => {
            // Progress output rewrites its line with `\r`: split on both.
            let lines: Vec<&str> = stderr
                .split(['\n', '\r'])
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            lines[lines.len().saturating_sub(5)..].join("\n")
        }
    }
}

/// The remote named in `error: could not fetch <remote>` (`fetch --all`).
pub fn fetch_failed_remote(stderr: &str) -> Option<String> {
    stderr.lines().find_map(|l| {
        let name = l.trim().strip_prefix("error: could not fetch ")?.trim();
        (!name.is_empty()).then(|| name.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../../tests/fixtures/stderr/", $name, ".txt"))
        };
    }

    #[test]
    fn classify_auth_publickey() {
        let s = fixture!("auth_publickey");
        assert!(s.contains("Could not read from remote repository"));
        assert_eq!(classify(OpKind::Fetch, s, false), GitErrorKind::Auth);
    }

    #[test]
    fn classify_auth_https_403() {
        let s = fixture!("auth_https_403");
        assert_eq!(classify(OpKind::Push, s, false), GitErrorKind::Auth);
    }

    #[test]
    fn classify_network_resolve() {
        let s = fixture!("network_resolve");
        assert_eq!(classify(OpKind::Fetch, s, false), GitErrorKind::Network);
    }

    #[test]
    fn classify_local_changes_merge() {
        let s = fixture!("local_changes_merge");
        assert_eq!(classify(OpKind::Pull, s, false), GitErrorKind::LocalChanges);
    }

    #[test]
    fn classify_local_changes_untracked() {
        let s = fixture!("local_changes_untracked");
        assert_eq!(
            classify(OpKind::Merge, s, false),
            GitErrorKind::LocalChanges
        );
    }

    #[test]
    fn classify_other_keeps_last_lines() {
        let s = fixture!("other_long");
        assert_eq!(classify(OpKind::Other, s, false), GitErrorKind::Other);
        let msg = message_for(GitErrorKind::Other, None, None, s);
        assert_eq!(msg, "line 8\nline 9\nline 10\nline 11\nline 12");
    }

    #[test]
    fn classify_other_splits_progress_cr() {
        let s = "Receiving objects:  10%\rReceiving objects:  50%\rReceiving objects: 100%\r\nfatal: a\n\nfatal: b\nfatal: c\nfatal: d\n";
        let msg = message_for(GitErrorKind::Other, None, None, s);
        assert_eq!(
            msg,
            "Receiving objects: 100%\nfatal: a\nfatal: b\nfatal: c\nfatal: d"
        );
    }

    #[test]
    fn fetch_failed_remote_parsed() {
        assert_eq!(
            fetch_failed_remote(fixture!("fetch_all_failed")).as_deref(),
            Some("upstream")
        );
        assert_eq!(fetch_failed_remote("nothing here"), None);
    }

    #[test]
    fn unmerged_wins_and_messages_use_fallbacks() {
        assert_eq!(
            classify(OpKind::Pull, "Authentication failed", true),
            GitErrorKind::Conflicts
        );
        assert_eq!(
            message_for(GitErrorKind::Auth, None, None, ""),
            "Authentication failed for the remote"
        );
        assert_eq!(
            message_for(GitErrorKind::Diverged, None, Some("origin/dev"), ""),
            "Diverged from origin/dev: switch to it to pull"
        );
    }
}
