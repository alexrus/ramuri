//! GraphQL client for the GitHub API. The token goes only into the
//! `Authorization` header; error text is built from statuses and error kinds,
//! never from request data.

use std::time::Duration;

use reqwest::header::{HeaderMap, AUTHORIZATION, USER_AGENT};
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{json, Value};
use thiserror::Error;
use time::OffsetDateTime;

use super::auth::Token;

/// Production endpoint.
pub const API_URL: &str = "https://api.github.com/graphql";

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateInfo {
    pub limit: u32,
    pub remaining: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub reset_at: OffsetDateTime,
    pub cost: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GqlErrorItem {
    #[serde(rename = "type", default)]
    pub type_: Option<String>,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub path: Option<Vec<Value>>,
}

#[derive(Clone, Debug)]
pub struct GqlResponse {
    pub data: Value,
    pub rate: Option<RateInfo>,
    pub errors: Vec<GqlErrorItem>,
}

#[derive(Clone, Debug, Error)]
pub enum GqlError {
    #[error("network error: {0}")]
    Network(String),
    #[error("GitHub server error (HTTP {0})")]
    Server(u16),
    #[error("GitHub rejected the token (HTTP 401)")]
    Unauthorized,
    #[error("not found: {message}")]
    NotFound { message: String },
    #[error("GitHub secondary rate limit, retry after {} s", .retry_after.as_secs())]
    SecondaryLimit { retry_after: Duration },
    #[error("GitHub rate limit exhausted until {reset_at}")]
    Exhausted { reset_at: OffsetDateTime },
    #[error("request timed out")]
    Timeout,
    /// A 2xx answer without data, or data missing what the query asked for.
    #[error("GitHub query failed: {0}")]
    Query(String),
}

#[derive(Clone)]
pub struct GitHubClient {
    http: reqwest::Client,
    api_url: String,
}

impl GitHubClient {
    pub fn new(api_url: String, timeout: Duration) -> GitHubClient {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .expect("build http client");
        GitHubClient { http, api_url }
    }

    pub async fn graphql(
        &self,
        token: &Token,
        query: &str,
        vars: Value,
    ) -> Result<GqlResponse, GqlError> {
        let resp = self
            .http
            .post(&self.api_url)
            .header(AUTHORIZATION, token.bearer())
            .header(USER_AGENT, "BranchKite")
            .json(&json!({ "query": query, "variables": vars }))
            .send()
            .await
            .map_err(map_transport)?;
        let status = resp.status();
        let headers = resp.headers().clone();
        if !status.is_success() {
            return Err(map_status(status, &headers));
        }
        let body: Value = resp.json().await.map_err(map_transport)?;
        let data = body.get("data").cloned().unwrap_or(Value::Null);
        let rate = data
            .get("rateLimit")
            .and_then(|r| serde_json::from_value::<RateInfo>(r.clone()).ok());
        let errors: Vec<GqlErrorItem> = body
            .get("errors")
            .and_then(|e| serde_json::from_value(e.clone()).ok())
            .unwrap_or_default();
        if data.get("repository").is_some_and(Value::is_null) {
            if let Some(e) = errors
                .iter()
                .find(|e| e.type_.as_deref() == Some("NOT_FOUND"))
            {
                return Err(GqlError::NotFound {
                    message: e.message.clone(),
                });
            }
        }
        if let Some(r) = rate.as_ref().filter(|r| r.remaining == 0) {
            return Err(GqlError::Exhausted {
                reset_at: r.reset_at,
            });
        }
        Ok(GqlResponse { data, rate, errors })
    }
}

/// Error text from the kind only: reqwest's own Display includes the URL.
fn map_transport(e: reqwest::Error) -> GqlError {
    if e.is_timeout() {
        GqlError::Timeout
    } else if e.is_connect() {
        GqlError::Network("connection failed".into())
    } else if e.is_decode() || e.is_body() {
        GqlError::Network("malformed response".into())
    } else {
        GqlError::Network("request failed".into())
    }
}

fn header_u64(h: &HeaderMap, name: &str) -> Option<u64> {
    h.get(name)?.to_str().ok()?.trim().parse().ok()
}

fn map_status(status: StatusCode, h: &HeaderMap) -> GqlError {
    if status == StatusCode::UNAUTHORIZED {
        return GqlError::Unauthorized;
    }
    if status == StatusCode::FORBIDDEN || status == StatusCode::TOO_MANY_REQUESTS {
        if h.contains_key("retry-after") {
            let secs = header_u64(h, "retry-after").unwrap_or(60);
            return GqlError::SecondaryLimit {
                retry_after: Duration::from_secs(secs),
            };
        }
        if header_u64(h, "x-ratelimit-remaining") == Some(0) {
            let reset_at = header_u64(h, "x-ratelimit-reset")
                .and_then(|t| OffsetDateTime::from_unix_timestamp(t as i64).ok())
                .unwrap_or_else(OffsetDateTime::now_utc);
            return GqlError::Exhausted { reset_at };
        }
    }
    GqlError::Server(status.as_u16())
}

/// `data[alias]` when present. A null or missing alias is `NotFound` when a
/// NOT_FOUND error points at it, else a `Query` error.
pub(crate) fn require_alias<'a>(resp: &'a GqlResponse, alias: &str) -> Result<&'a Value, GqlError> {
    if let Some(v) = resp.data.get(alias).filter(|v| !v.is_null()) {
        return Ok(v);
    }
    let not_found = resp.errors.iter().find(|e| {
        e.type_.as_deref() == Some("NOT_FOUND")
            && e.path
                .as_ref()
                .and_then(|p| p.first())
                .and_then(Value::as_str)
                == Some(alias)
    });
    if let Some(e) = not_found {
        return Err(GqlError::NotFound {
            message: e.message.clone(),
        });
    }
    let message = resp
        .errors
        .first()
        .map_or_else(|| "empty response".to_string(), |e| e.message.clone());
    Err(GqlError::Query(message))
}
