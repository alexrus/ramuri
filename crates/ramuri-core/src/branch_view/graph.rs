//! Repo-wide commit graph for the Tree tab: refs, tips and topo-ordered
//! commit pages. Read-only, through the git CLI.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;

use serde::{Deserialize, Serialize};

use crate::runtime::QueryCtx;

use super::git;

/// Commits per page.
pub const GRAPH_PAGE: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GraphScope {
    All,
    Local,
    ThisBranch { name: String },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum GraphRefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GraphRef {
    /// Short name: `main`, `origin/main`, `v0.3.0`.
    pub name: String,
    pub kind: GraphRefKind,
    /// Peeled commit.
    pub sha: String,
    pub is_head: bool,
    /// Short upstream name (`origin/main`) for local branches.
    pub upstream: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct GraphCommit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    /// Author time, unix seconds.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub author_time: i64,
    pub subject: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub struct RepoGraphPage {
    pub commits: Vec<GraphCommit>,
    /// Starting points of the walk; the client sends them back for later pages.
    pub tips: Vec<String>,
    /// First page only.
    pub refs: Option<Vec<GraphRef>>,
    /// Commits on a local branch but on no remote ref. First page only.
    pub unpushed: Option<Vec<String>>,
    /// Commit HEAD points at while detached. First page only.
    pub detached_head: Option<String>,
    pub next_offset: Option<u32>,
}

fn os(args: &[&str]) -> Vec<std::ffi::OsString> {
    args.iter().map(Into::into).collect()
}

fn run(ctx: &QueryCtx, args: &[&str], ok: &[i32]) -> io::Result<String> {
    let owned = os(args);
    let refs: Vec<&OsStr> = owned.iter().map(|s| s.as_os_str()).collect();
    let out = git::read_allow(ctx, &refs, ok)?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Sha of `rev`, or `None` when it does not resolve (unborn, missing).
fn resolve(ctx: &QueryCtx, rev: &str) -> io::Result<Option<String>> {
    let out = run(ctx, &["rev-parse", "--verify", "-q", rev], &[1])?;
    let sha = out.trim();
    Ok((!sha.is_empty()).then(|| sha.to_owned()))
}

fn read_refs(ctx: &QueryCtx) -> io::Result<Vec<GraphRef>> {
    // for-each-ref has no `%x1f` escape, so the separator is a literal byte.
    let fmt = [
        "--format=%(refname)",
        "%(objectname)",
        "%(*objectname)",
        "%(objecttype)",
        "%(*objecttype)",
        "%(upstream:short)",
        "%(HEAD)",
    ]
    .join("\x1f");
    let out = run(
        ctx,
        &[
            "for-each-ref",
            &fmt,
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
        &[],
    )?;
    let mut refs = Vec::new();
    for line in out.lines() {
        let f: Vec<&str> = line.split('\x1f').collect();
        if f.len() < 7 {
            continue;
        }
        let (full, obj, peeled, ty, peeled_ty, upstream, head) =
            (f[0], f[1], f[2], f[3], f[4], f[5], f[6]);
        let (kind, name) = if let Some(n) = full.strip_prefix("refs/heads/") {
            (GraphRefKind::Local, n)
        } else if let Some(n) = full.strip_prefix("refs/remotes/") {
            if n.ends_with("/HEAD") {
                continue;
            }
            (GraphRefKind::Remote, n)
        } else if let Some(n) = full.strip_prefix("refs/tags/") {
            (GraphRefKind::Tag, n)
        } else {
            continue;
        };
        let (sha, commit_ty) = if peeled.is_empty() {
            (obj, ty)
        } else {
            (peeled, peeled_ty)
        };
        if commit_ty != "commit" {
            continue;
        }
        refs.push(GraphRef {
            name: name.to_owned(),
            kind,
            sha: sha.to_owned(),
            is_head: head == "*",
            upstream: (kind == GraphRefKind::Local && !upstream.is_empty())
                .then(|| upstream.to_owned()),
        });
    }
    Ok(refs)
}

fn unpushed(ctx: &QueryCtx, refs: &[GraphRef]) -> io::Result<Vec<String>> {
    if !refs.iter().any(|r| r.kind == GraphRefKind::Remote) {
        return Ok(Vec::new());
    }
    let out = run(ctx, &["rev-list", "--branches", "--not", "--remotes"], &[])?;
    Ok(out.lines().map(str::to_owned).collect())
}

fn dedup(shas: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    shas.into_iter()
        .filter(|s| seen.insert(s.clone()))
        .collect()
}

/// 7-64 lowercase hex chars; keeps option-like values out of git's argv.
fn is_sha(s: &str) -> bool {
    (7..=64).contains(&s.len()) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn parse_commit(rec: &[u8]) -> Option<GraphCommit> {
    let text = String::from_utf8_lossy(rec);
    let mut f = text.trim_start_matches('\n').splitn(6, '\x1f');
    Some(GraphCommit {
        sha: f.next()?.to_owned(),
        parents: f.next()?.split_whitespace().map(str::to_owned).collect(),
        author_name: f.next()?.to_owned(),
        author_email: f.next()?.to_owned(),
        author_time: f.next()?.parse().ok()?,
        subject: f.next()?.to_owned(),
    })
}

/// One page of the commit graph. `tips == None` asks for the first page: refs,
/// tips, unpushed set and detached HEAD are read then; later pages walk the
/// tips the client pinned from the first page.
pub fn repo_graph(
    ctx: &QueryCtx,
    scope: &GraphScope,
    tips: Option<&[String]>,
    offset: u32,
    page_size: usize,
) -> io::Result<RepoGraphPage> {
    let mut refs = None;
    let mut unpushed_set = None;
    let mut detached_head = None;
    let tips: Vec<String> = match tips {
        Some(t) => t.to_vec(),
        None => {
            let all_refs = read_refs(ctx)?;
            let head = resolve(ctx, "HEAD")?;
            if head.is_some() && !all_refs.iter().any(|r| r.is_head) {
                detached_head = head.clone();
            }
            let picked: Vec<String> = match scope {
                GraphScope::All => all_refs.iter().map(|r| r.sha.clone()).chain(head).collect(),
                GraphScope::Local => all_refs
                    .iter()
                    .filter(|r| r.kind == GraphRefKind::Local)
                    .map(|r| r.sha.clone())
                    .chain(head)
                    .collect(),
                GraphScope::ThisBranch { name } => {
                    let rev = if name == "HEAD" {
                        "HEAD".to_owned()
                    } else {
                        format!("refs/heads/{name}")
                    };
                    resolve(ctx, &rev)?.into_iter().collect()
                }
            };
            unpushed_set = Some(unpushed(ctx, &all_refs)?);
            refs = Some(all_refs);
            dedup(picked)
        }
    };
    if let Some(bad) = tips.iter().find(|t| !is_sha(t)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid tip: {bad:?}"),
        ));
    }
    if tips.is_empty() || page_size == 0 {
        return Ok(RepoGraphPage {
            commits: Vec::new(),
            tips,
            refs,
            unpushed: unpushed_set,
            detached_head,
            next_offset: None,
        });
    }
    let skip = format!("--skip={offset}");
    let max = format!("--max-count={page_size}");
    let args = [
        "log",
        "-z",
        "--topo-order",
        "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%s",
        "--no-show-signature",
        &skip,
        &max,
        // tips go through stdin: thousands of them would overflow argv
        "--stdin",
        "--",
    ];
    let owned = os(&args);
    let argv: Vec<&OsStr> = owned.iter().map(|s| s.as_os_str()).collect();
    let input: String = tips.iter().map(|t| format!("{t}\n")).collect();
    let raw = git::read_stdin(ctx, &argv, input.as_bytes())?;
    let raw = String::from_utf8_lossy(&raw);
    let records: Vec<&str> = raw.split('\0').filter(|r| !r.is_empty()).collect();
    // an unparseable record is skipped, but still counts for the offset of the next page
    let commits: Vec<GraphCommit> = records
        .iter()
        .filter_map(|r| parse_commit(r.as_bytes()))
        .collect();
    let next_offset = (records.len() == page_size).then(|| offset + records.len() as u32);
    Ok(RepoGraphPage {
        commits,
        tips,
        refs,
        unpushed: unpushed_set,
        detached_head,
        next_offset,
    })
}
