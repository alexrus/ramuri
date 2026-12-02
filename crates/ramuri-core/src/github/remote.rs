//! Finding the GitHub repo behind a git remote.

use std::collections::BTreeMap;

use super::model::RepoSlug;
use crate::runtime::QueryCtx;

impl RepoSlug {
    /// GitHub owner and repo names are case-insensitive.
    pub fn eq_ignore_case(&self, other: &RepoSlug) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }
}

/// Parses a github.com remote URL (https, http, scp-like ssh, `ssh://`). Anything else
/// (including `git://`, which GitHub no longer serves) is `None`.
pub fn parse_github_remote(url: &str) -> Option<RepoSlug> {
    let url = url.trim();
    let path = if let Some((scheme, rest)) = url.split_once("://") {
        if !["https", "http", "ssh"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
        {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = match host_port.rsplit_once(':') {
            Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
            Some(_) => return None,
            None => host_port,
        };
        if !is_github_host(host) {
            return None;
        }
        path
    } else {
        // scp-like: [user@]host:owner/name
        let (authority, path) = url.split_once(':')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        if host.contains('/') || !is_github_host(host) {
            return None;
        }
        path
    };
    slug_from_path(path)
}

fn is_github_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "github.com" || host == "www.github.com"
}

fn slug_from_path(path: &str) -> Option<RepoSlug> {
    let path = path.trim_matches('/');
    let (owner, name) = path.split_once('/')?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return None;
    }
    Some(RepoSlug {
        owner: owner.to_string(),
        name: name.to_string(),
    })
}

/// Remote name to URL for every configured remote. Empty when there are none;
/// an error when git cannot run or fails for another reason (e.g. a broken
/// config), so the caller can tell "no remote" from "unknown".
pub fn read_remote_urls(ctx: &QueryCtx) -> Result<BTreeMap<String, String>, String> {
    read_urls(ctx).inspect_err(|e| {
        eprintln!("Ramuri: reading remotes of {}: {e}", ctx.root.display());
    })
}

fn read_urls(ctx: &QueryCtx) -> Result<BTreeMap<String, String>, String> {
    let mut urls = BTreeMap::new();
    let out = ctx
        .env
        .git_read(ctx.root)
        .args(["config", "--get-regexp", r"^remote\..*\.url$"])
        .output()
        .map_err(|e| format!("could not start git: {e}"))?;
    if !out.status.success() {
        // Exit 1 means no match.
        if out.status.code() == Some(1) {
            return Ok(urls);
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let first = stderr.lines().next().unwrap_or("").trim();
        return Err(format!("git config failed ({}): {first}", out.status));
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Some((key, url)) = line.split_once(' ') else {
            continue;
        };
        let Some(name) = key
            .strip_prefix("remote.")
            .and_then(|k| k.strip_suffix(".url"))
        else {
            continue;
        };
        urls.insert(name.to_string(), url.trim().to_string());
    }
    Ok(urls)
}
