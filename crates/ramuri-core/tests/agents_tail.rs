use std::fs::OpenOptions;
use std::io::Write;

use ramuri_core::agents::tail::{TailRead, TailReader};
use ramuri_core::agents::{FULL_READ_LIMIT, TAIL_WINDOW};

fn append(path: &std::path::Path, text: &str) {
    let mut f = OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

fn ten_byte_lines(count: usize) -> String {
    (0..count).map(|i| format!("line-{i:04}\n")).collect()
}

fn lines(read: TailRead) -> Vec<String> {
    match read {
        TailRead::Lines(l) => l,
        TailRead::Truncated => panic!("unexpected Truncated"),
    }
}

#[test]
fn limits_match_spec() {
    assert_eq!(FULL_READ_LIMIT, 20 * 1024 * 1024);
    assert_eq!(TAIL_WINDOW, 5 * 1024 * 1024);
}

#[test]
fn reads_all_lines_of_small_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "{\"a\":1}\r\n\n{\"b\":2}\n").unwrap();
    let (_, got) = TailReader::open(&path, FULL_READ_LIMIT, TAIL_WINDOW).unwrap();
    assert_eq!(got, vec!["{\"a\":1}", "{\"b\":2}"]);
}

#[test]
fn partial_line_is_held_until_complete() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "{\"a\":1}\n{\"b\":").unwrap();
    let (mut r, got) = TailReader::open(&path, FULL_READ_LIMIT, TAIL_WINDOW).unwrap();
    assert_eq!(got, vec!["{\"a\":1}"]);
    assert!(lines(r.read_new().unwrap()).is_empty());
    append(&path, "2}\n");
    assert_eq!(lines(r.read_new().unwrap()), vec!["{\"b\":2}"]);
    assert!(lines(r.read_new().unwrap()).is_empty());
}

#[test]
fn big_file_reads_only_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, ten_byte_lines(30)).unwrap();
    // Start at 255: mid-line, first partial line dropped.
    let (_, got) = TailReader::open(&path, 100, 45).unwrap();
    assert_eq!(
        got,
        vec!["line-0026", "line-0027", "line-0028", "line-0029"]
    );
}

#[test]
fn big_file_window_on_line_boundary_keeps_first_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, ten_byte_lines(30)).unwrap();
    // Start at 260: exactly a line start.
    let (_, got) = TailReader::open(&path, 100, 40).unwrap();
    assert_eq!(
        got,
        vec!["line-0026", "line-0027", "line-0028", "line-0029"]
    );
}

#[test]
fn truncation_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "{\"a\":1}\n{\"b\":2}\n").unwrap();
    let (mut r, _) = TailReader::open(&path, FULL_READ_LIMIT, TAIL_WINDOW).unwrap();
    std::fs::write(&path, "{}\n").unwrap();
    assert!(matches!(r.read_new().unwrap(), TailRead::Truncated));
}

#[test]
fn no_change_returns_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "{\"a\":1}\n").unwrap();
    let (mut r, _) = TailReader::open(&path, FULL_READ_LIMIT, TAIL_WINDOW).unwrap();
    assert!(lines(r.read_new().unwrap()).is_empty());
}

#[test]
fn missing_file_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "{}\n").unwrap();
    let (mut r, _) = TailReader::open(&path, FULL_READ_LIMIT, TAIL_WINDOW).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(r.read_new().is_err());
}

#[test]
fn open_reports_mid_file_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, ten_byte_lines(30)).unwrap();
    let (big, _) = TailReader::open(&path, 100, 45).unwrap();
    assert!(big.started_mid_file());
    let (small, _) = TailReader::open(&path, 1000, 45).unwrap();
    assert!(!small.started_mid_file());
}
