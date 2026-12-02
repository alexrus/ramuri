mod support;

use std::collections::BTreeMap;

use ramuri_core::github::{
    parse_github_remote, read_remote_urls, GitHubRepoStatus, RepoGitHubState, RepoSlug,
};
use support::{with_ctx, TestRepo};

fn slug(o: &str, n: &str) -> Option<RepoSlug> {
    Some(RepoSlug {
        owner: o.into(),
        name: n.into(),
    })
}

#[test]
fn parses_https_scp_ssh() {
    for url in [
        "https://github.com/o/n",
        "https://github.com/o/n.git",
        "https://github.com/o/n/",
        "https://user@github.com/o/n.git",
        "git@github.com:o/n.git",
        "git@github.com:o/n",
        "ssh://git@github.com/o/n",
        "ssh://git@github.com:22/o/n.git",
        "http://github.com/o/n.git",
    ] {
        assert_eq!(parse_github_remote(url), slug("o", "n"), "{url}");
    }
}

#[test]
fn host_case_www_port_tolerated() {
    assert_eq!(
        parse_github_remote("HTTPS://WWW.GitHub.com:443/Own/Name.git"),
        slug("Own", "Name")
    );
}

#[test]
fn non_github_is_none() {
    for url in [
        "https://gitlab.com/o/n",
        "git@ghe.corp.com:o/n",
        "/tmp/x.git",
        "https://github.com/o",
        "https://github.com/o/n/extra",
        "ssh://git@github.com:/o/n",
        "https://github.com:/o/n",
        "git://github.com/o/n.git",
        "",
    ] {
        assert_eq!(parse_github_remote(url), None, "{url}");
    }
}

#[test]
fn slug_eq_ignore_case() {
    let a = RepoSlug {
        owner: "Own".into(),
        name: "Name".into(),
    };
    let b = RepoSlug {
        owner: "own".into(),
        name: "NAME".into(),
    };
    assert!(a.eq_ignore_case(&b));
    assert!(!a.eq_ignore_case(&RepoSlug {
        owner: "own".into(),
        name: "other".into()
    }));
}

#[test]
fn remote_urls_read() {
    let repo = TestRepo::new();
    assert!(with_ctx(&repo, read_remote_urls).unwrap().is_empty());
    repo.git(&["remote", "add", "origin", "https://github.com/o/n.git"]);
    repo.git(&["remote", "add", "upstream", "git@github.com:u/n.git"]);
    let urls = with_ctx(&repo, read_remote_urls).unwrap();
    let want = BTreeMap::from([
        (
            "origin".to_string(),
            "https://github.com/o/n.git".to_string(),
        ),
        ("upstream".to_string(), "git@github.com:u/n.git".to_string()),
    ]);
    assert_eq!(urls, want);
}

#[test]
fn remote_urls_error_on_broken_config() {
    let repo = TestRepo::new();
    let config = repo.path().join(".git/config");
    let r = with_ctx(&repo, |ctx| {
        // Unterminated section header: git exits 128, not 1.
        std::fs::write(&config, "[remote \"origin\"\n\turl = x\n").unwrap();
        read_remote_urls(ctx)
    });
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn status_serializes_camel_case() {
    let status = GitHubRepoStatus {
        repo_id: ramuri_core::RepoId(1),
        fetched_at: None,
        state: RepoGitHubState::Unavailable {
            message: "x".into(),
        },
        stale: false,
        repo: None,
        branches: BTreeMap::new(),
    };
    let v = serde_json::to_value(&status).unwrap();
    assert_eq!(v["repoId"], 1);
    assert!(v.get("fetchedAt").is_some());
    assert_eq!(
        v["state"],
        serde_json::json!({"kind": "unavailable", "message": "x"})
    );
}
