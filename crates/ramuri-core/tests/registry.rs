mod support;

use std::fs;
use std::path::{Path, PathBuf};

use ramuri_core::registry::{Registry, RegistryError, SkipReason};
use ramuri_core::{resolve_login_env, ProcEnv};
use support::TestRepo;

fn env() -> ProcEnv {
    resolve_login_env().expect("git on PATH")
}

fn data_dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap()
}

#[test]
fn add_root() {
    let repo = TestRepo::new();
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(&[repo.path().to_path_buf()]);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_eq!(res.added.len(), 1);
    let info = &res.added[0];
    assert_eq!(info.root, canon(repo.path()));
    assert_eq!(
        info.name,
        repo.path().file_name().unwrap().to_string_lossy()
    );
    assert!(info.identity.is_some());
    assert_eq!(reg.list_repos(), res.added);
}

#[test]
fn add_subfolder_is_not_git() {
    let repo = TestRepo::new();
    repo.write("a/b/file.txt", "x");
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let sub = repo.path().join("a/b");
    let res = reg.add_repos(std::slice::from_ref(&sub));
    assert!(res.added.is_empty());
    assert_eq!(res.skipped.len(), 1);
    assert_eq!(res.skipped[0].path, sub);
    assert_eq!(res.skipped[0].reason, SkipReason::NotGit);
    assert!(reg.list_repos().is_empty());
}

#[test]
fn add_plain_folder_inside_repo_is_not_git() {
    // Untracked folder with no files of its own (the repos/75-edge-not-a-repo case).
    let repo = TestRepo::new();
    repo.commit("init");
    let plain = repo.path().join("plain");
    fs::create_dir(&plain).unwrap();
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(std::slice::from_ref(&plain));
    assert!(res.added.is_empty());
    assert_eq!(res.skipped[0].reason, SkipReason::NotGit);
}

#[test]
fn add_dot_git_dir_is_not_git() {
    let repo = TestRepo::new();
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(&[repo.path().join(".git")]);
    assert!(res.added.is_empty());
    assert_eq!(res.skipped[0].reason, SkipReason::NotGit);
}

#[cfg(unix)]
#[test]
fn add_symlink_to_root_ok() {
    let repo = TestRepo::new();
    repo.commit("init");
    let holder = tempfile::tempdir().unwrap();
    let link = holder.path().join("link");
    std::os::unix::fs::symlink(repo.path(), &link).unwrap();
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(&[link]);
    assert_eq!(res.added.len(), 1);
    assert_eq!(res.added[0].root, canon(repo.path()));
}

#[test]
fn locate_subfolder_rejected() {
    let repo = TestRepo::new();
    repo.write("a/file.txt", "x");
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    let err = reg.locate_repo(id, &repo.path().join("a")).unwrap_err();
    assert!(matches!(err, RegistryError::NotGit), "{err:?}");
    assert_eq!(reg.list_repos()[0].root, canon(repo.path()));
}

#[test]
fn add_several_with_skips() {
    let repo = TestRepo::new();
    repo.commit("init");
    let plain = tempfile::tempdir().unwrap();
    let missing = plain.path().join("does-not-exist");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(&[
        repo.path().to_path_buf(),
        plain.path().to_path_buf(),
        missing.clone(),
        repo.path().to_path_buf(),
    ]);
    assert_eq!(res.added.len(), 1);
    let reasons: Vec<SkipReason> = res.skipped.iter().map(|s| s.reason.clone()).collect();
    assert_eq!(
        reasons,
        vec![
            SkipReason::NotGit,
            SkipReason::NotFound,
            SkipReason::AlreadyAdded
        ]
    );
    assert_eq!(res.skipped[0].path, plain.path());
    assert_eq!(res.skipped[1].path, missing);
    assert_eq!(res.skipped[2].path, repo.path());
}

#[test]
fn add_bare_rejected() {
    let bare = tempfile::tempdir().unwrap();
    let status = std::process::Command::new("git")
        .args(["init", "-q", "--bare"])
        .current_dir(bare.path())
        .status()
        .unwrap();
    assert!(status.success());
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(&[bare.path().to_path_buf()]);
    assert!(res.added.is_empty());
    assert_eq!(res.skipped.len(), 1);
    assert_eq!(res.skipped[0].reason, SkipReason::Bare);
}

#[test]
fn linked_worktree_is_own_entry() {
    let repo = TestRepo::new();
    repo.commit("init");
    let holder = tempfile::tempdir().unwrap();
    let wt = holder.path().join("wt");
    repo.git(&["worktree", "add", "-q", wt.to_str().unwrap()]);
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(&[repo.path().to_path_buf(), wt.clone()]);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_eq!(res.added.len(), 2);
    assert_eq!(res.added[1].root, canon(&wt));
    assert_eq!(reg.list_repos().len(), 2);
}

#[test]
fn path_with_spaces_and_unicode() {
    let holder = tempfile::tempdir().unwrap();
    let root = holder.path().join("My Repos").join("proiect-ăîș");
    fs::create_dir_all(&root).unwrap();
    let status = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(status.success());
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let res = reg.add_repos(std::slice::from_ref(&root));
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    let listed = reg.list_repos();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].root, canon(&root));
    assert_eq!(listed[0].name, "proiect-ăîș");
    // Unborn HEAD has no identity.
    assert_eq!(listed[0].identity, None);
}

#[test]
fn persists_across_load() {
    let a = TestRepo::new();
    a.commit("a");
    let b = TestRepo::new();
    b.commit("b");
    let dir = data_dir();
    let before = {
        let mut reg = Registry::load(dir.path(), env());
        let res = reg.add_repos(&[a.path().to_path_buf(), b.path().to_path_buf()]);
        assert!(res.persist_error.is_none());
        reg.list_repos()
    };
    assert!(dir.path().join("registry.json").is_file());
    let reg = Registry::load(dir.path(), env());
    assert_eq!(reg.list_repos(), before);
}

#[test]
fn corrupt_registry_is_quarantined() {
    let dir = data_dir();
    fs::write(dir.path().join("registry.json"), "{ not json").unwrap();
    let reg = Registry::load(dir.path(), env());
    assert!(reg.list_repos().is_empty());
    assert!(dir.path().join("registry.json.bak").is_file());
}

#[test]
fn remove_keeps_files() {
    let repo = TestRepo::new();
    repo.write("keep.txt", "data");
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    let state_dir = dir.path().join("repos").join(id.to_string());
    fs::create_dir_all(&state_dir).unwrap();
    fs::write(state_dir.join("state.json"), "{}").unwrap();

    reg.remove_repo(id).unwrap();
    assert!(reg.list_repos().is_empty());
    assert!(!state_dir.exists());
    assert!(repo.path().join("keep.txt").is_file());
    assert!(repo.path().join(".git").is_dir());
    assert!(matches!(
        reg.remove_repo(id),
        Err(RegistryError::UnknownId(_))
    ));
    assert!(Registry::load(dir.path(), env()).list_repos().is_empty());
}

#[test]
fn locate_same_repo_ok() {
    let repo = TestRepo::new();
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;

    let holder = tempfile::tempdir().unwrap();
    let moved = holder.path().join("moved repo");
    fs::rename(repo.path(), &moved).unwrap();

    let info = reg.locate_repo(id, &moved).unwrap();
    assert_eq!(info.id, id);
    assert_eq!(info.root, canon(&moved));
    assert_eq!(info.name, "moved repo");
    assert_eq!(reg.list_repos(), vec![info.clone()]);
    assert_eq!(Registry::load(dir.path(), env()).list_repos(), vec![info]);
}

#[test]
fn locate_other_repo_rejected() {
    let a = TestRepo::new();
    a.commit("a");
    let b = TestRepo::new();
    b.commit("b");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[a.path().to_path_buf()]).added[0].id;
    let err = reg.locate_repo(id, b.path()).unwrap_err();
    assert!(matches!(err, RegistryError::NotSameRepository), "{err:?}");
    assert_eq!(reg.list_repos()[0].root, canon(a.path()));
}

#[test]
fn ids_never_reused() {
    let a = TestRepo::new();
    a.commit("a");
    let b = TestRepo::new();
    b.commit("b");
    let dir = data_dir();
    let id_a = {
        let mut reg = Registry::load(dir.path(), env());
        let id_a = reg.add_repos(&[a.path().to_path_buf()]).added[0].id;
        reg.remove_repo(id_a).unwrap();
        id_a
    };
    // Reload so the counter must come from disk, not memory.
    let mut reg = Registry::load(dir.path(), env());
    let id_b = reg.add_repos(&[b.path().to_path_buf()]).added[0].id;
    assert_ne!(id_a, id_b);
    assert!(id_b > id_a);
}

fn add_after_reset_skips_existing_state_dirs(corrupt: bool) {
    let repo = TestRepo::new();
    repo.commit("init");
    let dir = data_dir();
    if corrupt {
        fs::write(dir.path().join("registry.json"), "{ not json").unwrap();
    }
    fs::create_dir_all(dir.path().join("repos/1")).unwrap();
    fs::create_dir_all(dir.path().join("repos/4")).unwrap();
    fs::create_dir_all(dir.path().join("repos/not-a-number")).unwrap();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    assert_ne!(id.0, 1);
    assert!(id.0 > 4, "got {id}");
}

#[test]
fn corrupt_registry_does_not_reuse_state_dir_ids() {
    add_after_reset_skips_existing_state_dirs(true);
}

#[test]
fn missing_registry_does_not_reuse_state_dir_ids() {
    add_after_reset_skips_existing_state_dirs(false);
}

#[test]
fn stale_next_id_does_not_collide_with_state_dir() {
    let repo = TestRepo::new();
    repo.commit("init");
    let dir = data_dir();
    fs::write(
        dir.path().join("registry.json"),
        r#"{ "schema": 1, "data": { "nextId": 2, "repos": [] } }"#,
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("repos/7")).unwrap();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    assert_eq!(id.0, 8);
}

#[test]
fn remove_ok_when_state_dir_cleanup_fails() {
    use std::os::unix::fs::PermissionsExt;
    let repo = TestRepo::new();
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    // A read-only `repos/<id>/` with content cannot be removed.
    let state_dir = dir.path().join("repos").join(id.to_string());
    fs::create_dir_all(&state_dir).unwrap();
    fs::write(state_dir.join("state.json"), "{}").unwrap();
    fs::set_permissions(&state_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let res = reg.remove_repo(id);
    fs::set_permissions(&state_dir, fs::Permissions::from_mode(0o755)).unwrap();
    res.expect("cleanup failure is best effort");
    assert!(reg.list_repos().is_empty());
    assert!(Registry::load(dir.path(), env()).list_repos().is_empty());
}

#[test]
fn load_fills_identity_once_head_is_born() {
    let repo = TestRepo::new();
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let id = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    assert_eq!(reg.list_repos()[0].identity, None);

    let sha = repo.commit("first");
    let mut reg = Registry::load(dir.path(), env());
    assert_eq!(reg.list_repos()[0].identity.as_deref(), Some(sha.as_str()));
    // The filled identity is persisted.
    let again = Registry::load(dir.path(), env());
    assert_eq!(
        again.list_repos()[0].identity.as_deref(),
        Some(sha.as_str())
    );

    let other = TestRepo::new();
    other.commit("unrelated");
    let err = reg.locate_repo(id, other.path()).unwrap_err();
    assert!(matches!(err, RegistryError::NotSameRepository), "{err:?}");
}

#[test]
fn get_returns_entry_by_id() {
    let repo = TestRepo::new();
    repo.commit("init");
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let info = reg.add_repos(&[repo.path().to_path_buf()]).added[0].clone();
    assert_eq!(reg.get(info.id), Some(&info));
    reg.remove_repo(info.id).unwrap();
    assert_eq!(reg.get(info.id), None);
}

/// Main repo plus a linked worktree `wt` (new branch `x`) in a separate temp dir.
fn repo_with_linked(holder: &Path) -> (TestRepo, PathBuf) {
    let repo = TestRepo::new();
    repo.commit("init");
    let wt = holder.join("wt");
    repo.git(&["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "x"]);
    (repo, wt)
}

#[test]
fn old_registry_without_parent_loads() {
    let dir = data_dir();
    let repo = TestRepo::new();
    repo.commit("init");
    let root = canon(repo.path());
    fs::write(
        dir.path().join("registry.json"),
        format!(
            r#"{{ "schema": 1, "data": {{ "nextId": 2, "repos": [
                {{ "id": 1, "root": {:?}, "name": "r", "identity": null }} ] }} }}"#,
            root.to_str().unwrap()
        ),
    )
    .unwrap();
    let reg = Registry::load(dir.path(), env());
    assert_eq!(reg.list_repos().len(), 1);
    assert_eq!(reg.list_repos()[0].parent, None);
}

#[test]
fn add_child_creates_entry_with_parent() {
    let holder = tempfile::tempdir().unwrap();
    let (repo, wt) = repo_with_linked(holder.path());
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let main = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    let child = reg.add_child(&wt, main).unwrap();
    assert_eq!(child.parent, Some(main));
    assert_eq!(child.root, canon(&wt));
    let reloaded = Registry::load(dir.path(), env());
    assert_eq!(reloaded.get(child.id), Some(&child));
}

#[test]
fn add_child_adopts_existing_entry() {
    let holder = tempfile::tempdir().unwrap();
    let (repo, wt) = repo_with_linked(holder.path());
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let main = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    let existing = reg.add_repos(std::slice::from_ref(&wt)).added[0].id;
    let child = reg.add_child(&wt, main).unwrap();
    assert_eq!(child.id, existing);
    assert_eq!(child.parent, Some(main));
    assert_eq!(reg.list_repos().len(), 2);
}

#[test]
fn add_repos_on_child_root_is_already_added() {
    let holder = tempfile::tempdir().unwrap();
    let (repo, wt) = repo_with_linked(holder.path());
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let main = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    reg.add_child(&wt, main).unwrap();
    let res = reg.add_repos(std::slice::from_ref(&wt));
    assert_eq!(res.skipped[0].reason, SkipReason::AlreadyAdded);
}

#[test]
fn add_child_unknown_parent_errors() {
    let holder = tempfile::tempdir().unwrap();
    let (_repo, wt) = repo_with_linked(holder.path());
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let err = reg.add_child(&wt, ramuri_core::RepoId(99)).unwrap_err();
    assert!(matches!(err, RegistryError::UnknownId(_)), "{err:?}");
}

#[test]
fn children_of_lists_only_that_parent() {
    let holder = tempfile::tempdir().unwrap();
    let (repo, wt) = repo_with_linked(holder.path());
    let other = TestRepo::new();
    other.commit("init");
    let wt2 = holder.path().join("wt2");
    other.git(&["worktree", "add", "-q", wt2.to_str().unwrap(), "-b", "y"]);
    let dir = data_dir();
    let mut reg = Registry::load(dir.path(), env());
    let a = reg.add_repos(&[repo.path().to_path_buf()]).added[0].id;
    let b = reg.add_repos(&[other.path().to_path_buf()]).added[0].id;
    let ca = reg.add_child(&wt, a).unwrap();
    let cb = reg.add_child(&wt2, b).unwrap();
    assert_eq!(reg.children_of(a), vec![ca.clone()]);
    assert_eq!(reg.children_of(b), vec![cb]);
    assert!(reg.children_of(ca.id).is_empty());
}
