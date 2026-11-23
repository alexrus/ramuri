//! Fake GitHub GraphQL server (wiremock on 127.0.0.1) for tests.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

type Rule = (String, ResponseTemplate);

/// Matches by query substring (latest registration wins) and records bodies.
/// A custom `Respond` so Task 7 can add a concurrency high-water mark.
struct Router {
    rules: Arc<Mutex<Vec<Rule>>>,
    bodies: Arc<Mutex<Vec<Value>>>,
}

impl Respond for Router {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
        let query = body["query"].as_str().unwrap_or("").to_string();
        self.bodies.lock().unwrap().push(body);
        let tpl = self
            .rules
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(m, _)| query.contains(m.as_str()))
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| ResponseTemplate::new(404));
        tpl
    }
}

pub struct FakeGitHub {
    server: MockServer,
    rules: Arc<Mutex<Vec<Rule>>>,
    bodies: Arc<Mutex<Vec<Value>>>,
}

impl FakeGitHub {
    pub async fn start() -> FakeGitHub {
        let server = MockServer::builder()
            .listener(std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback"))
            .start()
            .await;
        let rules = Arc::new(Mutex::new(Vec::new()));
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let router = Router {
            rules: rules.clone(),
            bodies: bodies.clone(),
        };
        Mock::given(method("POST"))
            .respond_with(router)
            .mount(&server)
            .await;
        FakeGitHub {
            server,
            rules,
            bodies,
        }
    }

    pub fn url(&self) -> String {
        format!("{}/graphql", self.server.uri())
    }

    /// Answer queries containing `matcher` with `template`. Latest wins.
    pub fn respond(&self, matcher: &str, template: ResponseTemplate) {
        self.rules
            .lock()
            .unwrap()
            .push((matcher.to_string(), template));
    }

    /// Request bodies received so far.
    pub fn requests(&self) -> Vec<Value> {
        self.bodies.lock().unwrap().clone()
    }
}

/// The `rateLimit` JSON object.
pub fn rate(remaining: u32, limit: u32) -> Value {
    json!({"limit": limit, "remaining": remaining, "resetAt": "2026-11-19T12:00:00Z", "cost": 1})
}
