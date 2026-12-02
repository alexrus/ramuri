//! The requests one service job makes. Each job runs as its own task and
//! makes its requests one after another, so the number of running jobs
//! bounds the requests in flight.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::oneshot;

use super::auth::{read_token, AuthProbe, Token};
use super::branch_prs::fetch_branch_prs;
use super::branch_status::fetch_branches;
use super::client::{require_alias, GitHubClient, GqlError, GqlResponse, RateInfo};
use super::commit_checks::{fetch_commit_checks, CommitResult, MAX_SHAS};
use super::model::{
    BranchGitHub, GitHubError, GitHubRepo, OpenPrList, ParentRepo, RemotePr, RemoteRef, RepoSlug,
};
use super::open_prs::fetch_open_prs;
use super::parse_github_remote;
use super::queries;
use super::service::GitHubHost;
use crate::env::ProcEnv;
use crate::ids::RepoId;
use crate::runtime::clock::Clock;
use crate::snapshot::RepoData;

pub(crate) type BranchPrsReply =
    oneshot::Sender<Result<BTreeMap<String, Option<RemotePr>>, GitHubError>>;

/// What GitHub says about the repo behind `origin`.
#[derive(Clone, Debug)]
pub(crate) struct Meta {
    /// `origin`'s slug as written in its URL.
    pub origin: RepoSlug,
    pub repo: GitHubRepo,
}

impl Meta {
    pub fn parent(&self) -> Option<&ParentRepo> {
        self.repo.parent.as_ref()
    }

    /// The repo's owner/name as GitHub returns it (after a rename or a
    /// transfer, not what `origin`'s URL says): what PR head repos match.
    pub fn canonical(&self) -> RepoSlug {
        RepoSlug {
            owner: self.repo.owner.clone(),
            name: self.repo.name.clone(),
        }
    }
}

/// Which request a repo job makes after resolving the repo.
pub(crate) enum Spec {
    Poll(Box<RepoData>),
    Checks(Vec<String>),
    OpenPrs,
    BranchPrs(Vec<RemoteRef>, BranchPrsReply),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Poll,
    Checks,
    OpenPrs,
    BranchPrs,
}

impl Spec {
    pub fn kind(&self) -> Kind {
        match self {
            Spec::Poll(_) => Kind::Poll,
            Spec::Checks(_) => Kind::Checks,
            Spec::OpenPrs => Kind::OpenPrs,
            Spec::BranchPrs(..) => Kind::BranchPrs,
        }
    }
}

pub(crate) enum Outcome {
    /// The repo is no longer registered.
    Gone,
    NoRemote,
    /// `origin` is set when the repo was resolved.
    Failed {
        error: GqlError,
        origin: Option<RepoSlug>,
    },
    Branches(BTreeMap<String, BranchGitHub>),
    Checks(BTreeMap<String, CommitResult>),
    OpenPrs(OpenPrList),
    BranchPrs,
}

impl Outcome {
    /// GitHub answered with data: the job's token works.
    pub(crate) fn reached_github(&self) -> bool {
        match self {
            Outcome::Gone | Outcome::NoRemote | Outcome::Failed { .. } => false,
            Outcome::Branches(_)
            | Outcome::Checks(_)
            | Outcome::OpenPrs(_)
            | Outcome::BranchPrs => true,
        }
    }
}

pub(crate) struct RepoDone {
    pub id: RepoId,
    /// Generation of the token the job used.
    pub token_gen: u64,
    pub kind: Kind,
    /// Set once the repo was resolved, even when a later request failed.
    pub meta: Option<Meta>,
    pub rate: Option<RateInfo>,
    pub outcome: Outcome,
}

pub(crate) struct RepoJob {
    pub client: GitHubClient,
    pub token: Token,
    pub token_gen: u64,
    pub host: Arc<dyn GitHubHost>,
    pub clock: Arc<dyn Clock>,
    pub id: RepoId,
    pub meta: Option<Meta>,
}

/// `owner`, `name` and `parent` from a `REPO_META` answer.
fn parse_meta(resp: &GqlResponse) -> Result<GitHubRepo, GqlError> {
    let r = require_alias(resp, "repository")?;
    let s = |v: &Value, p: &str| v.pointer(p).and_then(Value::as_str).map(str::to_string);
    let (Some(owner), Some(name)) = (s(r, "/owner/login"), s(r, "/name")) else {
        return Err(GqlError::Query("empty response".into()));
    };
    let parent = r.get("parent").filter(|p| !p.is_null()).and_then(|p| {
        Some(ParentRepo {
            owner: s(p, "/owner/login")?,
            name: s(p, "/name")?,
            default_branch: s(p, "/defaultBranchRef/name").unwrap_or_default(),
        })
    });
    let is_fork = r.get("isFork").and_then(Value::as_bool).unwrap_or(false);
    Ok(GitHubRepo {
        owner,
        name,
        parent,
        is_fork,
    })
}

impl RepoJob {
    pub async fn run(self, spec: Spec) -> RepoDone {
        let kind = spec.kind();
        let mut done = RepoDone {
            id: self.id,
            token_gen: self.token_gen,
            kind,
            meta: None,
            rate: None,
            outcome: Outcome::Gone,
        };
        let urls = match self.host.remote_urls(self.id).await {
            Some(urls) => urls,
            None => {
                fail_reply(spec, GitHubError::RepoNotFound);
                return done;
            }
        };
        let Some(origin) = urls.get("origin").and_then(|u| parse_github_remote(u)) else {
            fail_reply(spec, GitHubError::NoGitHubRemote);
            done.outcome = Outcome::NoRemote;
            return done;
        };
        let meta = match self.resolve(&origin, &mut done.rate).await {
            Ok(m) => m,
            Err(error) => {
                fail_reply(spec, to_github_error(&error));
                done.outcome = Outcome::Failed {
                    error,
                    origin: Some(origin),
                };
                return done;
            }
        };
        done.meta = Some(meta.clone());
        let result = self.request(&meta, &urls, spec, &mut done.rate).await;
        done.outcome = result.unwrap_or_else(|error| Outcome::Failed {
            error,
            origin: Some(origin),
        });
        done
    }

    /// The known meta when it is for this `origin`, else a `repo_meta` request.
    async fn resolve(
        &self,
        origin: &RepoSlug,
        rate: &mut Option<RateInfo>,
    ) -> Result<Meta, GqlError> {
        if let Some(m) = self
            .meta
            .as_ref()
            .filter(|m| m.origin.eq_ignore_case(origin))
        {
            return Ok(m.clone());
        }
        let (query, vars) = queries::repo_meta(&format!("{}/{}", origin.owner, origin.name));
        let resp = self.client.graphql(&self.token, query, vars).await?;
        if resp.rate.is_some() {
            *rate = resp.rate.clone();
        }
        Ok(Meta {
            origin: origin.clone(),
            repo: parse_meta(&resp)?,
        })
    }

    async fn request(
        &self,
        meta: &Meta,
        urls: &BTreeMap<String, String>,
        spec: Spec,
        rate: &mut Option<RateInfo>,
    ) -> Result<Outcome, GqlError> {
        let keep = |rate: &mut Option<RateInfo>, r: Option<RateInfo>| {
            if r.is_some() {
                *rate = r;
            }
        };
        match spec {
            Spec::Poll(data) => {
                let (branches, r) = fetch_branches(
                    &self.client,
                    &self.token,
                    &meta.canonical(),
                    meta.parent(),
                    &data,
                )
                .await?;
                keep(rate, r);
                let branches = self.host.apply_merged(self.id, branches).await;
                Ok(Outcome::Branches(branches))
            }
            Spec::Checks(shas) => {
                let mut out = BTreeMap::new();
                for chunk in shas.chunks(MAX_SHAS) {
                    let (res, r) = fetch_commit_checks(
                        &self.client,
                        &self.token,
                        &meta.canonical(),
                        meta.parent(),
                        chunk,
                    )
                    .await?;
                    keep(rate, r);
                    out.extend(res);
                }
                Ok(Outcome::Checks(out))
            }
            Spec::OpenPrs => {
                // A fork whose parent is private or gone: its own PR list is
                // not the parent's, so take the soft-failure path instead.
                if meta.repo.is_fork && meta.parent().is_none() {
                    return Err(GqlError::NotFound {
                        message: "fork parent is private or gone".into(),
                    });
                }
                let target = meta.parent().map_or_else(
                    || meta.canonical(),
                    |p| RepoSlug {
                        owner: p.owner.clone(),
                        name: p.name.clone(),
                    },
                );
                let (list, r) =
                    fetch_open_prs(&self.client, &self.token, &target, self.clock.now()).await?;
                keep(rate, r);
                Ok(Outcome::OpenPrs(list))
            }
            Spec::BranchPrs(refs, reply) => {
                let origin = Some((&meta.origin, &meta.canonical()));
                let res = fetch_branch_prs(
                    &self.client,
                    &self.token,
                    urls,
                    origin,
                    meta.parent(),
                    &refs,
                )
                .await;
                let _ = reply.send(res.clone().map_err(|e| to_github_error(&e)));
                res.map(|_| Outcome::BranchPrs)
            }
        }
    }
}

/// Answers a `branch_prs` caller whose job stopped before its request.
fn fail_reply(spec: Spec, e: GitHubError) {
    if let Spec::BranchPrs(_, reply) = spec {
        let _ = reply.send(Err(e));
    }
}

pub(crate) fn to_github_error(e: &GqlError) -> GitHubError {
    match e {
        GqlError::NotFound { .. } => GitHubError::RepoNotFound,
        GqlError::Unauthorized => GitHubError::SignedOut,
        e => GitHubError::Request {
            message: e.to_string(),
        },
    }
}

/// Why the token is being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuthReason {
    Startup,
    /// Periodic while not signed in.
    Recheck,
    Wake,
    CheckAgain,
    /// After a 401.
    Reread,
}

pub(crate) enum AuthDone {
    Probe(AuthProbe),
    Viewer(Result<(String, Token, Option<RateInfo>), GqlError>),
}

/// Reads the token from `gh`, then asks GitHub who it belongs to.
pub(crate) async fn check_auth(
    env: ProcEnv,
    gh_timeout: Duration,
    client: GitHubClient,
) -> AuthDone {
    let token = match read_token(&env, gh_timeout).await {
        Ok(t) => t,
        Err(p) => return AuthDone::Probe(p),
    };
    let res = client.graphql(&token, queries::VIEWER, json!({})).await;
    AuthDone::Viewer(res.and_then(|resp| {
        let login = resp
            .data
            .pointer("/viewer/login")
            .and_then(Value::as_str)
            .ok_or_else(|| GqlError::Query("empty response".into()))?
            .to_string();
        Ok((login, token, resp.rate))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_reached_github() {
        assert!(!Outcome::Gone.reached_github());
        assert!(!Outcome::NoRemote.reached_github());
        assert!(!Outcome::Failed {
            error: GqlError::Unauthorized,
            origin: None,
        }
        .reached_github());
        assert!(Outcome::Branches(BTreeMap::new()).reached_github());
        assert!(Outcome::Checks(BTreeMap::new()).reached_github());
        assert!(Outcome::BranchPrs.reached_github());
    }
}
