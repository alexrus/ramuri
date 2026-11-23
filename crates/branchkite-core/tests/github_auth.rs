mod support;

use std::time::{Duration, Instant};

use branchkite_core::github::{read_token, AuthProbe};
use branchkite_core::ProcEnv;
use support::fake_cli::{fake_cli, recorded_args};

fn env_with_path(dir: &std::path::Path) -> ProcEnv {
    ProcEnv {
        path: dir.as_os_str().to_owned(),
        shell: "/bin/sh".into(),
        git: "/usr/bin/git".into(),
    }
}

const T: Duration = Duration::from_secs(5);

#[tokio::test]
async fn gh_missing() {
    let dir = tempfile::tempdir().unwrap();
    let r = read_token(&env_with_path(dir.path()), T).await;
    assert_eq!(r.unwrap_err(), AuthProbe::GhMissing);
}

#[tokio::test]
async fn gh_nonzero_is_signed_out() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "gh", "exit 1");
    let r = read_token(&env_with_path(dir.path()), T).await;
    assert_eq!(r.unwrap_err(), AuthProbe::SignedOut);
}

#[tokio::test]
async fn gh_empty_is_signed_out() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "gh", "printf '  \\n'");
    let r = read_token(&env_with_path(dir.path()), T).await;
    assert_eq!(r.unwrap_err(), AuthProbe::SignedOut);
}

#[tokio::test]
async fn gh_token_trimmed_and_args_exact() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "gh", "printf 'abc\\n'");
    let t = read_token(&env_with_path(dir.path()), T).await.unwrap();
    assert_eq!(t.bearer(), "Bearer abc");
    assert_eq!(
        recorded_args(dir.path()),
        ["auth", "token", "--hostname", "github.com"]
    );
}

#[tokio::test]
async fn gh_hang_times_out() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "gh", "sleep 5");
    let start = Instant::now();
    let r = read_token(&env_with_path(dir.path()), Duration::from_millis(200)).await;
    assert_eq!(r.unwrap_err(), AuthProbe::SignedOut);
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn token_debug_redacted() {
    let dir = tempfile::tempdir().unwrap();
    fake_cli(dir.path(), "gh", "printf 'abc\\n'");
    let t = read_token(&env_with_path(dir.path()), T).await.unwrap();
    let s = format!("{:?}", t);
    assert!(!s.contains("abc"));
    assert_eq!(s, "Token(***)");
}
