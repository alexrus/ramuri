//! Pure GitHub link helpers (spec 5: Create PR, Opening links).

use super::model::{CreatePrBlocked, GitHubRepoStatus, RepoGitHubState, RepoSlug};
use crate::snapshot::RepoData;

const GITHUB: &str = "https://github.com/";

/// Percent-encodes `s` for a URL path, keeping unreserved characters and,
/// when `keep_slash`, `/` (branch names may contain it).
fn encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(b))
            }
            b'/' if keep_slash => out.push('/'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The "Create PR" compare URL for `branch`.
///
/// `Hidden` unless the repo is `Ok` with metadata and the base is known;
/// `NoUpstream` unless the branch tracks `origin/<x>`. A fork targets its
/// parent's default branch with head `<origin owner>:<x>`; otherwise the
/// target is `origin` and the base is the repo's base branch.
pub fn create_pr_url(
    status: &GitHubRepoStatus,
    data: &RepoData,
    branch: &str,
) -> Result<String, CreatePrBlocked> {
    let repo = match (&status.state, &status.repo) {
        (RepoGitHubState::Ok, Some(repo)) => repo,
        _ => return Err(CreatePrBlocked::Hidden),
    };
    let head = data
        .local_branches
        .iter()
        .find(|b| b.name == branch)
        .and_then(|b| b.upstream.as_ref())
        .and_then(|u| u.ref_name.strip_prefix("refs/remotes/origin/"))
        .filter(|x| !x.is_empty())
        .ok_or(CreatePrBlocked::NoUpstream)?;
    let (owner, name, base, head) = match &repo.parent {
        Some(p) => (
            p.owner.as_str(),
            p.name.as_str(),
            p.default_branch.as_str(),
            format!("{}:{}", encode(&repo.owner, false), encode(head, true)),
        ),
        None => {
            // Without a base the repo's default branch is unknown.
            let base = data.base.as_ref().ok_or(CreatePrBlocked::Hidden)?;
            (
                repo.owner.as_str(),
                repo.name.as_str(),
                base.name.as_str(),
                encode(head, true),
            )
        }
    };
    Ok(format!(
        "{GITHUB}{}/{}/compare/{}...{head}?expand=1",
        encode(owner, false),
        encode(name, false),
        encode(base, true),
    ))
}

/// The repo's home page on github.com.
pub fn repo_url(slug: &RepoSlug) -> String {
    format!(
        "{GITHUB}{}/{}",
        encode(&slug.owner, false),
        encode(&slug.name, false)
    )
}

/// True only for `https://github.com/` URLs: exact scheme and host (so no
/// userinfo and no port), then only a path, query or fragment. Non-ASCII
/// characters (GitHub's URLs are percent-encoded, so this also blocks
/// invisible format characters), whitespace, control characters and
/// backslashes are rejected anywhere.
pub fn is_openable_github_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix(GITHUB) else {
        return false;
    };
    if !url.is_ascii()
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    // `https://github.com//host` would still be a path on github.com, but
    // some openers read `//` as an authority: reject it.
    !rest.starts_with('/')
}
