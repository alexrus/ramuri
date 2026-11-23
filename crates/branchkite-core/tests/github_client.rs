mod support;

use std::time::Duration;

use branchkite_core::github::client::{GitHubClient, GqlError};
use branchkite_core::github::Token;
use serde_json::json;
use support::fake_github::{rate, FakeGitHub};
use wiremock::ResponseTemplate;

const SECRET: &str = "secret-token";

fn token() -> Token {
    Token::new(SECRET.to_string())
}

fn client(gh: &FakeGitHub) -> GitHubClient {
    GitHubClient::new(gh.url(), Duration::from_secs(5))
}

async fn run(gh: &FakeGitHub) -> Result<branchkite_core::github::client::GqlResponse, GqlError> {
    client(gh).graphql(&token(), "query { x }", json!({})).await
}

#[tokio::test]
async fn bearer_header_and_rate_info() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "x",
        ResponseTemplate::new(200).set_body_json(
            json!({"data": {"viewer": {"login": "a"}, "rateLimit": rate(4999, 5000)}}),
        ),
    );
    let r = run(&gh).await.unwrap();
    let rl = r.rate.unwrap();
    assert_eq!((rl.limit, rl.remaining, rl.cost), (5000, 4999, 1));
    assert_eq!(r.data["viewer"]["login"], "a");
    assert_eq!(gh.requests()[0]["query"], "query { x }");
}

#[tokio::test]
async fn bearer_header_sent() {
    use wiremock::matchers::{header, method};
    use wiremock::{Mock, MockServer};
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(header("authorization", "Bearer secret-token"))
        .and(header("user-agent", "BranchKite"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {}})))
        .expect(1)
        .mount(&server)
        .await;
    let c = GitHubClient::new(format!("{}/graphql", server.uri()), Duration::from_secs(5));
    c.graphql(&token(), "query { x }", json!({})).await.unwrap();
}

#[tokio::test]
async fn status_401_is_unauthorized() {
    let gh = FakeGitHub::start().await;
    gh.respond("x", ResponseTemplate::new(401));
    assert!(matches!(run(&gh).await, Err(GqlError::Unauthorized)));
}

#[tokio::test]
async fn graphql_not_found_type() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "x",
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"repository": null},
            "errors": [{"type": "NOT_FOUND", "message": "Could not resolve"}]
        })),
    );
    match run(&gh).await {
        Err(GqlError::NotFound { message }) => assert_eq!(message, "Could not resolve"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn partial_object_error_kept() {
    let gh = FakeGitHub::start().await;
    gh.respond(
        "x",
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"repository": {"o1": null}, "rateLimit": rate(10, 5000)},
            "errors": [{"type": "NOT_FOUND", "message": "gone", "path": ["repository", "o1"]}]
        })),
    );
    let r = run(&gh).await.unwrap();
    assert_eq!(r.errors.len(), 1);
    assert_eq!(r.errors[0].type_.as_deref(), Some("NOT_FOUND"));
}

#[tokio::test]
async fn secondary_limit_403_and_429() {
    for status in [403u16, 429] {
        let gh = FakeGitHub::start().await;
        gh.respond(
            "x",
            ResponseTemplate::new(status).insert_header("retry-after", "60"),
        );
        match run(&gh).await {
            Err(GqlError::SecondaryLimit { retry_after }) => {
                assert_eq!(retry_after, Duration::from_secs(60))
            }
            other => panic!("{status}: {other:?}"),
        }
    }
}

#[tokio::test]
async fn remaining_zero_is_exhausted() {
    // via body rate
    let gh = FakeGitHub::start().await;
    gh.respond(
        "x",
        ResponseTemplate::new(200).set_body_json(json!({"data": {"rateLimit": rate(0, 5000)}})),
    );
    match run(&gh).await {
        Err(GqlError::Exhausted { reset_at }) => {
            assert_eq!(reset_at.unix_timestamp(), 1_795_089_600)
        }
        other => panic!("{other:?}"),
    }
    // via headers on 403
    let gh = FakeGitHub::start().await;
    gh.respond(
        "x",
        ResponseTemplate::new(403)
            .insert_header("x-ratelimit-remaining", "0")
            .insert_header("x-ratelimit-reset", "1795089600"),
    );
    match run(&gh).await {
        Err(GqlError::Exhausted { reset_at }) => {
            assert_eq!(reset_at.unix_timestamp(), 1_795_089_600)
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn server_500_and_timeout() {
    let gh = FakeGitHub::start().await;
    gh.respond("x", ResponseTemplate::new(500));
    assert!(matches!(run(&gh).await, Err(GqlError::Server(500))));

    let gh = FakeGitHub::start().await;
    gh.respond(
        "x",
        ResponseTemplate::new(200)
            .set_body_json(json!({"data": {}}))
            .set_delay(Duration::from_millis(500)),
    );
    let c = GitHubClient::new(gh.url(), Duration::from_millis(100));
    assert!(matches!(
        c.graphql(&token(), "query { x }", json!({})).await,
        Err(GqlError::Timeout)
    ));
}

#[tokio::test]
async fn network_error_is_network() {
    let c = GitHubClient::new("http://127.0.0.1:1/graphql".into(), Duration::from_secs(2));
    assert!(matches!(
        c.graphql(&token(), "query { x }", json!({})).await,
        Err(GqlError::Network(_))
    ));
}

#[tokio::test]
async fn token_never_in_error_text() {
    let cases: Vec<ResponseTemplate> = vec![
        ResponseTemplate::new(401),
        ResponseTemplate::new(500),
        ResponseTemplate::new(418),
        ResponseTemplate::new(403).insert_header("retry-after", "60"),
        ResponseTemplate::new(403)
            .insert_header("x-ratelimit-remaining", "0")
            .insert_header("x-ratelimit-reset", "1795089600"),
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"repository": null},
            "errors": [{"type": "NOT_FOUND", "message": "Could not resolve"}]
        })),
    ];
    for tpl in cases {
        let gh = FakeGitHub::start().await;
        gh.respond("x", tpl);
        let e = run(&gh).await.unwrap_err();
        assert!(!e.to_string().contains(SECRET), "{e}");
        assert!(!format!("{e:?}").contains(SECRET));
    }
    let c = GitHubClient::new("http://127.0.0.1:1/graphql".into(), Duration::from_secs(2));
    let e = c.graphql(&token(), "q", json!({})).await.unwrap_err();
    assert!(!e.to_string().contains(SECRET));
}
