mod support;

use std::time::Duration;

use ramuri_core::github::branch_status::{
    fetch_branches, head_ref_for, map_rollup, pick_pr, PrCandidate,
};
use ramuri_core::github::client::{GitHubClient, GqlError};
use ramuri_core::github::{ParentRepo, PrState, RepoSlug, Token};
use ramuri_core::providers::ChecksState;
use ramuri_core::snapshot::{
    BaseInfo, BaseSource, Head, LocalBranch, Operation, RepoData, Upstream, WorktreeCounts,
};
use serde_json::{json, Value};
use support::fake_github::{rate, FakeGitHub};
use time::OffsetDateTime;
use wiremock::ResponseTemplate;

fn ts(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000 + secs).unwrap()
}

fn slug(owner: &str, name: &str) -> RepoSlug {
    RepoSlug {
        owner: owner.into(),
        name: name.into(),
    }
}

fn branch(name: &str, upstream: Option<&str>) -> LocalBranch {
    LocalBranch {
        name: name.into(),
        tip_sha: "a".repeat(40),
        tip_time: ts(0),
        is_head: false,
        upstream: upstream.map(|u| Upstream {
            ref_name: u.into(),
            ahead: 0,
            behind: 0,
        }),
        upstream_configured: upstream.is_some(),
        merged_into_base: false,
        checked_out_in: None,
    }
}

fn cand(number: u64, state: &str, at: i64, repo: Option<RepoSlug>) -> PrCandidate {
    PrCandidate {
        number,
        url: format!("https://github.com/o/r/pull/{number}"),
        title: format!("pr {number}"),
        state: state.into(),
        is_draft: false,
        created_at: ts(at),
        base_ref: "main".into(),
        head_sha: "b".repeat(40),
        head_repo: repo,
        rollup: None,
    }
}

fn me() -> RepoSlug {
    slug("me", "r")
}

#[test]
fn head_ref_from_origin_upstream() {
    let b = branch("local", Some("refs/remotes/origin/feature/x"));
    assert_eq!(head_ref_for(&b), "feature/x");
    let b = branch("local", Some("refs/remotes/upstream/feature/x"));
    assert_eq!(head_ref_for(&b), "local");
    assert_eq!(head_ref_for(&branch("solo", None)), "solo");
}

#[test]
fn newest_open_beats_newer_merged() {
    let c = vec![
        cand(1, "OPEN", 10, Some(me())),
        cand(2, "OPEN", 20, Some(me())),
        cand(3, "MERGED", 30, Some(me())),
    ];
    assert_eq!(pick_pr(&c, &me()).unwrap().number, 2);
}

#[test]
fn newest_merged_when_no_open() {
    let c = vec![
        cand(1, "MERGED", 10, Some(me())),
        cand(2, "MERGED", 20, Some(me())),
    ];
    assert_eq!(pick_pr(&c, &me()).unwrap().number, 2);
}

#[test]
fn closed_unmerged_ignored() {
    let c = vec![cand(1, "CLOSED", 10, Some(me()))];
    assert!(pick_pr(&c, &me()).is_none());
}

#[test]
fn other_head_repo_ignored() {
    let c = vec![
        cand(1, "OPEN", 10, Some(slug("someone", "r"))),
        cand(2, "OPEN", 5, None),
    ];
    assert!(pick_pr(&c, &me()).is_none());
    let c = vec![cand(3, "OPEN", 10, Some(slug("ME", "R")))];
    assert_eq!(pick_pr(&c, &me()).unwrap().number, 3);
}

#[test]
fn rollup_mapping() {
    assert_eq!(map_rollup(Some("SUCCESS")), ChecksState::Passed);
    assert_eq!(map_rollup(Some("FAILURE")), ChecksState::Failed);
    assert_eq!(map_rollup(Some("ERROR")), ChecksState::Failed);
    assert_eq!(map_rollup(Some("PENDING")), ChecksState::Running);
    assert_eq!(map_rollup(Some("EXPECTED")), ChecksState::Running);
    assert_eq!(map_rollup(None), ChecksState::None);
    assert_eq!(map_rollup(Some("weird")), ChecksState::None);
}

fn repo_data(names: &[String], base: Option<&str>) -> RepoData {
    RepoData {
        head: Head::Branch {
            name: "main".into(),
        },
        operation: Operation::None,
        base: base.map(|b| BaseInfo {
            name: b.into(),
            source: BaseSource::Auto,
        }),
        local_branches: names.iter().map(|n| branch(n, None)).collect(),
        remote_branches: vec![],
        worktree: WorktreeCounts::default(),
        stash_count: 0,
        linked_worktrees: vec![],
        last_activity: None,
    }
}

fn client(gh: &FakeGitHub) -> GitHubClient {
    GitHubClient::new(gh.url(), Duration::from_secs(5))
}

fn token() -> Token {
    Token::new("secret-token".to_string())
}

fn pr_node(number: u64, state: &str, head: (&str, &str), rollup: Option<&str>) -> Value {
    json!({
        "number": number, "url": format!("https://github.com/x/y/pull/{number}"),
        "title": "t", "state": state, "isDraft": false,
        "createdAt": "2026-11-19T10:00:00Z", "baseRefName": "main",
        "headRefOid": "c".repeat(40),
        "headRepository": {"owner": {"login": head.0}, "name": head.1},
        "commits": {"nodes": [{"commit": {"statusCheckRollup":
            rollup.map(|s| json!({"state": s}))}}]}
    })
}

fn body(o: Value, p: Option<Value>) -> ResponseTemplate {
    let mut data = json!({"o": o, "rateLimit": rate(4990, 5000)});
    if let Some(p) = p {
        data["p"] = p;
    }
    ResponseTemplate::new(200).set_body_json(json!({ "data": data }))
}

#[tokio::test]
async fn fork_prs_from_parent() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        body(
            json!({"b0": {"nodes": []}}),
            Some(json!({"b0": {"nodes": [pr_node(7, "OPEN", ("Me", "r"), Some("FAILURE"))]}})),
        ),
    );
    let parent = ParentRepo {
        owner: "up".into(),
        name: "r".into(),
        default_branch: "main".into(),
    };
    let data = repo_data(&["feat".to_string()], Some("main"));
    let (map, rl) = fetch_branches(&client(&gh), &token(), &me(), Some(&parent), &data)
        .await
        .unwrap();
    let g = &map["feat"];
    let pr = g.pr.as_ref().unwrap();
    assert_eq!((pr.number, pr.state), (7, PrState::Open));
    assert_eq!(g.checks, ChecksState::Failed);
    assert!(!g.merged);
    assert_eq!(rl.unwrap().remaining, 4990);
    let q = gh.requests()[0]["query"].as_str().unwrap().to_string();
    assert!(q.contains("o: repository") && q.contains("p: repository"));
}

#[tokio::test]
async fn no_open_pr_checks_none() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        body(
            json!({"b0": {"nodes": [pr_node(3, "MERGED", ("me", "r"), Some("SUCCESS"))]}}),
            None,
        ),
    );
    let data = repo_data(&["feat".to_string()], Some("main"));
    let (map, _) = fetch_branches(&client(&gh), &token(), &me(), None, &data)
        .await
        .unwrap();
    let g = &map["feat"];
    assert_eq!(g.pr.as_ref().unwrap().state, PrState::Merged);
    assert_eq!(g.checks, ChecksState::None);
    let q = gh.requests()[0]["query"].as_str().unwrap().to_string();
    assert!(!q.contains("p: repository"));
}

#[tokio::test]
async fn base_skipped_chunks_of_50() {
    let gh = FakeGitHub::start().await;
    let nodes: Value = (0..50)
        .map(|i| (format!("b{i}"), json!({"nodes": []})))
        .collect::<serde_json::Map<_, _>>()
        .into();
    gh.respond("pullRequests", body(nodes, None));
    let mut names: Vec<String> = (0..120).map(|i| format!("br{i}")).collect();
    names.push("main".into());
    let data = repo_data(&names, Some("main"));
    let (map, _) = fetch_branches(&client(&gh), &token(), &me(), None, &data)
        .await
        .unwrap();
    assert!(!map.contains_key("main"));
    let reqs = gh.requests();
    assert_eq!(reqs.len(), 3);
    for r in &reqs {
        assert!(!r["variables"].to_string().contains("\"main\""));
    }
}

#[tokio::test]
async fn null_data_is_an_error() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        ResponseTemplate::new(200)
            .set_body_json(json!({"errors": [{"message": "Parse error on query"}]})),
    );
    let data = repo_data(&["feat".to_string()], None);
    let r = fetch_branches(&client(&gh), &token(), &me(), None, &data).await;
    assert!(matches!(r, Err(GqlError::Query(m)) if m.contains("Parse error")));
}

#[tokio::test]
async fn aliased_not_found_is_not_found() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"o": null, "rateLimit": rate(4990, 5000)},
            "errors": [{"type": "NOT_FOUND", "path": ["o"], "message": "Could not resolve"}]
        })),
    );
    let data = repo_data(&["feat".to_string()], Some("main"));
    let r = fetch_branches(&client(&gh), &token(), &me(), None, &data).await;
    assert!(matches!(r, Err(GqlError::NotFound { .. })));
}
