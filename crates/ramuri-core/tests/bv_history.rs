mod support;

use ramuri_core::branch_view::commit::commit_info;
use ramuri_core::branch_view::history::{
    branch_history, history_input, BranchHistory, GroupKind, HistoryMode, PAGE,
};
use ramuri_core::snapshot::{scan_repo, Head, RepoData};
use ramuri_core::{default_file_groups, FileGroupMatcher};
use support::{query_env, with_ctx, TestRepo};

fn scan(repo: &TestRepo) -> RepoData {
    scan_repo(&query_env(), repo.path(), None).unwrap()
}

fn history(repo: &TestRepo, branch: &str, cursor: Option<&str>) -> BranchHistory {
    let data = scan(repo);
    let input = history_input(&data, branch);
    with_ctx(repo, |ctx| branch_history(ctx, &input, cursor).unwrap())
}

fn kinds(h: &BranchHistory) -> Vec<GroupKind> {
    h.groups.iter().map(|g| g.kind).collect()
}

fn total(h: &BranchHistory, kind: GroupKind) -> u32 {
    h.groups.iter().find(|g| g.kind == kind).unwrap().total
}

fn shas(h: &BranchHistory, kind: GroupKind) -> Vec<String> {
    h.groups
        .iter()
        .find(|g| g.kind == kind)
        .unwrap()
        .commits
        .iter()
        .map(|c| c.sha.clone())
        .collect()
}

/// `origin` (main with a seed commit) and a clone whose `feature` tracks
/// `origin/feature`, with one pushed commit.
fn feature_pair() -> (TestRepo, TestRepo) {
    let origin = TestRepo::new();
    origin.write("seed.txt", "seed\n");
    origin.commit("seed");
    let clone = TestRepo::clone_of(&origin);
    clone.git(&["checkout", "-q", "-b", "feature"]);
    clone.write("f.txt", "f\n");
    clone.commit("f");
    clone.git(&["push", "-q", "-u", "origin", "feature"]);
    (origin, clone)
}

fn local_branch(data: &RepoData, name: &str) -> ramuri_core::snapshot::LocalBranch {
    data.local_branches
        .iter()
        .find(|b| b.name == name)
        .unwrap()
        .clone()
}

#[test]
fn groups_match_snapshot_ahead_behind() {
    let (origin, clone) = feature_pair();
    origin.git(&["checkout", "-q", "feature"]);
    for i in 0..3 {
        origin.commit(&format!("o{i}"));
    }
    origin.git(&["checkout", "-q", "main"]);
    clone.commit("l1");
    clone.commit("l2");
    clone.git(&["fetch", "-q"]);
    let up = local_branch(&scan(&clone), "feature").upstream.unwrap();
    assert_eq!((up.ahead, up.behind), (2, 3));
    let h = history(&clone, "feature", None);
    assert_eq!(
        kinds(&h),
        [
            GroupKind::NotPushed,
            GroupKind::NotPulled,
            GroupKind::Pushed
        ]
    );
    assert_eq!(total(&h, GroupKind::NotPushed), 2);
    assert_eq!(total(&h, GroupKind::NotPulled), 3);
    assert_eq!(h.next_cursor, None);
}

#[test]
fn local_merge_of_base_counts_in_not_pushed() {
    let (origin, clone) = feature_pair();
    for i in 0..4 {
        origin.commit(&format!("m{i}"));
    }
    clone.git(&["fetch", "-q"]);
    clone.git(&["checkout", "-q", "main"]);
    clone.git(&["merge", "-q", "--ff-only", "origin/main"]);
    clone.git(&["checkout", "-q", "feature"]);
    clone.git(&["merge", "-q", "-m", "merge main", "main"]);
    let ahead = local_branch(&scan(&clone), "feature")
        .upstream
        .unwrap()
        .ahead;
    assert_eq!(ahead, 5);
    let h = history(&clone, "feature", None);
    assert_eq!(total(&h, GroupKind::NotPushed), ahead);
}

#[test]
fn pushed_excludes_origin_base_when_local_base_stale() {
    let (origin, clone) = feature_pair();
    let m1 = origin.commit("m1");
    let m2 = origin.commit("m2");
    clone.git(&["fetch", "-q"]);
    clone.git(&["merge", "-q", "-m", "merge origin main", "origin/main"]);
    clone.git(&["push", "-q"]);
    let h = history(&clone, "feature", None);
    assert_eq!(kinds(&h), [GroupKind::Pushed]);
    let pushed = shas(&h, GroupKind::Pushed);
    assert_eq!(pushed.len(), 2);
    assert!(!pushed.contains(&m1) && !pushed.contains(&m2));
}

#[test]
fn no_upstream_not_pushed_is_not_in_base() {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.commit("seed");
    repo.git(&["checkout", "-q", "-b", "topic"]);
    for i in 0..3 {
        repo.commit(&format!("t{i}"));
    }
    let h = history(&repo, "topic", None);
    assert_eq!(kinds(&h), [GroupKind::NotPushed]);
    assert_eq!(total(&h, GroupKind::NotPushed), 3);
}

#[test]
fn base_mode_pages_of_100() {
    let origin = TestRepo::new();
    for i in 0..250 {
        origin.commit(&format!("c{i}"));
    }
    let clone = TestRepo::clone_of(&origin);
    let data = scan(&clone);
    assert!(matches!(
        history_input(&data, "main").mode,
        HistoryMode::Base {
            origin_base: Some(_)
        }
    ));
    let p1 = history(&clone, "main", None);
    assert_eq!(kinds(&p1), [GroupKind::Pushed]);
    assert_eq!(total(&p1, GroupKind::Pushed), 250);
    assert_eq!(p1.groups[0].commits.len(), PAGE);
    assert_eq!(p1.next_cursor.as_deref(), Some("pushed:100"));
    let p2 = history(&clone, "main", p1.next_cursor.as_deref());
    assert_eq!(p2.groups[0].commits.len(), 100);
    assert_eq!(p2.next_cursor.as_deref(), Some("pushed:200"));
    let p3 = history(&clone, "main", p2.next_cursor.as_deref());
    assert_eq!(p3.groups[0].commits.len(), 50);
    assert_eq!(p3.next_cursor, None);
}

#[test]
fn detached_single_log_group() {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.commit("seed");
    repo.git(&["checkout", "-q", "-b", "x"]);
    repo.commit("x1");
    repo.commit("x2");
    repo.git(&["checkout", "-q", "--detach", "x"]);
    let data = scan(&repo);
    assert!(matches!(data.head, Head::Detached { .. }));
    let h = history(&repo, "HEAD", None);
    assert_eq!(kinds(&h), [GroupKind::Log]);
    assert_eq!(total(&h, GroupKind::Log), 2);
}

#[test]
fn unborn_no_groups() {
    let repo = TestRepo::new();
    let data = scan(&repo);
    assert!(matches!(data.head, Head::Unborn { .. }));
    assert_eq!(history_input(&data, "main").mode, HistoryMode::Unborn);
    let h = history(&repo, "main", None);
    assert!(h.groups.is_empty());
    assert_eq!(h.next_cursor, None);
}

#[test]
fn empty_groups_omitted() {
    let (_origin, clone) = feature_pair();
    let h = history(&clone, "feature", None);
    assert_eq!(kinds(&h), [GroupKind::Pushed]);
    assert_eq!(total(&h, GroupKind::Pushed), 1);
}

fn info(repo: &TestRepo, sha: &str) -> ramuri_core::branch_view::commit::CommitInfo {
    let groups = FileGroupMatcher::new(&default_file_groups());
    with_ctx(repo, |ctx| commit_info(ctx, sha, &groups).unwrap())
}

#[test]
fn commit_files_carry_group() {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.write("e2e/old.spec.ts", "one\ntwo\nthree\nfour\n");
    repo.commit("seed");
    repo.write("src/a.test.ts", "t\n");
    repo.write("Cargo.toml", "[package]\n");
    repo.write("README.md", "r\n");
    repo.write("src/main.rs", "fn main() {}\n");
    repo.git(&["mv", "e2e/old.spec.ts", "src/moved.rs"]);
    let sha = repo.commit("second");
    let c = info(&repo, &sha);
    let g = |p: &str| c.files.iter().find(|f| f.path == p).unwrap().group;
    assert_eq!(g("src/a.test.ts"), 0);
    assert_eq!(g("Cargo.toml"), 2);
    assert_eq!(g("README.md"), 3);
    assert_eq!(g("src/main.rs"), 4);
    // Rename: new path decides.
    assert_eq!(g("src/moved.rs"), 4);
}

#[test]
fn commit_details_merge_vs_first_parent() {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.commit("seed");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("side.txt", "side\n");
    repo.commit("side");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("main.txt", "main\n");
    repo.commit("main");
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let sha = repo.git(&["rev-parse", "HEAD"]);
    let c = info(&repo, &sha);
    assert_eq!(c.parents.len(), 2);
    let paths: Vec<_> = c
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.status))
        .collect();
    assert_eq!(paths, [("side.txt", 'A')]);
}

#[test]
fn commit_details_root() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.write("d/b.txt", "b\nb\n");
    let sha = repo.commit("root");
    let c = info(&repo, &sha);
    assert!(c.parents.is_empty());
    assert_eq!(c.files.len(), 2);
    assert!(c.files.iter().all(|f| f.status == 'A'));
    let b = c.files.iter().find(|f| f.path == "d/b.txt").unwrap();
    assert_eq!((b.added, b.removed), (2, 0));
}

#[test]
fn commit_details_rename_and_binary() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\ntwo\nthree\nfour\n");
    repo.write("bin.dat", "x\0y\0z");
    repo.commit("first");
    repo.git(&["mv", "a.txt", "b.txt"]);
    repo.write("bin.dat", "x\0y\0z\0more\0");
    let sha = repo.commit("second");
    let c = info(&repo, &sha);
    let r = c.files.iter().find(|f| f.path == "b.txt").unwrap();
    assert_eq!(r.status, 'R');
    assert_eq!(r.orig_path.as_deref(), Some("a.txt"));
    assert!(!r.binary);
    let b = c.files.iter().find(|f| f.path == "bin.dat").unwrap();
    assert!(b.binary);
    assert_eq!((b.added, b.removed), (0, 0));
}

#[test]
fn subject_and_body_split() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    let sha = repo.commit("feat: x\n\nline 1\nline 2");
    let c = info(&repo, &sha);
    assert_eq!(c.subject, "feat: x");
    assert_eq!(c.body, "line 1\nline 2");
    assert_eq!(c.author_name, "Ramuri Test");
    assert_eq!(c.author_email, "test@ramuri.invalid");
}

#[test]
fn not_pulled_commit_opens() {
    let (origin, clone) = feature_pair();
    origin.git(&["checkout", "-q", "feature"]);
    let sha = origin.commit("theirs");
    origin.git(&["checkout", "-q", "main"]);
    clone.git(&["fetch", "-q"]);
    let h = history(&clone, "feature", None);
    assert_eq!(shas(&h, GroupKind::NotPulled), std::slice::from_ref(&sha));
    assert_eq!(info(&clone, &sha).subject, "theirs");
}

#[test]
fn unrelated_upstream_has_no_pushed_group() {
    let origin = TestRepo::new();
    origin.write("seed.txt", "seed\n");
    origin.commit("seed");
    let clone = TestRepo::clone_of(&origin);
    clone.git(&["checkout", "-q", "--orphan", "other"]);
    clone.commit("unrelated");
    clone.git(&["push", "-q", "origin", "other"]);
    clone.git(&["checkout", "-q", "-f", "main"]);
    clone.git(&["checkout", "-q", "-b", "feature"]);
    clone.commit("mine");
    clone.git(&["branch", "-q", "-u", "origin/other"]);
    let h = history(&clone, "feature", None);
    assert_eq!(kinds(&h), [GroupKind::NotPushed, GroupKind::NotPulled]);
}

#[test]
fn base_unrelated_to_origin_base_has_no_pushed_group() {
    let origin = TestRepo::new();
    origin.write("seed.txt", "seed\n");
    origin.commit("seed");
    let clone = TestRepo::clone_of(&origin);
    clone.git(&["checkout", "-q", "--orphan", "fresh"]);
    clone.commit("unrelated");
    clone.git(&["branch", "-q", "-D", "main"]);
    clone.git(&["branch", "-q", "-m", "main"]);
    let h = history(&clone, "main", None);
    assert_eq!(kinds(&h), [GroupKind::NotPushed, GroupKind::NotPulled]);
}

/// Amend fills the field from HEAD's sha (the UI resolves it from the
/// snapshot); a symbolic `HEAD` is refused by the hex check.
#[test]
fn head_sha_gives_full_message_for_amend() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("feat: head\n\nline 1\nline 2");
    let sha = repo.git(&["rev-parse", "HEAD"]);
    let c = info(&repo, &sha);
    assert_eq!(c.subject, "feat: head");
    assert_eq!(c.body, "line 1\nline 2");
    assert!(with_ctx(&repo, |ctx| {
        commit_info(ctx, "HEAD", &FileGroupMatcher::new(&default_file_groups()))
    })
    .is_err());
}

#[test]
fn deleted_exclude_ref_is_skipped() {
    let repo = TestRepo::new();
    repo.write("seed.txt", "seed\n");
    repo.commit("seed");
    repo.git(&["checkout", "-q", "-b", "topic"]);
    for i in 0..2 {
        repo.commit(&format!("t{i}"));
    }
    // The scan sees `main` as the base; it is gone by the time History runs.
    let data = scan(&repo);
    let input = history_input(&data, "topic");
    assert!(input.exclude.contains(&"refs/heads/main".to_owned()));
    repo.git(&["branch", "-q", "-D", "main"]);
    let h = with_ctx(&repo, |ctx| branch_history(ctx, &input, None).unwrap());
    assert_eq!(kinds(&h), [GroupKind::NotPushed]);
    assert_eq!(total(&h, GroupKind::NotPushed), 3);
}

#[test]
fn deleted_origin_base_falls_back_to_log() {
    let (_origin, clone) = feature_pair();
    clone.git(&["checkout", "-q", "main"]);
    let data = scan(&clone);
    let input = history_input(&data, "main");
    assert!(matches!(
        input.mode,
        HistoryMode::Base {
            origin_base: Some(_)
        }
    ));
    clone.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    let h = with_ctx(&clone, |ctx| branch_history(ctx, &input, None).unwrap());
    assert_eq!(kinds(&h), [GroupKind::Log]);
}
