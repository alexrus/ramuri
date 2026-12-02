//! Repo stats: base commit and contributor counts, `.git` size, remotes.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::github::links::repo_url;
use crate::github::parse_github_remote;
use crate::runtime::QueryCtx;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RemoteInfo {
    pub name: String,
    pub fetch_url: Option<String>,
    /// Only when a `pushurl` is set and differs from `fetch_url`.
    pub push_url: Option<String>,
    pub host: Option<String>,
    /// The repo's github.com page, when the fetch URL is a GitHub remote.
    pub github_url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoStats {
    /// Commits reachable from the base branch; `None` without a base.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub base_commits: Option<u64>,
    /// Distinct author emails (lowercased, after `.mailmap`) on the base.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub contributors: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub git_size_bytes: u64,
    pub remotes: Vec<RemoteInfo>,
}

/// Why [`read_stats`] failed: git could not start, or it ran and exited non-zero.
#[derive(Debug)]
pub enum StatsError {
    Spawn(io::Error),
    /// The stderr of the failed git command.
    Git(String),
}

impl From<io::Error> for StatsError {
    fn from(e: io::Error) -> Self {
        StatsError::Spawn(e)
    }
}

impl std::fmt::Display for StatsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StatsError::Spawn(e) => write!(f, "cannot start git: {e}"),
            StatsError::Git(m) => write!(f, "git failed: {m}"),
        }
    }
}

impl std::error::Error for StatsError {}

/// Reads the stats. `counts = Some((commits, contributors))` is a cache hit:
/// no `rev-list` / `log` runs. `base = None` leaves both counts `None`.
pub fn read_stats(
    ctx: &QueryCtx,
    base: Option<&str>,
    counts: Option<(u64, u64)>,
) -> Result<RepoStats, StatsError> {
    let (base_commits, contributors) = match (base, counts) {
        (None, _) => (None, None),
        (Some(_), Some((n, c))) => (Some(n), Some(c)),
        (Some(b), None) => {
            let r = format!("refs/heads/{b}");
            (Some(count_commits(ctx, &r)?), Some(count_authors(ctx, &r)?))
        }
    };
    Ok(RepoStats {
        base_commits,
        contributors,
        git_size_bytes: git_size(ctx)?,
        remotes: read_remotes(ctx)?,
    })
}

fn git_stdout(mut cmd: std::process::Command) -> Result<String, StatsError> {
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(StatsError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn count_commits(ctx: &QueryCtx, base_ref: &str) -> Result<u64, StatsError> {
    let mut cmd = ctx.env.git_read(ctx.root);
    cmd.args(["rev-list", "--count", base_ref, "--"]);
    git_stdout(cmd)?
        .trim()
        .parse()
        .map_err(|e| StatsError::Git(format!("rev-list --count: {e}")))
}

fn count_authors(ctx: &QueryCtx, base_ref: &str) -> Result<u64, StatsError> {
    let mut cmd = ctx.env.git_read(ctx.root);
    cmd.args(["log", "--use-mailmap", "--format=%aE", base_ref, "--"]);
    let out = git_stdout(cmd)?;
    let set: HashSet<String> = out
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_lowercase)
        .collect();
    Ok(set.len() as u64)
}

/// `size + size-pack + size-garbage` of `git count-objects -v`, in bytes,
/// on the common dir (a linked worktree shares its main repo's objects).
fn git_size(ctx: &QueryCtx) -> Result<u64, StatsError> {
    let mut cmd = ctx.env.git_read(ctx.root);
    cmd.args(["rev-parse", "--git-common-dir"]);
    let rel = git_stdout(cmd)?;
    let common: PathBuf = ctx.root.join(Path::new(rel.trim()));
    let mut cmd = ctx.env.git_read(&common);
    cmd.args(["count-objects", "-v"]);
    Ok(parse_count_objects(&git_stdout(cmd)?))
}

/// Sums `size`, `size-pack` and `size-garbage` (KiB) as bytes; missing keys count 0.
pub fn parse_count_objects(stdout: &str) -> u64 {
    stdout
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| matches!(k.trim(), "size" | "size-pack" | "size-garbage"))
        .filter_map(|(_, v)| v.trim().parse::<u64>().ok())
        .sum::<u64>()
        * 1024
}

fn read_remotes(ctx: &QueryCtx) -> Result<Vec<RemoteInfo>, StatsError> {
    let mut cmd = ctx.env.git_read(ctx.root);
    cmd.args(["config", "--get-regexp", r"^remote\..*\.(url|pushurl)$"]);
    let out = cmd.output()?;
    // Exit 1: no matching key.
    if out.status.code() == Some(1) {
        return Ok(Vec::new());
    }
    if !out.status.success() {
        return Err(StatsError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut order: Vec<String> = Vec::new();
    let mut urls: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        let Some((name, var)) = key.strip_prefix("remote.").and_then(|k| k.rsplit_once('.')) else {
            continue;
        };
        let entry = urls.entry(name.to_owned()).or_insert_with(|| {
            order.push(name.to_owned());
            (None, None)
        });
        // First url wins, last pushurl wins.
        match var {
            "url" if entry.0.is_none() => entry.0 = Some(value.to_owned()),
            "pushurl" => entry.1 = Some(value.to_owned()),
            _ => {}
        }
    }
    Ok(order
        .into_iter()
        .map(|name| {
            let (fetch_url, push) = urls.remove(&name).unwrap_or_default();
            let push_url = push.filter(|p| Some(p) != fetch_url.as_ref());
            RemoteInfo {
                host: fetch_url.as_deref().and_then(host_of),
                github_url: fetch_url
                    .as_deref()
                    .and_then(parse_github_remote)
                    .map(|slug| repo_url(&slug)),
                name,
                fetch_url,
                push_url,
            }
        })
        .collect())
}

/// Host of a remote URL (`git@h:p`, `ssh://u@h:22/p`, `https://h/p`); `None`
/// for local paths and `file://`.
pub fn host_of(url: &str) -> Option<String> {
    let url = url.trim();
    let host = if let Some((scheme, rest)) = url.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        let authority = rest.split('/').next()?;
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        if let Some(bracketed) = host_port.strip_prefix('[') {
            bracketed.split_once(']')?.0
        } else {
            match host_port.rsplit_once(':') {
                Some((h, port)) if port.bytes().all(|b| b.is_ascii_digit()) => h,
                _ => host_port,
            }
        }
    } else {
        // scp-like: [user@]host:path; a slash before the colon means a path.
        let rest = match url.split_once('@') {
            Some((user, after)) if !user.contains(['/', ':']) => after,
            _ => url,
        };
        if let Some(bracketed) = rest.strip_prefix('[') {
            bracketed.split_once(']')?.0
        } else {
            let (authority, _) = url.split_once(':')?;
            if authority.contains('/') {
                return None;
            }
            authority.rsplit_once('@').map_or(authority, |(_, h)| h)
        }
    };
    (!host.is_empty()).then(|| host.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_count_objects_sums_kib() {
        let out = "count: 3\nsize: 12\nin-pack: 9\npacks: 1\nsize-pack: 100\nprune-packable: 0\ngarbage: 0\nsize-garbage: 4\n";
        assert_eq!(parse_count_objects(out), 116 * 1024);
    }

    #[test]
    fn host_of_ipv6() {
        assert_eq!(host_of("ssh://git@[::1]:22/r.git").as_deref(), Some("::1"));
        assert_eq!(host_of("git@[fe80::1]:r.git").as_deref(), Some("fe80::1"));
        assert_eq!(
            host_of("https://[2001:db8::1]/r").as_deref(),
            Some("2001:db8::1")
        );
    }

    #[test]
    fn host_of_variants() {
        assert_eq!(
            host_of("git@github.com:acme/x.git").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            host_of("ssh://git@gitlab.example.com:2222/a/b.git").as_deref(),
            Some("gitlab.example.com")
        );
        assert_eq!(
            host_of("https://bitbucket.org/a/b").as_deref(),
            Some("bitbucket.org")
        );
        assert_eq!(host_of("/srv/git/x.git"), None);
        assert_eq!(host_of("file:///srv/git/x.git"), None);
    }
}
