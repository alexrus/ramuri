mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use branchkite_core::github::client::GitHubClient;
use branchkite_core::github::commit_checks::{
    fetch_commit_checks, worst, CommitChecksCache, CommitResult,
};
use branchkite_core::github::{ParentRepo, RepoSlug, Token};
use branchkite_core::providers::ChecksState;
use serde_json::{json, Value};
use support::fake_github::{rate, FakeGitHub};
use time::{Duration as TimeDuration, OffsetDateTime};
use wiremock::ResponseTemplate;

fn client(gh: &FakeGitHub) -> GitHubClient {
    GitHubClient::new(gh.url(), Duration::from_secs(5))
}

fn token() -> Token {
    Token::new("secret-token".to_string())
}

fn origin() -> RepoSlug {
    RepoSlug {
        owner: "me".into(),
        name: "r".into(),
    }
}

fn parent() -> ParentRepo {
    ParentRepo {
        owner: "up".into(),
        name: "r".into(),
        default_branch: "main".into(),
    }
}

fn obj(state: Option<&str>) -> Value {
    json!({"committedDate": "2026-11-19T10:00:00Z",
           "statusCheckRollup": state.map(|s| json!({"state": s}))})
}

fn reply(o: Value, p: Option<Value>) -> ResponseTemplate {
    let mut data = json!({"o": o, "rateLimit": rate(4990, 5000)});
    if let Some(p) = p {
        data["p"] = p;
    }
    ResponseTemplate::new(200).set_body_json(json!({ "data": data }))
}

fn res(state: ChecksState, at: OffsetDateTime) -> CommitResult {
    CommitResult {
        state,
        committed_at: Some(at),
    }
}

fn shas(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn final_states_not_reasked() {
    let now = OffsetDateTime::now_utc();
    let mut cache = CommitChecksCache::default();
    let mut r = BTreeMap::new();
    r.insert("a".to_string(), res(ChecksState::Passed, now));
    r.insert("b".to_string(), res(ChecksState::Failed, now));
    r.insert("c".to_string(), res(ChecksState::None, now));
    r.insert("d".to_string(), res(ChecksState::Running, now));
    cache.merge(&r);
    assert_eq!(cache.known("a"), Some(ChecksState::Passed));
    assert_eq!(cache.known("e"), None);
    assert_eq!(
        cache.to_ask(&shas(&["a", "b", "c", "d", "e"])),
        shas(&["c", "d", "e"])
    );
}

#[test]
fn merge_reports_changes_only() {
    let now = OffsetDateTime::now_utc();
    let mut cache = CommitChecksCache::default();
    let mut r = BTreeMap::new();
    r.insert("a".to_string(), res(ChecksState::Running, now));
    r.insert("b".to_string(), res(ChecksState::Passed, now));
    let first = cache.merge(&r);
    assert_eq!(first.len(), 2);
    r.insert("a".to_string(), res(ChecksState::Passed, now));
    let second = cache.merge(&r);
    assert_eq!(second.len(), 1);
    assert_eq!(second["a"], ChecksState::Passed);
    assert!(cache.merge(&r).is_empty());
}

#[test]
fn young_unfinished() {
    let now = OffsetDateTime::now_utc();
    let mut cache = CommitChecksCache::default();
    let mut r = BTreeMap::new();
    r.insert(
        "young".to_string(),
        res(ChecksState::None, now - TimeDuration::minutes(5)),
    );
    r.insert(
        "old".to_string(),
        res(ChecksState::None, now - TimeDuration::minutes(40)),
    );
    r.insert(
        "done".to_string(),
        res(ChecksState::Passed, now - TimeDuration::minutes(1)),
    );
    cache.merge(&r);
    assert!(cache.young_unfinished(&shas(&["young"]), now));
    assert!(!cache.young_unfinished(&shas(&["old"]), now));
    assert!(!cache.young_unfinished(&shas(&["done"]), now));
    assert!(!cache.young_unfinished(&shas(&["missing"]), now));
}

#[test]
fn worst_order() {
    use ChecksState::*;
    assert_eq!(worst(Passed, Failed), Failed);
    assert_eq!(worst(Running, Failed), Failed);
    assert_eq!(worst(Passed, Running), Running);
    assert_eq!(worst(None, Passed), Passed);
    assert_eq!(worst(None, None), None);
}

#[tokio::test]
async fn over_100_rejected() {
    let gh = FakeGitHub::start().await;
    let list: Vec<String> = (0..101).map(|i| format!("{i:040}")).collect();
    let r = fetch_commit_checks(&client(&gh), &token(), &origin(), None, &list).await;
    assert!(r.is_err());
    assert!(gh.requests().is_empty());
}

#[tokio::test]
async fn fork_worst_non_none_wins() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "object(",
        reply(
            json!({"c0": obj(Some("SUCCESS")), "c1": obj(None), "c2": obj(None), "c3": null}),
            Some(
                json!({"c0": obj(Some("FAILURE")), "c1": obj(Some("SUCCESS")),
                        "c2": null, "c3": null}),
            ),
        ),
    );
    let list = shas(&["a", "b", "c", "d"]);
    let (map, rl) = fetch_commit_checks(&client(&gh), &token(), &origin(), Some(&parent()), &list)
        .await
        .unwrap();
    assert_eq!(map["a"].state, ChecksState::Failed);
    assert_eq!(map["b"].state, ChecksState::Passed);
    assert_eq!(map["c"].state, ChecksState::None);
    assert_eq!(map["d"].state, ChecksState::None);
    assert!(map["a"].committed_at.is_some());
    assert!(map["d"].committed_at.is_none());
    assert_eq!(rl.unwrap().remaining, 4990);
    let req = &gh.requests()[0];
    let q = req["query"].as_str().unwrap();
    assert!(q.contains("p: repository") && q.contains("rateLimit"));
    assert_eq!(req["variables"]["s0"], "a");
}

#[tokio::test]
async fn missing_origin_is_error() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "object(",
        ResponseTemplate::new(200).set_body_json(json!({"data": null})),
    );
    let r = fetch_commit_checks(&client(&gh), &token(), &origin(), None, &shas(&["a"])).await;
    assert!(r.is_err());
}
