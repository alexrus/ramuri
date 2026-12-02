//! Reads the GitHub token from the `gh` CLI. The token is never logged,
//! persisted or shown: `Debug` is redacted and there is no `Display`.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::env::ProcEnv;

/// A GitHub access token. The only accessor is [`Token::bearer`].
#[derive(Clone)]
pub struct Token(String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(***)")
    }
}

impl Token {
    /// Wraps a raw token string. For tests and the service; never log the input.
    pub fn new(s: String) -> Token {
        Token(s)
    }

    /// The `Authorization` header value. `pub` (not `pub(crate)`) only so
    /// integration tests can check it.
    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.0)
    }
}

/// Why no token could be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthProbe {
    GhMissing,
    SignedOut,
}

/// Runs `gh auth token --hostname github.com`. A hang past `timeout` kills
/// the child and counts as signed out.
pub async fn read_token(env: &ProcEnv, timeout: Duration) -> Result<Token, AuthProbe> {
    let gh = env.find_executable("gh").ok_or(AuthProbe::GhMissing)?;
    let mut cmd = Command::new(&gh);
    cmd.args(["auth", "token", "--hostname", "github.com"])
        .env("PATH", &env.path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let child = cmd.spawn().map_err(|e| {
        eprintln!(
            "Ramuri: gh auth token: could not start {}: {e}",
            gh.display()
        );
        AuthProbe::SignedOut
    })?;
    let out = tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| {
            eprintln!("Ramuri: gh auth token: no answer after {timeout:?}");
            AuthProbe::SignedOut
        })?
        .map_err(|e| {
            eprintln!("Ramuri: gh auth token: {e}");
            AuthProbe::SignedOut
        })?;
    if !out.status.success() {
        return Err(AuthProbe::SignedOut);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let token = text.trim();
    if token.is_empty() {
        return Err(AuthProbe::SignedOut);
    }
    Ok(Token(token.to_string()))
}
