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

const HOST_KEY: &[&str] = &["Host key verification failed"];

const TLS: &[&str] = &[
    "SSL certificate problem",
    "server certificate verification failed",
    "certificate verify failed",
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

/// True when every `[rejected]` line is a tag that already exists on the
/// remote and nothing else (branch behind, non-fast-forward) was rejected.
fn tag_exists_only(stderr: &str) -> bool {
    if stderr.contains("fetch first") || stderr.contains("non-fast-forward") {
        return false;
    }
    let mut rejected = stderr
        .lines()
        .filter(|l| l.contains("[rejected]"))
        .peekable();
    rejected.peek().is_some() && rejected.all(|l| l.contains("(already exists)"))
}

/// Classifies a failed git run. `unmerged`: the index has unmerged entries
/// after the failure (a merge or rebase stopped on conflicts); `run_op` only
/// computes it for `Pull`, `Merge` and `Other` and passes `false` otherwise.
pub fn classify(kind: OpKind, stderr: &str, unmerged: bool) -> GitErrorKind {
    if unmerged {
        return GitErrorKind::Conflicts;
    }
    if has_any(stderr, HOST_KEY) || has_any(stderr, TLS) {
        return GitErrorKind::Auth;
    }
    if has_any(stderr, AUTH) {
        return GitErrorKind::Auth;
    }
    if has_any(stderr, NETWORK) {
        return GitErrorKind::Network;
    }
    if kind == OpKind::Push && tag_exists_only(stderr) {
        return GitErrorKind::Other;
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
        GitErrorKind::Auth if has_any(stderr, HOST_KEY) => {
            format!("Can't verify {remote}'s host key")
        }
        GitErrorKind::Auth if has_any(stderr, TLS) => {
            format!("Can't verify {remote}'s certificate")
        }
        GitErrorKind::Auth => format!("Authentication failed for {remote}"),
        GitErrorKind::Network => format!("Can't reach {remote}"),
        GitErrorKind::Rejected => "Remote has new commits".to_string(),
        GitErrorKind::LocalChanges => "Your local changes would be overwritten".to_string(),
        GitErrorKind::Conflicts => "Conflicts".to_string(),
        GitErrorKind::Diverged => format!(
            "Diverged from {}: switch to it to pull",
            upstream.unwrap_or("upstream")
        ),
        GitErrorKind::Other if tag_exists_only(stderr) => {
            format!("Tag already exists on {remote}")
        }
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

    const TAG_LINE: &str = " ! [rejected]        v1.0 -> v1.0 (already exists)\n";

    #[test]
    fn host_key_failure_is_auth_with_host_key_copy() {
        let s = "Host key verification failed.\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
        assert_eq!(classify(OpKind::Fetch, s, false), GitErrorKind::Auth);
        assert_eq!(
            message_for(GitErrorKind::Auth, Some("origin"), None, s),
            "Can't verify origin's host key"
        );
    }

    #[test]
    fn tls_failure_is_auth_with_certificate_copy() {
        let s = "fatal: unable to access 'https://github.com/a/b.git/': SSL certificate problem: self signed certificate in certificate chain\n";
        assert_eq!(classify(OpKind::Fetch, s, false), GitErrorKind::Auth);
        assert_eq!(
            message_for(GitErrorKind::Auth, Some("origin"), None, s),
            "Can't verify origin's certificate"
        );
        assert_eq!(
            message_for(GitErrorKind::Auth, None, None, s),
            "Can't verify the remote's certificate"
        );
    }

    #[test]
    fn transient_tls_transport_errors_stay_network() {
        let libressl = "fatal: unable to access 'https://github.com/a/b.git/': LibreSSL SSL_connect: SSL_ERROR_SYSCALL in connection to github.com:443\n";
        let gnutls = "fatal: unable to access 'https://github.com/a/b.git/': gnutls_handshake() failed: The TLS connection was non-properly terminated.\n";
        assert_eq!(
            classify(OpKind::Fetch, libressl, false),
            GitErrorKind::Network
        );
        assert_eq!(
            classify(OpKind::Fetch, gnutls, false),
            GitErrorKind::Network
        );
    }

    #[test]
    fn tag_already_exists_is_other_with_tag_copy() {
        let s = format!(
            "{TAG_LINE}error: failed to push some refs to 'origin'\nhint: Updates were rejected because the tag already exists in the remote.\n"
        );
        assert_eq!(classify(OpKind::Push, &s, false), GitErrorKind::Other);
        assert_eq!(
            message_for(GitErrorKind::Other, Some("origin"), None, &s),
            "Tag already exists on origin"
        );
    }

    #[test]
    fn tag_and_branch_rejected_stays_rejected() {
        let s = format!(
            "{TAG_LINE} ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to 'origin'\n"
        );
        assert_eq!(classify(OpKind::Push, &s, false), GitErrorKind::Rejected);
        assert_eq!(
            message_for(GitErrorKind::Rejected, Some("origin"), None, &s),
            "Remote has new commits"
        );
    }

    #[test]
    fn plain_network_still_network() {
        let s =
            "ssh: Could not resolve hostname x\nfatal: Could not read from remote repository.\n";
        assert_eq!(classify(OpKind::Fetch, s, false), GitErrorKind::Network);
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
