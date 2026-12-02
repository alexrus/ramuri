mod support;

use std::time::Duration;

use ramuri_core::github::client::GitHubClient;
use ramuri_core::github::open_prs::{fetch_open_prs, pr_status};
use ramuri_core::github::{PrStatus, RepoSlug, Token};
use serde_json::{json, Value};
use support::fake_github::{rate, FakeGitHub};
use time::OffsetDateTime;
use wiremock::ResponseTemplate;

fn client(gh: &FakeGitHub) -> GitHubClient {
    GitHubClient::new(gh.url(), Duration::from_secs(5))
}

fn token() -> Token {
    Token::new("secret-token".to_string())
}

fn target() -> RepoSlug {
    RepoSlug {
        owner: "up".into(),
        name: "r".into(),
    }
}

#[test]
fn status_order() {
    use PrStatus::*;
    assert_eq!(pr_status(true, "CONFLICTING", Some("FAILURE"), None), Draft);
    assert_eq!(
        pr_status(false, "CONFLICTING", Some("FAILURE"), None),
        Conflicts
    );
    assert_eq!(
        pr_status(false, "MERGEABLE", Some("FAILURE"), None),
        CiFailed
    );
    assert_eq!(pr_status(false, "MERGEABLE", Some("ERROR"), None), CiFailed);
    assert_eq!(
        pr_status(
            false,
            "MERGEABLE",
            Some("PENDING"),
            Some("CHANGES_REQUESTED")
        ),
        CiRunning
    );
    assert_eq!(
        pr_status(
            false,
            "MERGEABLE",
            Some("SUCCESS"),
            Some("CHANGES_REQUESTED")
        ),
        ChangesRequested
    );
    assert_eq!(
        pr_status(false, "MERGEABLE", None, Some("REVIEW_REQUIRED")),
        AwaitingReview
    );
    assert_eq!(
        pr_status(false, "MERGEABLE", Some("SUCCESS"), Some("APPROVED")),
        ReadyToMerge
    );
    assert_eq!(
        pr_status(false, "UNKNOWN", None, Some("APPROVED")),
        ReadyToMerge
    );
    assert_eq!(pr_status(false, "UNKNOWN", None, None), ReadyToMerge);
}

fn node(number: u64, author: &str, rollup: Option<&str>) -> Value {
    json!({
        "number": number, "url": format!("https://github.com/up/r/pull/{number}"),
        "title": format!("pr {number}"), "author": {"login": author},
        "headRefName": "feat", "baseRefName": "main",
        "createdAt": "2026-11-19T10:00:00Z", "isDraft": false,
        "mergeable": "MERGEABLE", "reviewDecision": null,
        "commits": {"nodes": [{"commit": {"statusCheckRollup":
            rollup.map(|s| json!({"state": s}))}}]}
    })
}

fn reply(total: u64, nodes: Vec<Value>, review: Vec<u64>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"data": {
        "viewer": {"login": "me"},
        "r": {"pullRequests": {"totalCount": total, "nodes": nodes}},
        "rr": {"nodes": review.iter().map(|n| json!({"number": n})).collect::<Vec<_>>()},
        "rateLimit": rate(4990, 5000)
    }}))
}

#[tokio::test]
async fn mine_and_review_requested() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        reply(
            2,
            vec![node(1, "Me", Some("FAILURE")), node(2, "other", None)],
            vec![2],
        ),
    );
    let now = OffsetDateTime::now_utc();
    let (list, rl) = fetch_open_prs(&client(&gh), &token(), &target(), now)
        .await
        .unwrap();
    assert_eq!(list.viewer_login, "me");
    assert_eq!(list.fetched_at, now);
    assert!(!list.stale && !list.truncated);
    assert!(!list.review_requested_failed);
    let p1 = &list.prs[0];
    assert!(p1.mine && !p1.review_requested);
    assert_eq!(p1.status, PrStatus::CiFailed);
    assert_eq!(p1.author_login, "Me");
    let p2 = &list.prs[1];
    assert!(!p2.mine && p2.review_requested);
    assert_eq!(rl.unwrap().remaining, 4990);
    let req = &gh.requests()[0];
    assert_eq!(
        req["variables"]["q"],
        "is:pr is:open review-requested:@me repo:up/r"
    );
    assert!(!req["query"].as_str().unwrap().contains("review-requested"));
}

#[tokio::test]
async fn open_prs_truncated() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        reply(130, vec![node(1, "me", None)], vec![]),
    );
    let (list, _) = fetch_open_prs(&client(&gh), &token(), &target(), OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert!(list.truncated);
}

#[tokio::test]
async fn missing_repo_is_error() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        ResponseTemplate::new(200).set_body_json(json!({"data": null})),
    );
    let r = fetch_open_prs(&client(&gh), &token(), &target(), OffsetDateTime::now_utc()).await;
    assert!(r.is_err());
}

#[tokio::test]
async fn aliased_not_found_is_not_found() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"viewer": {"login": "me"}, "r": null, "rr": {"nodes": []}},
            "errors": [{"type": "NOT_FOUND", "path": ["r"], "message": "Could not resolve"}]
        })),
    );
    let r = fetch_open_prs(&client(&gh), &token(), &target(), OffsetDateTime::now_utc()).await;
    assert!(matches!(
        r,
        Err(ramuri_core::github::client::GqlError::NotFound { .. })
    ));
}

#[tokio::test]
async fn bad_node_dropped_rest_kept() {
    let gh = FakeGitHub::start().await;
    let mut bad = node(2, "other", None);
    bad["createdAt"] = json!("not a date");
    gh.respond(
        "pullRequests",
        reply(2, vec![node(1, "me", None), bad], vec![]),
    );
    let (list, _) = fetch_open_prs(&client(&gh), &token(), &target(), OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert_eq!(list.prs.len(), 1);
    assert_eq!(list.prs[0].number, 1);
}

#[tokio::test]
async fn review_search_failure_flags_list() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "viewer": {"login": "me"},
                "r": {"pullRequests": {"totalCount": 2,
                    "nodes": [node(1, "me", None), node(2, "other", None)]}},
                "rr": null,
                "rateLimit": rate(4990, 5000)
            },
            "errors": [{"type": "SERVICE_UNAVAILABLE", "path": ["rr"], "message": "search down"}]
        })),
    );
    let (list, _) = fetch_open_prs(&client(&gh), &token(), &target(), OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert!(list.review_requested_failed);
    assert_eq!(list.prs.len(), 2);
    assert!(list.prs.iter().all(|p| !p.review_requested));
}
