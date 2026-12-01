//! Grouped branch history for the History tab: Not pushed / Not pulled /
//! Pushed / Log, paged by 100 commits per group.

use std::ffi::OsStr;
use std::io;

use serde::{Deserialize, Serialize};

use crate::runtime::QueryCtx;
use crate::snapshot::{Head, RepoData};

use super::git;

/// Commits per page.
pub const PAGE: usize = 100;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GroupKind {
    NotPushed,
    NotPulled,
    Pushed,
    Log,
}

impl GroupKind {
    fn name(self) -> &'static str {
        match self {
            GroupKind::NotPushed => "notPushed",
            GroupKind::NotPulled => "notPulled",
            GroupKind::Pushed => "pushed",
            GroupKind::Log => "log",
        }
    }

    fn parse(s: &str) -> Option<GroupKind> {
        [
            GroupKind::NotPushed,
            GroupKind::NotPulled,
            GroupKind::Pushed,
            GroupKind::Log,
        ]
        .into_iter()
        .find(|k| k.name() == s)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct HistoryCommit {
    pub sha: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author_name: String,
    /// Author time, unix seconds.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub author_time: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct HistoryGroup {
    pub kind: GroupKind,
    /// All commits in the group, not just this page.
    pub total: u32,
    pub commits: Vec<HistoryCommit>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct BranchHistory {
    pub groups: Vec<HistoryGroup>,
    /// `"<kind>:<offset>"` of the next page to ask for; `None` at the end.
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryMode {
    /// A branch compared with its upstream (or with nothing).
    Upstream,
    /// The base branch, compared with `origin/<base>` when that exists.
    Base {
        origin_base: Option<String>,
    },
    Detached,
    Unborn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryInput {
    /// `refs/heads/<branch>` or `HEAD`.
    pub tip: String,
    /// Full upstream ref.
    pub upstream: Option<String>,
    /// Local base ref and `refs/remotes/origin/<base>` when they exist.
    pub exclude: Vec<String>,
    pub mode: HistoryMode,
}

/// Picks the History ranges for `branch` (a local branch name, or `"HEAD"`
/// while detached) from the snapshot.
pub fn history_input(data: &RepoData, branch: &str) -> HistoryInput {
    let mut input = HistoryInput {
        tip: format!("refs/heads/{branch}"),
        upstream: None,
        exclude: Vec::new(),
        mode: HistoryMode::Upstream,
    };
    if matches!(&data.head, Head::Unborn { name } if name == branch) {
        input.mode = HistoryMode::Unborn;
        return input;
    }
    let mut origin_base = None;
    if let Some(base) = &data.base {
        if data.local_branches.iter().any(|b| b.name == base.name) {
            input.exclude.push(format!("refs/heads/{}", base.name));
        }
        if data
            .remote_branches
            .iter()
            .any(|r| r.remote == "origin" && r.name == base.name)
        {
            let r = format!("refs/remotes/origin/{}", base.name);
            input.exclude.push(r.clone());
            origin_base = Some(r);
        }
    }
    if branch == "HEAD" && matches!(data.head, Head::Detached { .. }) {
        input.tip = "HEAD".to_owned();
        input.mode = HistoryMode::Detached;
    } else if data.base.as_ref().is_some_and(|b| b.name == branch) {
        input.mode = HistoryMode::Base { origin_base };
    } else {
        input.upstream = data
            .local_branches
            .iter()
            .find(|b| b.name == branch)
            .and_then(|b| b.upstream.as_ref())
            .map(|u| u.ref_name.clone());
    }
    input
}

/// A group's `rev-list` arguments, before the trailing `--`.
struct Range {
    kind: GroupKind,
    args: Vec<String>,
}

fn rev_list(ctx: &QueryCtx, args: &[String], extra: &[&str]) -> io::Result<Vec<u8>> {
    let mut all: Vec<&OsStr> = vec![OsStr::new("rev-list")];
    all.extend(extra.iter().map(OsStr::new));
    all.extend(args.iter().map(OsStr::new));
    all.push(OsStr::new("--"));
    git::read(ctx, &all)
}

fn merge_bases(ctx: &QueryCtx, a: &str, b: &str) -> io::Result<Vec<String>> {
    let out = git::read_allow(ctx, &["merge-base", "--all", a, b].map(OsStr::new), &[1])?;
    Ok(String::from_utf8_lossy(&out)
        .lines()
        .map(str::to_owned)
        .collect())
}

fn excluded(refs: &[String]) -> impl Iterator<Item = String> + '_ {
    refs.iter().map(|r| format!("^{r}"))
}

/// The input's exclude refs that still exist: a ref deleted since the scan
/// would make `rev-list` / `log` fail on its `^ref`.
fn existing_excludes(ctx: &QueryCtx, input: &HistoryInput) -> io::Result<Vec<String>> {
    if input.exclude.is_empty() {
        return Ok(Vec::new());
    }
    let mut args: Vec<&OsStr> = ["for-each-ref", "--format=%(refname)"]
        .iter()
        .map(OsStr::new)
        .collect();
    args.extend(input.exclude.iter().map(OsStr::new));
    let out = git::read(ctx, &args)?;
    let found: Vec<&str> = std::str::from_utf8(&out).unwrap_or("").lines().collect();
    Ok(input
        .exclude
        .iter()
        .filter(|r| found.contains(&r.as_str()))
        .cloned()
        .collect())
}

fn ranges(ctx: &QueryCtx, input: &HistoryInput) -> io::Result<Vec<Range>> {
    let tip = &input.tip;
    let exclude = existing_excludes(ctx, input)?;
    let mut out = Vec::new();
    match &input.mode {
        HistoryMode::Unborn => {}
        HistoryMode::Detached => out.push(Range {
            kind: GroupKind::Log,
            args: std::iter::once(tip.clone())
                .chain(excluded(&exclude))
                .collect(),
        }),
        // A missing `origin/<base>` (deleted since the scan) reads as no base.
        HistoryMode::Base { origin_base: None } => out.push(Range {
            kind: GroupKind::Log,
            args: vec![tip.clone()],
        }),
        HistoryMode::Base {
            origin_base: Some(o),
        } if !exclude.contains(o) => out.push(Range {
            kind: GroupKind::Log,
            args: vec![tip.clone()],
        }),
        HistoryMode::Base {
            origin_base: Some(o),
        } => {
            out.push(Range {
                kind: GroupKind::NotPushed,
                args: vec![format!("{o}..{tip}")],
            });
            out.push(Range {
                kind: GroupKind::NotPulled,
                args: vec![format!("{tip}..{o}")],
            });
            let args = merge_bases(ctx, tip, o)?;
            if !args.is_empty() {
                out.push(Range {
                    kind: GroupKind::Pushed,
                    args,
                });
            }
        }
        HistoryMode::Upstream => match &input.upstream {
            Some(u) => {
                out.push(Range {
                    kind: GroupKind::NotPushed,
                    args: vec![format!("{u}..{tip}")],
                });
                out.push(Range {
                    kind: GroupKind::NotPulled,
                    args: vec![format!("{tip}..{u}")],
                });
                // No merge base: nothing is in both, so no Pushed group.
                let mut args = merge_bases(ctx, tip, u)?;
                if !args.is_empty() {
                    args.extend(excluded(&exclude));
                    out.push(Range {
                        kind: GroupKind::Pushed,
                        args,
                    });
                }
            }
            None => out.push(Range {
                kind: GroupKind::NotPushed,
                args: std::iter::once(tip.clone())
                    .chain(excluded(&exclude))
                    .collect(),
            }),
        },
    }
    Ok(out)
}

/// `rev-list --count` output; anything else is an error, not an empty group.
fn parse_count(raw: &[u8]) -> io::Result<u32> {
    let text = String::from_utf8_lossy(raw);
    text.trim().parse().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad rev-list count: {text:?}"),
        )
    })
}

fn parse_cursor(cursor: &str) -> io::Result<(GroupKind, usize)> {
    cursor
        .split_once(':')
        .and_then(|(k, o)| Some((GroupKind::parse(k)?, o.parse().ok()?)))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid history cursor"))
}

/// One page of `range`, starting at `offset`.
fn page(ctx: &QueryCtx, args: &[String], offset: usize) -> io::Result<Vec<HistoryCommit>> {
    let skip = format!("--skip={offset}");
    let max = format!("--max-count={PAGE}");
    let mut all: Vec<&OsStr> = [
        "log",
        "-z",
        "--format=%H%x1f%P%x1f%an%x1f%at%x1f%s",
        "--no-show-signature",
    ]
    .iter()
    .map(OsStr::new)
    .collect();
    all.push(OsStr::new(&skip));
    all.push(OsStr::new(&max));
    all.extend(args.iter().map(OsStr::new));
    all.push(OsStr::new("--"));
    let raw = git::read(ctx, &all)?;
    Ok(raw
        .split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .filter_map(parse_commit)
        .collect())
}

fn parse_commit(rec: &[u8]) -> Option<HistoryCommit> {
    let text = String::from_utf8_lossy(rec);
    let mut f = text.trim_start_matches('\n').split('\x1f');
    Some(HistoryCommit {
        sha: f.next()?.to_owned(),
        parents: f.next()?.split_whitespace().map(str::to_owned).collect(),
        author_name: f.next()?.to_owned(),
        author_time: f.next()?.parse().ok()?,
        subject: f.next()?.to_owned(),
    })
}

/// History groups for `input`. Without a cursor every group's first page is
/// returned; with one, only that group's page.
pub fn branch_history(
    ctx: &QueryCtx,
    input: &HistoryInput,
    cursor: Option<&str>,
) -> io::Result<BranchHistory> {
    let cursor = cursor.map(parse_cursor).transpose()?;
    let mut groups = Vec::new();
    // (kind, commits returned or already held by the client) per group.
    let mut seen: Vec<(GroupKind, u32, u32)> = Vec::new();
    let mut past_cursor = cursor.is_none();
    for range in ranges(ctx, input)? {
        let count = rev_list(ctx, &range.args, &["--count"])?;
        let total = parse_count(&count)?;
        if total == 0 {
            continue;
        }
        let offset = match cursor {
            Some((k, o)) if k == range.kind => {
                past_cursor = true;
                o
            }
            _ if past_cursor => 0,
            _ => continue,
        };
        let held = if cursor.is_some_and(|(k, _)| k == range.kind) {
            let commits = page(ctx, &range.args, offset)?;
            let held = offset + commits.len();
            groups.push(HistoryGroup {
                kind: range.kind,
                total,
                commits,
            });
            held
        } else if cursor.is_none() {
            let commits = page(ctx, &range.args, 0)?;
            let held = commits.len();
            groups.push(HistoryGroup {
                kind: range.kind,
                total,
                commits,
            });
            held
        } else {
            // After the cursor's group: the client holds its first page.
            PAGE.min(total as usize)
        };
        seen.push((range.kind, total, held as u32));
    }
    let next_cursor = seen
        .iter()
        .find(|(_, total, held)| held < total)
        .map(|(kind, _, held)| format!("{}:{held}", kind.name()));
    Ok(BranchHistory {
        groups,
        next_cursor,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_count;

    #[test]
    fn count_parses_and_rejects_garbage() {
        assert_eq!(parse_count(b"42\n").unwrap(), 42);
        let e = parse_count(b"oops\n").unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData);
        assert!(e.to_string().contains("oops"));
    }
}
