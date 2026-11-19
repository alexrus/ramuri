use std::fs;

use branchkite_core::persist::{quarantine, read_json, write_json_atomic, LoadOutcome};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Sample {
    name: String,
    count: u32,
}

fn sample() -> Sample {
    Sample {
        name: "kite".into(),
        count: 7,
    }
}

#[test]
fn roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    write_json_atomic(&path, 1, &sample()).unwrap();

    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"schema\": 1"), "file was: {text}");
    assert_eq!(read_json::<Sample>(&path, 1), LoadOutcome::Loaded(sample()));
}

#[test]
fn missing_file_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nope.json");
    assert_eq!(read_json::<Sample>(&path, 1), LoadOutcome::Missing);
}

#[test]
fn garbage_is_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.json");
    fs::write(&path, "{not json").unwrap();
    assert_eq!(read_json::<Sample>(&path, 1), LoadOutcome::Corrupt);
}

#[test]
fn newer_schema_is_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("future.json");
    write_json_atomic(&path, 2, &sample()).unwrap();
    assert_eq!(read_json::<Sample>(&path, 1), LoadOutcome::Corrupt);
    // Same or older schema than the code still loads.
    assert_eq!(read_json::<Sample>(&path, 2), LoadOutcome::Loaded(sample()));
}

#[test]
fn no_temp_files_left() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    write_json_atomic(&path, 1, &sample()).unwrap();
    write_json_atomic(&path, 1, &sample()).unwrap();

    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec!["sample.json".to_string()]);
}

#[test]
fn quarantine_moves_to_bak() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let bak = dir.path().join("state.json.bak");
    fs::write(&bak, "old backup").unwrap();
    fs::write(&path, "{not json").unwrap();

    let moved = quarantine(&path).unwrap();
    assert_eq!(moved, bak);
    assert!(!path.exists());
    assert_eq!(fs::read_to_string(&bak).unwrap(), "{not json");
}
