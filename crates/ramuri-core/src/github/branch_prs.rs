//! PRs of remote branches, looked up on demand.

use std::collections::BTreeMap;

use super::branch_status::{candidates, pick_pr};
use super::client::{require_alias, GitHubClient, GqlError};
use super::model::{ParentRepo, PrState, RemotePr, RemoteRef, RepoSlug};
use super::{parse_github_remote, queries, tuning, Token};

/// PR per `"<remote>/<name>"`. The head repo comes from the remote's URL; PRs
/// are looked up there and in origin's parent (plan's call: where branch status
/// looks). A non-GitHub or unknown remote is `None` without a request.
///
/// `origin` = (URL slug, canonical slug) of origin: a remote whose URL slug
/// is origin's uses the canonical one (a renamed or transferred repo).
pub async fn fetch_branch_prs(
    client: &GitHubClient,
    token: &Token,
    urls: &BTreeMap<String, String>,
    origin: Option<(&RepoSlug, &RepoSlug)>,
    origin_parent: Option<&ParentRepo>,
    refs: &[RemoteRef],
) -> Result<BTreeMap<String, Option<RemotePr>>, GqlError> {
    let mut out = BTreeMap::new();
    // Head repo (lowercased) to its slug and the refs that live there.
    let mut groups: BTreeMap<(String, String), (RepoSlug, Vec<&RemoteRef>)> = BTreeMap::new();
    for r in refs {
        let key = format!("{}/{}", r.remote, r.name);
        match urls.get(&r.remote).and_then(|u| parse_github_remote(u)) {
            Some(slug) => {
                let slug = match origin {
                    Some((url, canonical)) if slug.eq_ignore_case(url) => canonical.clone(),
                    _ => slug,
                };
                let g = (slug.owner.to_lowercase(), slug.name.to_lowercase());
                groups.entry(g).or_insert_with(|| (slug, vec![])).1.push(r);
            }
            None => {
                out.insert(key, None);
            }
        }
    }
    for (head, members) in groups.into_values() {
        // The parent is searched too, unless it is the head repo itself.
        let parent = origin_parent.filter(|p| {
            !head.eq_ignore_case(&RepoSlug {
                owner: p.owner.clone(),
                name: p.name.clone(),
            })
        });
        for chunk in members.chunks(tuning::BRANCH_CHUNK) {
            let names: Vec<String> = chunk.iter().map(|r| r.name.clone()).collect();
            let (query, vars) = queries::branch_prs(&head, parent, &names);
            let resp = client.graphql(token, &query, vars).await.and_then(|r| {
                require_alias(&r, "o")?;
                Ok(r)
            });
            let resp = match resp {
                Ok(r) => r,
                // A head repo we cannot see (deleted fork) has no PRs for us.
                Err(GqlError::NotFound { .. }) => {
                    for r in chunk {
                        out.insert(format!("{}/{}", r.remote, r.name), None);
                    }
                    continue;
                }
                Err(e) => return Err(e),
            };
            for (i, r) in chunk.iter().enumerate() {
                let mut cands = candidates(&resp.data, "o", i);
                cands.extend(candidates(&resp.data, "p", i));
                let pr = pick_pr(&cands, &head).map(|c| RemotePr {
                    number: c.number,
                    url: c.url.clone(),
                    state: if c.state == "OPEN" {
                        PrState::Open
                    } else {
                        PrState::Merged
                    },
                    is_draft: c.is_draft,
                });
                out.insert(format!("{}/{}", r.remote, r.name), pr);
            }
        }
    }
    Ok(out)
}
