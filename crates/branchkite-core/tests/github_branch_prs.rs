mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use branchkite_core::github::branch_prs::fetch_branch_prs;
use branchkite_core::github::client::GitHubClient;
use branchkite_core::github::{PrState, RemoteRef, Token};
use serde_json::{json, Value};
use support::fake_github::{rate, FakeGitHub};
use wiremock::ResponseTemplate;

fn client(gh: &FakeGitHub) -> GitHubClient {
    GitHubClient::new(gh.url(), Duration::from_secs(5))
}

fn token() -> Token {
    Token::new("secret-token".to_string())
}

fn rref(remote: &str, name: &str) -> RemoteRef {
    RemoteRef {
        remote: remote.into(),
        name: name.into(),
    }
}

fn pr_node(number: u64, state: &str, head: (&str, &str)) -> Value {
    json!({
        "number": number, "url": format!("https://github.com/x/y/pull/{number}"),
        "title": "t", "state": state, "isDraft": true,
        "createdAt": "2026-11-19T10:00:00Z", "baseRefName": "main",
        "headRefOid": "c".repeat(40),
        "headRepository": {"owner": {"login": head.0}, "name": head.1},
        "commits": {"nodes": []}
    })
}

fn urls() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("origin".to_string(), "git@github.com:me/r.git".to_string()),
        (
            "upstream".to_string(),
            "https://github.com/up/r.git".to_string(),
        ),
        ("lab".to_string(), "git@gitlab.com:me/r.git".to_string()),
    ])
}

fn reply(o: Value) -> ResponseTemplate {
    ResponseTemplate::new(200)
        .set_body_json(json!({"data": {"o": o, "rateLimit": rate(4990, 5000)}}))
}

#[tokio::test]
async fn branch_prs_keyed_by_remote() {
    let gh = FakeGitHub::start().await;
    // Request for origin's head repo `me/r` and for `up/r` differ by $oo.
    gh.respond(
        "pullRequests",
        reply(json!({"b0": {"nodes": [
            pr_node(1, "OPEN", ("me", "r")),
            pr_node(2, "MERGED", ("up", "r")),
        ]}})),
    );
    let refs = [rref("origin", "foo"), rref("upstream", "foo")];
    let map = fetch_branch_prs(&client(&gh), &token(), &urls(), None, None, &refs)
        .await
        .unwrap();
    let o = map["origin/foo"].as_ref().unwrap();
    assert_eq!((o.number, o.state, o.is_draft), (1, PrState::Open, true));
    let u = map["upstream/foo"].as_ref().unwrap();
    assert_eq!((u.number, u.state), (2, PrState::Merged));
    let reqs = gh.requests();
    assert_eq!(reqs.len(), 2);
    let owners: Vec<&Value> = reqs.iter().map(|r| &r["variables"]["oo"]).collect();
    assert!(owners.contains(&&json!("me")) && owners.contains(&&json!("up")));
    assert_eq!(reqs[0]["variables"]["h0"], "foo");
}

#[tokio::test]
async fn gitlab_remote_none_without_request() {
    let gh = FakeGitHub::start().await;
    let refs = [rref("lab", "foo"), rref("nope", "bar")];
    let map = fetch_branch_prs(&client(&gh), &token(), &urls(), None, None, &refs)
        .await
        .unwrap();
    assert_eq!(map.len(), 2);
    assert!(map["lab/foo"].is_none() && map["nope/bar"].is_none());
    assert!(gh.requests().is_empty());
}

#[tokio::test]
async fn branch_prs_head_repo_not_found_is_none() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "pullRequests",
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"o": null, "rateLimit": rate(4990, 5000)},
            "errors": [{"type": "NOT_FOUND", "path": ["o"], "message": "Could not resolve"}]
        })),
    );
    let refs = [rref("upstream", "foo")];
    let map = fetch_branch_prs(&client(&gh), &token(), &urls(), None, None, &refs)
        .await
        .unwrap();
    assert!(map["upstream/foo"].is_none());
}
