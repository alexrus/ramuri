//! Parser for the output of `git diff` on one file.

use super::{
    DiffLine, FileDiff, Hunk, LineKind, ModeChange, SubmoduleChange, LARGE_DIFF_LINES,
    MAX_LINE_CHARS,
};

/// Parses `git diff` output of a single file. Empty input gives an empty
/// diff. Without `full`, a diff over `LARGE_DIFF_LINES` lines keeps its
/// `line_count` but drops the hunks (lines past the limit are only counted).
/// A combined diff (`diff --cc`, a conflicted path) gives status `U` and no
/// hunks.
pub fn parse_file_diff(raw: &[u8], full: bool) -> FileDiff {
    let mut d = FileDiff::empty();
    if raw.is_empty() {
        return d;
    }
    let text = String::from_utf8_lossy(raw);
    if is_combined(&text) {
        d.status = 'U';
        d.new_path = text
            .lines()
            .next()
            .and_then(|l| {
                l.strip_prefix("diff --cc ")
                    .or_else(|| l.strip_prefix("diff --combined "))
            })
            .map(unquote);
        d.old_path = d.new_path.clone();
        return d;
    }
    // Past the limit (and not `full`): lines are counted, not kept.
    let mut capped = false;
    let mut in_hunk = false;
    let (mut old_no, mut new_no) = (0u32, 0u32);
    let (mut old_mode, mut new_mode): (Option<String>, Option<String>) = (None, None);
    let mut submodule = false;
    let mut rename_from: Option<String> = None;
    let mut rename_to: Option<String> = None;
    let mut minus: Option<Option<String>> = None;
    let mut plus: Option<Option<String>> = None;
    let mut git_paths: Option<(String, String)> = None;
    let mut sub = SubmoduleChange {
        old_sha: None,
        new_sha: None,
    };

    for line in text.split_terminator('\n') {
        if line.starts_with("@@") {
            in_hunk = true;
            let (o, n) = parse_hunk_start(line);
            old_no = o;
            new_no = n;
            if !submodule && !capped {
                d.hunks.push(Hunk {
                    header: line.to_owned(),
                    lines: Vec::new(),
                });
            }
            continue;
        }
        if in_hunk {
            if submodule {
                if let Some(rest) = line.strip_prefix("-Subproject commit ") {
                    sub.old_sha = first_token(rest);
                } else if let Some(rest) = line.strip_prefix("+Subproject commit ") {
                    // `git diff` marks a dirty working tree with `-dirty`.
                    sub.new_sha = first_token(rest)
                        .map(|t| t.strip_suffix("-dirty").map_or(t.clone(), str::to_owned));
                }
                continue;
            }
            let (kind, body) = match line.as_bytes().first() {
                Some(b'+') => (LineKind::Add, &line[1..]),
                Some(b'-') => (LineKind::Del, &line[1..]),
                Some(b'\\') => (LineKind::NoNewline, line),
                Some(b' ') => (LineKind::Context, &line[1..]),
                // A context line whose lone space was stripped.
                None => (LineKind::Context, ""),
                Some(_) => continue,
            };
            let (o, n) = match kind {
                LineKind::Context => (Some(old_no), Some(new_no)),
                LineKind::Add => (None, Some(new_no)),
                LineKind::Del => (Some(old_no), None),
                LineKind::NoNewline => (None, None),
            };
            match kind {
                LineKind::Context => {
                    old_no += 1;
                    new_no += 1;
                }
                LineKind::Add => new_no += 1,
                LineKind::Del => old_no += 1,
                LineKind::NoNewline => {}
            }
            if kind != LineKind::NoNewline {
                d.line_count += 1;
            }
            if !full && d.line_count > LARGE_DIFF_LINES {
                if !capped {
                    capped = true;
                    d.hunks = Vec::new();
                }
                continue;
            }
            let (text, truncated) = cut(body);
            if let Some(h) = d.hunks.last_mut() {
                h.lines.push(DiffLine {
                    kind,
                    old_no: o,
                    new_no: n,
                    text,
                    truncated,
                });
            }
            continue;
        }
        // Header section.
        if let Some(rest) = line.strip_prefix("diff --git ") {
            git_paths = split_git_paths(rest);
        } else if let Some(m) = line.strip_prefix("old mode ") {
            old_mode = Some(m.to_owned());
        } else if let Some(m) = line.strip_prefix("new mode ") {
            new_mode = Some(m.to_owned());
        } else if let Some(m) = line.strip_prefix("new file mode ") {
            d.status = 'A';
            new_mode = Some(m.to_owned());
            submodule |= m == "160000";
        } else if let Some(m) = line.strip_prefix("deleted file mode ") {
            d.status = 'D';
            old_mode = Some(m.to_owned());
            submodule |= m == "160000";
        } else if let Some(p) = line.strip_prefix("rename from ") {
            rename_from = Some(unquote(p));
        } else if let Some(p) = line.strip_prefix("rename to ") {
            rename_to = Some(unquote(p));
        } else if let Some(p) = line.strip_prefix("copy from ") {
            rename_from = Some(unquote(p));
            d.status = 'C';
        } else if let Some(p) = line.strip_prefix("copy to ") {
            rename_to = Some(unquote(p));
            d.status = 'C';
        } else if line.starts_with("index ") && line.ends_with(" 160000") {
            submodule = true;
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            d.binary = true;
        } else if let Some(p) = line.strip_prefix("--- ") {
            minus = Some(strip_side(p, "a/"));
        } else if let Some(p) = line.strip_prefix("+++ ") {
            plus = Some(strip_side(p, "b/"));
        }
    }

    if rename_from.is_some() && d.status != 'C' {
        d.status = 'R';
    }
    if d.status == ' ' {
        d.status = 'M';
    }
    let (gold, gnew) = match git_paths {
        Some((a, b)) => (Some(a), Some(b)),
        None => (None, None),
    };
    d.old_path = rename_from.or(minus.unwrap_or(gold));
    d.new_path = rename_to.or(plus.unwrap_or(gnew));
    if d.status == 'A' {
        d.old_path = None;
    }
    if d.status == 'D' {
        d.new_path = None;
    }
    if let (Some(old), Some(new)) = (old_mode, new_mode) {
        if d.status != 'A' && d.status != 'D' {
            d.mode_change = Some(ModeChange { old, new });
        }
    }
    if submodule {
        d.submodule = Some(sub);
    }
    if !full && d.line_count > LARGE_DIFF_LINES {
        d.too_large = true;
        d.hunks.clear();
    }
    d
}

/// A combined diff: `diff --cc` / `diff --combined` header or a `@@@` hunk.
fn is_combined(text: &str) -> bool {
    text.lines().any(|l| {
        l.starts_with("diff --cc ") || l.starts_with("diff --combined ") || l.starts_with("@@@")
    })
}

/// Old and new start line of a `@@ -a[,b] +c[,d] @@` header.
fn parse_hunk_start(header: &str) -> (u32, u32) {
    let mut old = 0;
    let mut new = 0;
    for tok in header.split_whitespace().skip(1).take(2) {
        let (sign, rest) = tok.split_at(1);
        let n = rest
            .split(',')
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        match sign {
            "-" => old = n,
            "+" => new = n,
            _ => {}
        }
    }
    (old, new)
}

fn first_token(s: &str) -> Option<String> {
    s.split_whitespace().next().map(str::to_owned)
}

/// Cuts `s` to `MAX_LINE_CHARS` chars (at a char boundary).
fn cut(s: &str) -> (String, bool) {
    match s.char_indices().nth(MAX_LINE_CHARS) {
        Some((i, _)) => (s[..i].to_owned(), true),
        None => (s.to_owned(), false),
    }
}

/// `--- a/x` / `+++ b/x` operand; `/dev/null` is `None`.
fn strip_side(p: &str, prefix: &str) -> Option<String> {
    // A name with spaces gets a trailing tab.
    let p = p.strip_suffix('\t').unwrap_or(p);
    let p = unquote(p);
    if p == "/dev/null" {
        return None;
    }
    Some(p.strip_prefix(prefix).map(str::to_owned).unwrap_or(p))
}

/// `a/x b/x` operand of the `diff --git` line (old, new), prefixes removed.
fn split_git_paths(rest: &str) -> Option<(String, String)> {
    let rest = rest.trim_end();
    if rest.starts_with('"') {
        // Quoted: split after the closing quote of the first name.
        let b = rest.as_bytes();
        let mut i = 1;
        while i < b.len() && b[i] != b'"' {
            i += if b[i] == b'\\' { 2 } else { 1 };
        }
        let (a, n) = rest.split_at((i + 1).min(rest.len()));
        let a = unquote(a);
        let n = unquote(n.trim_start());
        return Some((strip(&a, "a/"), strip(&n, "b/")));
    }
    // Same name on both sides (the usual case): split at the middle.
    if rest.len() % 2 == 1 {
        let m = rest.len() / 2;
        if rest.is_char_boundary(m)
            && rest[..m].starts_with("a/")
            && rest[m + 1..].starts_with("b/")
        {
            let (a, n) = (&rest[..m], &rest[m + 1..]);
            if a[2..] == n[2..] {
                return Some((a[2..].to_owned(), n[2..].to_owned()));
            }
        }
    }
    let i = rest.find(" b/")?;
    Some((strip(&rest[..i], "a/"), strip(&rest[i + 1..], "b/")))
}

fn strip(s: &str, prefix: &str) -> String {
    s.strip_prefix(prefix).unwrap_or(s).to_owned()
}

/// Undoes git's C-style path quoting; unquoted input is returned as is.
fn unquote(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        return s.to_owned();
    };
    let b = inner.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        i += 1;
        match b[i] {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            c @ b'0'..=b'7' => {
                let mut v = (c - b'0') as u32;
                let mut k = 1;
                while k < 3 && i + 1 < b.len() && (b'0'..=b'7').contains(&b[i + 1]) {
                    i += 1;
                    v = v * 8 + (b[i] - b'0') as u32;
                    k += 1;
                }
                out.push(v as u8);
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{LineKind, ModeChange};

    fn parse(s: &str) -> FileDiff {
        parse_file_diff(s.as_bytes(), false)
    }

    #[test]
    fn empty_input_is_empty_diff() {
        assert_eq!(parse(""), FileDiff::empty());
    }

    #[test]
    fn two_hunks_line_numbers() {
        let d = parse(
            "diff --git a/f.txt b/f.txt\nindex 111..222 100644\n--- a/f.txt\n+++ b/f.txt\n\
@@ -1,2 +1,2 @@\n a\n-b\n+c\n\
@@ -10,3 +11,4 @@ fn x\n ctx\n+add1\n+add2\n ctx2\n",
        );
        assert_eq!(d.status, 'M');
        assert_eq!(d.new_path.as_deref(), Some("f.txt"));
        assert_eq!(d.hunks.len(), 2);
        let h2 = &d.hunks[1];
        assert_eq!(h2.header, "@@ -10,3 +11,4 @@ fn x");
        assert_eq!(h2.lines[0].kind, LineKind::Context);
        assert_eq!(
            (h2.lines[0].old_no, h2.lines[0].new_no),
            (Some(10), Some(11))
        );
        assert_eq!((h2.lines[1].old_no, h2.lines[1].new_no), (None, Some(12)));
        assert_eq!(
            (h2.lines[3].old_no, h2.lines[3].new_no),
            (Some(11), Some(14))
        );
        let h1 = &d.hunks[0];
        assert_eq!(
            (h1.lines[1].kind, h1.lines[1].old_no),
            (LineKind::Del, Some(2))
        );
        assert_eq!(h1.lines[1].text, "b");
        assert_eq!(d.line_count, 3 + 4);
    }

    #[test]
    fn no_newline_marker() {
        let d = parse(
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n",
        );
        let l = &d.hunks[0].lines[1];
        assert_eq!(l.kind, LineKind::NoNewline);
        assert_eq!((l.old_no, l.new_no), (None, None));
        assert_eq!(d.line_count, 2);
        assert_eq!(d.hunks[0].lines[2].new_no, Some(1));
    }

    #[test]
    fn rename_header() {
        let d = parse(
            "diff --git a/a b/b\nsimilarity index 90%\nrename from a\nrename to b\nindex 1..2 100644\n--- a/a\n+++ b/b\n@@ -1 +1 @@\n-x\n+y\n",
        );
        assert_eq!(d.status, 'R');
        assert_eq!(d.old_path.as_deref(), Some("a"));
        assert_eq!(d.new_path.as_deref(), Some("b"));
    }

    #[test]
    fn binary_marker() {
        let d = parse(
            "diff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n",
        );
        assert!(d.binary);
        assert!(d.hunks.is_empty());
    }

    #[test]
    fn submodule_shas() {
        let old = "a".repeat(40);
        let new = "b".repeat(40);
        let d = parse(&format!(
            "diff --git a/sub b/sub\nindex 111..222 160000\n--- a/sub\n+++ b/sub\n@@ -1 +1 @@\n-Subproject commit {old}\n+Subproject commit {new}\n"
        ));
        let s = d.submodule.expect("submodule");
        assert_eq!(s.old_sha.as_deref(), Some(old.as_str()));
        assert_eq!(s.new_sha.as_deref(), Some(new.as_str()));
        assert!(d.hunks.is_empty());
    }

    #[test]
    fn submodule_dirty_suffix_is_stripped() {
        let sha = "c".repeat(40);
        let d = parse(&format!(
            "diff --git a/sub b/sub\nindex 111..222 160000\n--- a/sub\n+++ b/sub\n@@ -1 +1 @@\n-Subproject commit {sha}\n+Subproject commit {sha}-dirty\n"
        ));
        let s = d.submodule.expect("submodule");
        assert_eq!(s.new_sha.as_deref(), Some(sha.as_str()));
    }

    #[test]
    fn mode_only_change() {
        let d = parse("diff --git a/x.sh b/x.sh\nold mode 100644\nnew mode 100755\n");
        assert_eq!(
            d.mode_change,
            Some(ModeChange {
                old: "100644".into(),
                new: "100755".into()
            })
        );
        assert!(d.hunks.is_empty());
        assert_eq!(d.new_path.as_deref(), Some("x.sh"));
    }

    #[test]
    fn empty_new_file() {
        let d = parse("diff --git a/e b/e\nnew file mode 100644\nindex 0000000..e69de29\n");
        assert_eq!(d.status, 'A');
        assert!(d.hunks.is_empty());
        assert!(!d.binary);
        assert_eq!(d.new_path.as_deref(), Some("e"));
        assert_eq!(d.old_path, None);
    }

    #[test]
    fn line_over_1000_truncated() {
        let long = "x".repeat(1_500);
        let d = parse(&format!(
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -0,0 +1 @@\n+{long}\n"
        ));
        let l = &d.hunks[0].lines[0];
        assert_eq!(l.text.len(), 1_000);
        assert!(l.truncated);
    }

    #[test]
    fn too_large_drops_hunks_unless_full() {
        let mut s = String::from("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -0,0 +1,5001 @@\n");
        for _ in 0..5_001 {
            s.push_str("+x\n");
        }
        let d = parse(&s);
        assert!(d.too_large && d.hunks.is_empty());
        assert_eq!(d.line_count, 5_001);
        let f = parse_file_diff(s.as_bytes(), true);
        assert!(!f.too_large);
        assert_eq!(f.hunks[0].lines.len(), 5_001);
    }

    #[test]
    fn over_limit_keeps_no_lines_but_counts() {
        let mut s = String::from("diff --git a/f b/f\n--- a/f\n+++ b/f\n");
        for h in 0..3 {
            s.push_str(&format!("@@ -0,0 +{},3000 @@\n", h * 3_000 + 1));
            for _ in 0..3_000 {
                s.push_str("+x\n");
            }
        }
        let d = parse(&s);
        assert!(d.too_large);
        assert!(d.hunks.is_empty());
        assert_eq!(d.line_count, 9_000);
        let f = parse_file_diff(s.as_bytes(), true);
        assert_eq!(f.hunks.len(), 3);
        assert_eq!(f.line_count, 9_000);
    }

    #[test]
    fn combined_diff_is_conflicted() {
        let d = parse(
            "diff --cc c.txt\nindex 1111111,2222222..0000000\n--- a/c.txt\n+++ b/c.txt\n\
@@@ -1,1 -1,1 +1,5 @@@\n++<<<<<<< HEAD\n +main\n++=======\n+ side\n++>>>>>>> side\n",
        );
        assert_eq!(d.status, 'U');
        assert!(d.hunks.is_empty());
        assert_eq!(d.line_count, 0);
        assert!(!d.too_large);
        assert_eq!(d.new_path.as_deref(), Some("c.txt"));
        let d = parse("diff --combined c.txt\n");
        assert_eq!(d.status, 'U');
    }

    #[test]
    fn crlf_kept_in_text() {
        let d = parse("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-x\n+x\r\n");
        let lines = &d.hunks[0].lines;
        assert_eq!(lines[0].text, "x");
        assert_eq!(lines[1].text, "x\r");
    }
}
