//! One-time move of the old `BranchKite/` data folder to `Ramuri/`.

use std::fs;

use ramuri_app::data_dir::resolve;

#[test]
fn moves_old_folder_when_new_missing() {
    let parent = tempfile::tempdir().unwrap();
    fs::create_dir(parent.path().join("BranchKite")).unwrap();
    fs::write(parent.path().join("BranchKite/registry.json"), "{}").unwrap();

    let dir = resolve(parent.path());

    assert_eq!(dir, parent.path().join("Ramuri"));
    assert!(dir.join("registry.json").is_file());
    assert!(!parent.path().join("BranchKite").exists());
}

#[test]
fn keeps_both_when_new_exists() {
    let parent = tempfile::tempdir().unwrap();
    fs::create_dir(parent.path().join("BranchKite")).unwrap();
    fs::write(parent.path().join("BranchKite/a"), "old").unwrap();
    fs::create_dir(parent.path().join("Ramuri")).unwrap();
    fs::write(parent.path().join("Ramuri/b"), "new").unwrap();

    let dir = resolve(parent.path());

    assert_eq!(dir, parent.path().join("Ramuri"));
    assert!(!dir.join("a").exists());
    assert!(dir.join("b").is_file());
    assert!(parent.path().join("BranchKite/a").is_file());
}

#[test]
fn empty_new_folder_blocks_migration() {
    let parent = tempfile::tempdir().unwrap();
    fs::create_dir(parent.path().join("BranchKite")).unwrap();
    fs::write(parent.path().join("BranchKite/a"), "old").unwrap();
    fs::create_dir(parent.path().join("Ramuri")).unwrap();

    let dir = resolve(parent.path());

    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert!(parent.path().join("BranchKite/a").is_file());
}

#[test]
fn nothing_exists_creates_nothing() {
    let parent = tempfile::tempdir().unwrap();

    let dir = resolve(parent.path());

    assert_eq!(dir, parent.path().join("Ramuri"));
    assert!(!dir.exists());
}

#[test]
fn old_name_is_a_file_is_left_alone() {
    let parent = tempfile::tempdir().unwrap();
    fs::write(parent.path().join("BranchKite"), "not a folder").unwrap();

    let dir = resolve(parent.path());

    assert_eq!(dir, parent.path().join("Ramuri"));
    assert!(!dir.exists());
    assert!(parent.path().join("BranchKite").is_file());
}
