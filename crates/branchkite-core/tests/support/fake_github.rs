//! Fake GitHub GraphQL server (wiremock on 127.0.0.1) for tests.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

struct Rule {
    /// Substring of the query.
    matcher: String,
    /// Substring of the serialized variables, when set.
    vars: Option<String>,
    template: ResponseTemplate,
    /// Answers left; `None` = unlimited.
    times: Option<usize>,
}

#[derive(Default)]
struct State {
    rules: Vec<Rule>,
    bodies: Vec<Value>,
    /// Delay added to every answer.
    delay: Duration,
    /// When each request arrived and when its answer was due.
    spans: Vec<(Instant, Instant)>,
}

/// Matches by query substring (latest registration wins) and records bodies.
/// A custom `Respond` so the service tests can measure concurrency.
struct Router {
    state: Arc<Mutex<State>>,
}

impl Respond for Router {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
        let query = body["query"].as_str().unwrap_or("").to_string();
        let vars = body["variables"].to_string();
        let mut s = self.state.lock().unwrap();
        s.bodies.push(body);
        let delay = s.delay;
        let now = Instant::now();
        s.spans.push((now, now + delay));
        let found = s.rules.iter_mut().rev().find(|r| {
            r.times != Some(0)
                && query.contains(r.matcher.as_str())
                && r.vars.as_ref().is_none_or(|v| vars.contains(v.as_str()))
        });
        let tpl = match found {
            Some(rule) => {
                if let Some(n) = rule.times.as_mut() {
                    *n -= 1;
                }
                rule.template.clone()
            }
            None => ResponseTemplate::new(404),
        };
        if delay.is_zero() {
            tpl
        } else {
            tpl.set_delay(delay)
        }
    }
}

pub struct FakeGitHub {
    server: MockServer,
    state: Arc<Mutex<State>>,
}

impl FakeGitHub {
    pub async fn start() -> FakeGitHub {
        let server = MockServer::builder()
            .listener(std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback"))
            .start()
            .await;
        let state = Arc::new(Mutex::new(State::default()));
        let router = Router {
            state: state.clone(),
        };
        Mock::given(method("POST"))
            .respond_with(router)
            .mount(&server)
            .await;
        FakeGitHub { server, state }
    }

    pub fn url(&self) -> String {
        format!("{}/graphql", self.server.uri())
    }

    fn push(
        &self,
        matcher: &str,
        vars: Option<&str>,
        template: ResponseTemplate,
        times: Option<usize>,
    ) {
        self.state.lock().unwrap().rules.push(Rule {
            matcher: matcher.to_string(),
            vars: vars.map(str::to_string),
            template,
            times,
        });
    }

    /// Answer queries containing `matcher` with `template`. Latest wins.
    pub fn respond(&self, matcher: &str, template: ResponseTemplate) {
        self.push(matcher, None, template, None);
    }

    /// Like [`Self::respond`], but only when the JSON of the variables contains `vars`.
    pub fn respond_vars(&self, matcher: &str, vars: &str, template: ResponseTemplate) {
        self.push(matcher, Some(vars), template, None);
    }

    /// Like [`Self::respond`], but for the next `times` matching requests only.
    pub fn respond_times(&self, matcher: &str, template: ResponseTemplate, times: usize) {
        self.push(matcher, None, template, Some(times));
    }

    /// Delays every later answer by `d`.
    pub fn set_delay(&self, d: Duration) {
        self.state.lock().unwrap().delay = d;
    }

    /// Request bodies received so far.
    pub fn requests(&self) -> Vec<Value> {
        self.state.lock().unwrap().bodies.clone()
    }

    /// Most requests ever in flight at once, counting each one from its
    /// arrival until its delayed answer was due (meaningful with a delay set).
    pub fn max_in_flight(&self) -> usize {
        let s = self.state.lock().unwrap();
        s.spans
            .iter()
            .map(|(at, _)| {
                s.spans
                    .iter()
                    .filter(|(start, end)| start <= at && at < end)
                    .count()
            })
            .max()
            .unwrap_or(0)
    }
}

/// The `rateLimit` JSON object.
pub fn rate(remaining: u32, limit: u32) -> Value {
    json!({"limit": limit, "remaining": remaining, "resetAt": "2026-11-19T12:00:00Z", "cost": 1})
}
