//! `get_branch_details` / `read_commits`: commit summaries cached by SHA.

mod support;

use std::sync::Arc;
use std::time::Duration;

use ramuri_core::{read_commits, Core, CoreEvent, CoreOptions, RepoId, SnapshotStatus, Tuning};
use support::sink::RecordingSink;
use support::{with_ctx, TestRepo};

const WAIT: Duration = Duration::from_secs(15);

struct Fixture {
    rt: tokio::runtime::Runtime,
    core: Core,
    id: RepoId,
    _data: tempfile::TempDir,
}

impl Fixture {
    fn shutdown(self) {
        self.rt.block_on(self.core.shutdown());
    }
}

fn open(repo: &TestRepo) -> Fixture {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::new());
    let options = CoreOptions {
        tuning: Tuning {
            debounce_quiet: Duration::from_millis(20),
            debounce_max: Duration::from_millis(80),
            ..Tuning::default()
        },
        ..CoreOptions::default()
    };
    let core = {
        let _guard = rt.enter();
        Core::start_with(data.path().to_path_buf(), sink.clone(), None, options).unwrap()
    };
    core.update_settings(serde_json::json!({ "autoFetchIntervalMin": 0 }))
        .unwrap();
    let result = core.add_repos(&[repo.path().to_path_buf()]);
    assert_eq!(result.added.len(), 1, "{result:?}");
    let id = result.added[0].id;
    sink.wait_for(
        |e| {
            matches!(e, CoreEvent::RepoSnapshot(s)
                if s.repo_id == id && s.status == SnapshotStatus::Fresh && !s.scanning)
        },
        WAIT,
    );
    Fixture {
        rt,
        core,
        id,
        _data: data,
    }
}

fn one_commit() -> TestRepo {
    let repo = TestRepo::new();
    repo.write("a.txt", "x\n");
    repo.commit("hello world");
    repo
}

#[test]
fn reads_author_and_subject() {
    let repo = one_commit();
    let sha = repo.git(&["rev-parse", "HEAD"]);
    let fmt = repo.git(&["log", "-1", "--format=%an/%ae/%s/%at"]);
    let p: Vec<&str> = fmt.trim().split('/').collect();
    let got = with_ctx(&repo, |ctx| read_commits(ctx, std::slice::from_ref(&sha)));
    let c = &got[&sha];
    assert_eq!(c.author_name, p[0]);
    assert_eq!(c.author_email, p[1]);
    assert_eq!(c.subject, p[2]);
    assert_eq!(c.author_time, p[3].parse::<i64>().unwrap());
}

#[test]
fn unknown_sha_omitted() {
    let repo = one_commit();
    let shas = vec!["0".repeat(40), "zz".to_string()];
    let got = with_ctx(&repo, |ctx| read_commits(ctx, &shas));
    assert!(got.is_empty());
    let f = open(&repo);
    let r = f.core.get_branch_details(f.id, shas).unwrap();
    assert!(r.value.commits.is_empty());
    f.shutdown();
}

#[test]
fn mixed_known_unknown() {
    let repo = one_commit();
    let known = repo.git(&["rev-parse", "HEAD"]);
    let shas = vec![known.clone(), "0".repeat(40)];
    let got = with_ctx(&repo, |ctx| read_commits(ctx, &shas));
    assert_eq!(got.keys().collect::<Vec<_>>(), vec![&known]);
}

#[test]
fn tree_sha_omitted() {
    let repo = one_commit();
    let tree = repo.git(&["rev-parse", "HEAD^{tree}"]);
    let got = with_ctx(&repo, |ctx| read_commits(ctx, &[tree]));
    assert!(got.is_empty());
}

#[test]
fn cached_second_call_same_result() {
    let repo = one_commit();
    let sha = repo.git(&["rev-parse", "HEAD"]);
    let f = open(&repo);
    let a = f.core.get_branch_details(f.id, vec![sha.clone()]).unwrap();
    let b = f.core.get_branch_details(f.id, vec![sha.clone()]).unwrap();
    assert_eq!(a.value.commits.len(), 1);
    assert_eq!(a.value.commits, b.value.commits);
    f.shutdown();
}

#[test]
fn duplicate_shas_count_once() {
    let repo = one_commit();
    let a = repo.git(&["rev-parse", "HEAD"]);
    repo.write("a.txt", "y\n");
    repo.commit("second");
    let b = repo.git(&["rev-parse", "HEAD"]);
    let mut shas = vec![a.clone(); 600];
    shas.push(b.clone());
    let f = open(&repo);
    let r = f.core.get_branch_details(f.id, shas).unwrap();
    assert!(r.value.commits.contains_key(&a));
    assert!(r.value.commits.contains_key(&b));
    f.shutdown();
}
