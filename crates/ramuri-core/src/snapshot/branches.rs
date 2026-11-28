//! Branch scan: local branches (upstream ahead/behind, merged flag) and remote-tracking
//! branches. Refs and tip times come from gix; ancestry and ahead/behind use the git CLI via
//! `ProcEnv::git_read` (lock-free, `LC_ALL=C`).

use std::collections::HashSet;
use std::path::Path;

use time::OffsetDateTime;

use super::model::{BaseInfo, Head, LinkedWorktree, LocalBranch, RemoteBranch, Upstream};
use super::scan::{to_datetime, transient, ScanError};
use crate::env::ProcEnv;

/// Tip SHA and committer time of the commit a reference points to.
fn tip_of(r: &mut gix::Reference<'_>) -> Result<(String, OffsetDateTime), ScanError> {
    let commit = r.peel_to_commit().map_err(transient)?;
    let time = commit.time().map_err(transient)?;
    let time = to_datetime(time)
        .ok_or_else(|| ScanError::Transient(format!("commit {} has a bad time", commit.id)))?;
    Ok((commit.id.to_string(), time))
}

/// Local branches sorted by full ref name, with upstream ahead/behind and the merged flag.
/// The CLI runs at most twice per branch (ahead/behind, ancestry), never per branch pair.
pub(super) fn scan_local_branches(
    env: &ProcEnv,
    repo: &gix::Repository,
    root: &Path,
    head: &Head,
    base: Option<&BaseInfo>,
    linked: &[LinkedWorktree],
) -> Result<Vec<LocalBranch>, ScanError> {
    let head_name = match head {
        Head::Branch { name } => Some(name.as_str()),
        _ => None,
    };
    let base_tip = match base {
        Some(b) => {
            let mut r = repo
                .find_reference(format!("refs/heads/{}", b.name).as_str())
                .map_err(transient)?;
            Some((b.name.as_str(), tip_of(&mut r)?.0))
        }
        None => None,
    };

    let platform = repo.references().map_err(transient)?;
    let mut refs: Vec<gix::Reference<'_>> = platform
        .local_branches()
        .map_err(transient)?
        .collect::<Result<_, _>>()
        .map_err(transient)?;
    refs.sort_by(|a, b| a.name().as_bstr().cmp(b.name().as_bstr()));

    let mut out = Vec::with_capacity(refs.len());
    for mut r in refs {
        let name = r.name().shorten().to_string();
        let (tip_sha, tip_time) = tip_of(&mut r)?;
        let upstream = match upstream_tip(repo, r.name())? {
            Some((ref_name, up_sha)) => {
                let (ahead, behind) = ahead_behind(env, root, &tip_sha, &up_sha)?;
                Some(Upstream {
                    ref_name,
                    ahead,
                    behind,
                })
            }
            None => None,
        };
        let upstream_configured = upstream.is_some() || upstream_configured(repo, r.name());
        let merged_into_base = match &base_tip {
            Some((base_name, base_sha)) if *base_name != name => {
                has_own_commits(&r) && is_ancestor(env, root, &tip_sha, base_sha)?
            }
            _ => false,
        };
        let checked_out_in = linked
            .iter()
            .filter(|w| !w.prunable)
            .find(|w| matches!(&w.head, Head::Branch { name: n } if *n == name))
            .map(|w| w.root.clone());
        out.push(LocalBranch {
            is_head: head_name == Some(name.as_str()),
            name,
            tip_sha,
            tip_time,
            upstream,
            upstream_configured,
            merged_into_base,
            checked_out_in,
        });
    }
    Ok(out)
}

/// The locally stored upstream ref (full name) and its tip SHA, from `branch.<n>.remote` and
/// `branch.<n>.merge` mapped through the remote's fetch refspec. `None` when nothing is
/// configured, when the upstream is local (`branch.<n>.remote = .`), or when the tracking ref
/// does not exist (e.g. pruned after the remote branch was deleted).
fn upstream_tip(
    repo: &gix::Repository,
    branch: &gix::refs::FullNameRef,
) -> Result<Option<(String, String)>, ScanError> {
    let direction = gix::remote::Direction::Fetch;
    match repo.branch_remote_name(branch.shorten(), direction) {
        None => return Ok(None),
        Some(remote) if remote.as_bstr() == "." => return Ok(None),
        Some(_) => {}
    }
    // An invalid or unmappable config is treated as "no upstream", like git's own status.
    let Some(Ok(tracking)) = repo.branch_remote_tracking_ref_name(branch, direction) else {
        return Ok(None);
    };
    let Some(mut r) = repo
        .try_find_reference(tracking.as_ref())
        .map_err(transient)?
    else {
        return Ok(None);
    };
    let sha = r.peel_to_id().map_err(transient)?.to_string();
    Ok(Some((tracking.as_bstr().to_string(), sha)))
}

/// Whether both `branch.<n>.remote` and `branch.<n>.merge` are set (what `push` reads).
fn upstream_configured(repo: &gix::Repository, branch: &gix::refs::FullNameRef) -> bool {
    let direction = gix::remote::Direction::Fetch;
    repo.branch_remote_name(branch.shorten(), direction)
        .is_some()
        && repo.branch_remote_ref_name(branch, direction).is_some()
}

/// `(ahead, behind)` of `tip` relative to `upstream`.
fn ahead_behind(
    env: &ProcEnv,
    root: &Path,
    tip: &str,
    upstream: &str,
) -> Result<(u32, u32), ScanError> {
    if tip == upstream {
        return Ok((0, 0));
    }
    let range = format!("{tip}...{upstream}");
    let out = env
        .git_read(root)
        .args(["rev-list", "--left-right", "--count", &range])
        .output()
        .map_err(transient)?;
    if !out.status.success() {
        return Err(ScanError::Transient(format!(
            "git rev-list failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut counts = text.split_whitespace().map(str::parse::<u32>);
    match (counts.next(), counts.next()) {
        (Some(Ok(ahead)), Some(Ok(behind))) => Ok((ahead, behind)),
        _ => Err(ScanError::Transient(format!(
            "unexpected git rev-list output: {text:?}"
        ))),
    }
}

/// Whether `tip` is an ancestor of (or equal to) `base`.
fn is_ancestor(env: &ProcEnv, root: &Path, tip: &str, base: &str) -> Result<bool, ScanError> {
    if tip == base {
        return Ok(true);
    }
    let out = env
        .git_read(root)
        .args(["merge-base", "--is-ancestor", tip, base])
        .output()
        .map_err(transient)?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(ScanError::Transient(format!(
            "git merge-base failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))),
    }
}

/// True when the branch reflog has any entry other than its creation (`branch: Created
/// from…`), i.e. the branch saw a commit, merge or reset. No (or an unreadable, or an empty)
/// reflog counts as true, so the merged flag falls back to ancestry only.
fn has_own_commits(r: &gix::Reference<'_>) -> bool {
    let mut platform = r.log_iter();
    let Ok(Some(entries)) = platform.all() else {
        return true;
    };
    let mut seen_any = false;
    for entry in entries.flatten() {
        seen_any = true;
        if !entry.message.starts_with(b"branch: Created from") {
            return true;
        }
    }
    !seen_any
}

/// Remote-tracking branches sorted by full ref name. Symbolic refs (`refs/remotes/*/HEAD`)
/// are skipped. The remote name is the longest configured remote that prefixes the ref, so
/// a configured remote whose name contains `/` splits correctly; otherwise the first path
/// segment is the remote.
pub(super) fn scan_remote_branches(
    repo: &gix::Repository,
    locals: &[LocalBranch],
) -> Result<Vec<RemoteBranch>, ScanError> {
    let tracked: HashSet<&str> = locals
        .iter()
        .filter_map(|b| b.upstream.as_ref().map(|u| u.ref_name.as_str()))
        .collect();
    let remote_names: Vec<String> = repo
        .remote_names()
        .into_iter()
        .map(|n| n.to_string())
        .collect();

    let platform = repo.references().map_err(transient)?;
    let mut refs: Vec<gix::Reference<'_>> = platform
        .remote_branches()
        .map_err(transient)?
        .collect::<Result<_, _>>()
        .map_err(transient)?;
    refs.sort_by(|a, b| a.name().as_bstr().cmp(b.name().as_bstr()));

    let mut out = Vec::with_capacity(refs.len());
    for mut r in refs {
        if matches!(r.target(), gix::refs::TargetRef::Symbolic(_)) {
            continue;
        }
        let full = r.name().as_bstr().to_string();
        let Some(rest) = full.strip_prefix("refs/remotes/") else {
            continue;
        };
        let Some((remote, name)) = split_remote(rest, &remote_names) else {
            continue;
        };
        if name == "HEAD" {
            continue;
        }
        let (tip_sha, tip_time) = tip_of(&mut r)?;
        out.push(RemoteBranch {
            remote: remote.to_string(),
            name: name.to_string(),
            tip_sha,
            tip_time,
            has_local: tracked.contains(full.as_str()),
        });
    }
    Ok(out)
}

/// Split `<remote>/<branch>` using the longest configured remote name that matches.
fn split_remote<'a>(rest: &'a str, remote_names: &[String]) -> Option<(&'a str, &'a str)> {
    let configured = remote_names
        .iter()
        .filter(|n| {
            rest.len() > n.len() && rest.starts_with(n.as_str()) && rest.as_bytes()[n.len()] == b'/'
        })
        .max_by_key(|n| n.len());
    match configured {
        Some(n) => Some((&rest[..n.len()], &rest[n.len() + 1..])),
        None => rest.split_once('/'),
    }
}

#[cfg(test)]
mod tests {
    use super::split_remote;

    #[test]
    fn split_remote_prefers_longest_configured_name() {
        let names = vec!["origin".to_string(), "team/fork".to_string()];
        assert_eq!(
            split_remote("team/fork/feature/x", &names),
            Some(("team/fork", "feature/x"))
        );
        assert_eq!(
            split_remote("origin/feature/login", &names),
            Some(("origin", "feature/login"))
        );
        // Not configured: the first segment is the remote.
        assert_eq!(split_remote("gone/main", &names), Some(("gone", "main")));
        assert_eq!(split_remote("origin", &names), None);
    }
}
