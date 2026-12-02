mod support;

use ramuri_core::branch_view::graph::{
    repo_graph, GraphRefKind, GraphScope, RepoGraphPage, GRAPH_PAGE,
};
use support::{with_ctx, TestRepo};

fn first(repo: &TestRepo, scope: &GraphScope) -> RepoGraphPage {
    with_ctx(repo, |ctx| {
        repo_graph(ctx, scope, None, 0, GRAPH_PAGE).unwrap()
    })
}

fn shas(page: &RepoGraphPage) -> Vec<String> {
    page.commits.iter().map(|c| c.sha.clone()).collect()
}

/// Origin with one commit and a clone of it.
fn pair() -> (TestRepo, TestRepo) {
    let origin = TestRepo::new();
    origin.write("a.txt", "a\n");
    origin.commit("seed");
    let clone = TestRepo::clone_of(&origin);
    (origin, clone)
}

#[test]
fn linear_history_newest_first() {
    let repo = TestRepo::new();
    let a = repo.commit("a");
    let b = repo.commit("b");
    let c = repo.commit("c");
    let page = first(&repo, &GraphScope::All);
    assert_eq!(shas(&page), [c.clone(), b.clone(), a.clone()]);
    assert_eq!(page.commits[0].parents, std::slice::from_ref(&b));
    assert_eq!(page.commits[1].parents, [a]);
    assert!(page.commits[2].parents.is_empty());
    assert_eq!(page.commits[0].subject, "c");
    assert_eq!(page.commits[0].author_name, "Ramuri Test");
    assert_eq!(page.commits[0].author_email, "test@ramuri.invalid");
    assert_eq!(page.next_offset, None);
}

#[test]
fn fork_and_merge_topo_order() {
    let repo = TestRepo::new();
    repo.commit("base");
    repo.git(&["checkout", "-q", "-b", "f"]);
    repo.commit("on f");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("on main");
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge f", "f"]);
    let page = first(&repo, &GraphScope::All);
    assert_eq!(page.commits.len(), 4);
    assert_eq!(page.commits[0].parents.len(), 2);
    let order = shas(&page);
    for (i, c) in page.commits.iter().enumerate() {
        for p in &c.parents {
            let pi = order.iter().position(|s| s == p).unwrap();
            assert!(i < pi, "{} must precede parent {}", c.subject, p);
        }
    }
}

#[test]
fn refs_are_peeled_and_named() {
    let (_origin, clone) = pair();
    clone.git(&["checkout", "-q", "-b", "feat/a/b"]);
    let c1 = clone.commit("c1");
    clone.git(&["tag", "-a", "-m", "v1", "v1"]);
    let c2 = clone.commit("c2");
    clone.git(&["tag", "v2"]);
    clone.write("blob.txt", "blob\n");
    let blob = clone.git(&["hash-object", "-w", "blob.txt"]);
    clone.git(&["tag", "blobtag", &blob]);
    clone.git(&["checkout", "-q", "main"]);
    let page = first(&clone, &GraphScope::All);
    let refs = page.refs.unwrap();
    let find = |n: &str| refs.iter().find(|r| r.name == n);
    let f = find("feat/a/b").unwrap();
    assert_eq!(f.kind, GraphRefKind::Local);
    assert_eq!(f.sha, c2);
    assert!(!f.is_head);
    assert_eq!(find("origin/main").unwrap().kind, GraphRefKind::Remote);
    let v1 = find("v1").unwrap();
    assert_eq!(v1.kind, GraphRefKind::Tag);
    assert_eq!(v1.sha, c1);
    assert_eq!(find("v2").unwrap().sha, c2);
    assert!(find("blobtag").is_none());
    assert!(find("origin/HEAD").is_none());
    let main = find("main").unwrap();
    assert!(main.is_head);
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
}

#[test]
fn unpushed_only_with_remotes() {
    let (_origin, clone) = pair();
    let sha = clone.commit("local");
    assert_eq!(first(&clone, &GraphScope::All).unpushed, Some(vec![sha]));
    let solo = TestRepo::new();
    solo.commit("x");
    assert_eq!(first(&solo, &GraphScope::All).unpushed, Some(vec![]));
}

#[test]
fn scopes_pick_tips() {
    let (origin, clone) = pair();
    clone.git(&["checkout", "-q", "-b", "f"]);
    let f = clone.commit("on f");
    clone.git(&["checkout", "-q", "main"]);
    let remote_only = origin.commit("origin only");
    clone.git(&["fetch", "-q"]);
    let all = first(&clone, &GraphScope::All);
    assert!(shas(&all).contains(&remote_only));
    assert!(all.tips.contains(&remote_only));
    let local = first(&clone, &GraphScope::Local);
    assert!(!shas(&local).contains(&remote_only));
    let this = first(&clone, &GraphScope::ThisBranch { name: "f".into() });
    assert_eq!(this.tips, std::slice::from_ref(&f));
    assert_eq!(this.commits[0].sha, f);
    assert_eq!(this.commits.len(), 2);
}

#[test]
fn later_pages_use_pinned_tips() {
    let repo = TestRepo::new();
    for i in 0..5 {
        repo.commit(&format!("c{i}"));
    }
    let (p1, p2_expected) = with_ctx(&repo, |ctx| {
        let p1 = repo_graph(ctx, &GraphScope::All, None, 0, 2).unwrap();
        let p2 = repo_graph(ctx, &GraphScope::All, Some(&p1.tips), 2, 2).unwrap();
        (p1, p2)
    });
    assert_eq!(p1.next_offset, Some(2));
    repo.commit("new");
    let p2 = with_ctx(&repo, |ctx| {
        repo_graph(ctx, &GraphScope::All, Some(&p1.tips), 2, 2).unwrap()
    });
    assert_eq!(p2, p2_expected);
    assert!(p2.refs.is_none());
    assert!(p2.unpushed.is_none());
    assert!(p2.detached_head.is_none());
    assert_eq!(p2.tips, p1.tips);
    assert_eq!(p2.next_offset, Some(4));
}

#[test]
fn unborn_repo_gives_empty_page() {
    let repo = TestRepo::new();
    let page = first(&repo, &GraphScope::All);
    assert!(page.commits.is_empty());
    assert!(page.tips.is_empty());
    assert_eq!(page.next_offset, None);
}

#[test]
fn detached_head_is_a_tip() {
    let repo = TestRepo::new();
    repo.commit("on main");
    assert_eq!(first(&repo, &GraphScope::All).detached_head, None);
    repo.git(&["checkout", "-q", "--detach"]);
    let d = repo.commit("d");
    let page = first(&repo, &GraphScope::All);
    assert!(page.tips.contains(&d));
    assert_eq!(page.commits[0].sha, d);
    assert_eq!(page.detached_head, Some(d));
}

#[test]
fn this_branch_head_resolves_detached_head() {
    let repo = TestRepo::new();
    repo.commit("on main");
    repo.git(&["checkout", "-q", "--detach"]);
    let d = repo.commit("d");
    let page = first(
        &repo,
        &GraphScope::ThisBranch {
            name: "HEAD".into(),
        },
    );
    assert_eq!(page.tips, [d]);
}

#[test]
fn rejects_non_sha_tips() {
    let repo = TestRepo::new();
    repo.commit("a");
    let out = repo.path().join("x-out");
    let bad = vec![format!("--output={}", out.display())];
    let err = with_ctx(&repo, |ctx| {
        repo_graph(ctx, &GraphScope::All, Some(&bad), 0, 10).unwrap_err()
    });
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert!(!out.exists());
}

#[test]
fn zero_page_size_ends_paging() {
    let repo = TestRepo::new();
    repo.commit("a");
    let page = with_ctx(&repo, |ctx| {
        repo_graph(ctx, &GraphScope::All, None, 0, 0).unwrap()
    });
    assert!(page.commits.is_empty());
    assert_eq!(page.next_offset, None);
}

#[test]
fn this_branch_head_on_unborn_repo_is_empty() {
    let repo = TestRepo::new();
    let page = first(
        &repo,
        &GraphScope::ThisBranch {
            name: "HEAD".into(),
        },
    );
    assert!(page.commits.is_empty());
    assert!(page.tips.is_empty());
    assert_eq!(page.next_offset, None);
}

#[test]
fn bad_record_does_not_end_paging() {
    let repo = TestRepo::new();
    let mut good: Vec<String> = (0..4).map(|i| repo.commit(&format!("c{i}"))).collect();
    // a \x1f in the author name shifts the fields: the record cannot be parsed
    repo.git(&[
        "-c",
        "user.name=bad\u{1f}name",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "bad",
    ]);
    let bad = repo.git(&["rev-parse", "HEAD"]);
    good.push(repo.commit("c4"));
    good.reverse();
    let mut seen = Vec::new();
    let mut offsets = Vec::new();
    with_ctx(&repo, |ctx| {
        let p1 = repo_graph(ctx, &GraphScope::All, None, 0, 2).unwrap();
        seen.extend(shas(&p1));
        let mut next = p1.next_offset;
        while let Some(off) = next {
            offsets.push(off);
            let p = repo_graph(ctx, &GraphScope::All, Some(&p1.tips), off, 2).unwrap();
            seen.extend(shas(&p));
            next = p.next_offset;
        }
    });
    assert!(!seen.contains(&bad));
    assert_eq!(seen, good);
    assert_eq!(offsets, [2, 4, 6]);
}

#[test]
fn many_tips_go_through_stdin() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let repo = TestRepo::new();
    let n = 30_000;
    let mut script = String::new();
    for i in 0..n {
        script.push_str(&format!(
            "commit refs/heads/main\nmark :{}\ncommitter A <a@x> 1700000000 +0000\ndata 0\n\n",
            i + 1
        ));
    }
    let mut child = Command::new("git")
        .current_dir(repo.path())
        .args(["fast-import", "--quiet"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
    let tips: Vec<String> = repo
        .git(&["rev-list", "main"])
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(tips.len(), n);
    let page = with_ctx(&repo, |ctx| {
        repo_graph(ctx, &GraphScope::All, Some(&tips), 0, 3).unwrap()
    });
    assert_eq!(shas(&page), tips[..3]);
    assert_eq!(page.next_offset, Some(3));
}
