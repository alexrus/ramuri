//! Prompt for the commit message generator (spec 3: Generator), and the
//! cleanup of the CLI's answer.
//!
//! The prompt is the instruction, the last 20 commit subjects as style
//! examples, and the staged diff (Amend: against `HEAD~1`, or the empty tree
//! for a root commit). A diff over [`DIFF_CAP`] is cut per file and gets a
//! `--stat` summary.

use std::ffi::OsStr;
use std::io;

use crate::branch_view::diff_query::COMMON;
use crate::branch_view::git;
use crate::runtime::QueryCtx;

pub const INSTRUCTION: &str = "Write one commit message for this diff in the same style as the examples (format, prefixes, language, length): a subject line, optionally a body. Output only the message.";

/// Largest diff put in the prompt, in bytes.
pub const DIFF_CAP: usize = 60 * 1024;

const FILE_HEADER: &str = "diff --git ";
const TRUNCATED: &str = "[truncated]\n";

/// Cuts `diff` to about `cap` bytes: split on `diff --git ` boundaries, each
/// file is cut at a line boundary to `cap / files` bytes and gets a
/// `[truncated]` line. `true` when anything was cut.
pub fn cap_diff(diff: &str, cap: usize) -> (String, bool) {
    if diff.len() <= cap {
        return (diff.to_owned(), false);
    }
    let files = split_files(diff);
    let per_file = cap / files.len().max(1);
    let mut out = String::with_capacity(cap + files.len() * TRUNCATED.len());
    let mut cut = false;
    for file in files {
        if file.len() <= per_file {
            out.push_str(file);
            continue;
        }
        cut = true;
        let mut end = per_file;
        while !file.is_char_boundary(end) {
            end -= 1;
        }
        // Keep whole lines; a single line longer than the budget is cut as is.
        if let Some(nl) = file[..end].rfind('\n') {
            end = nl + 1;
        }
        out.push_str(&file[..end]);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(TRUNCATED);
    }
    (out, cut)
}

/// `diff` split before each line that starts with `diff --git `. Text before
/// the first header (none in practice) stays with the first part.
fn split_files(diff: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = diff
        .match_indices(&format!("\n{FILE_HEADER}"))
        .map(|(i, _)| i + 1)
        .collect();
    starts.insert(0, 0);
    starts.push(diff.len());
    starts.windows(2).map(|w| &diff[w[0]..w[1]]).collect()
}

/// The prompt: instruction, `Examples:` (one subject per line), `Diff stat:`
/// when given, then `Diff:`.
pub fn build_prompt(subjects: &[String], diff: &str, stat: Option<&str>) -> String {
    let mut p = String::with_capacity(INSTRUCTION.len() + diff.len() + 4096);
    p.push_str(INSTRUCTION);
    p.push_str("\n\nExamples:\n");
    for s in subjects {
        p.push_str(s);
        p.push('\n');
    }
    if let Some(stat) = stat {
        p.push_str("\nDiff stat:\n");
        p.push_str(stat);
        if !stat.ends_with('\n') {
            p.push('\n');
        }
    }
    p.push_str("\nDiff:\n");
    p.push_str(diff);
    p
}

/// Collects the prompt for a commit (`amend`: for amending HEAD). Blocking
/// (runs git); call it through `RepoHandle::query`.
pub fn collect_prompt(ctx: &QueryCtx, amend: bool) -> io::Result<String> {
    let head = git::head_exists(ctx)?;
    let subjects = if head {
        let out = git::read(
            ctx,
            &os(&["log", "-20", "--no-show-signature", "--format=%s"]),
        )?;
        String::from_utf8_lossy(&out)
            .lines()
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    // Amend commits HEAD's change plus the index: diff the index against
    // HEAD's parent, or the empty tree for a root commit. An unborn branch
    // also diffs against the empty tree.
    let base = match (head, amend) {
        (true, false) => None,
        (true, true) if parent_exists(ctx)? => Some("HEAD~1".to_owned()),
        _ => Some(git::empty_tree(ctx)?),
    };
    let diff = staged_diff(ctx, base.as_deref(), false)?;
    let (diff, cut) = cap_diff(&diff, DIFF_CAP);
    let stat = if cut {
        Some(staged_diff(ctx, base.as_deref(), true)?)
    } else {
        None
    };
    Ok(build_prompt(&subjects, &diff, stat.as_deref()))
}

/// `git diff --cached [--stat] [<base>]` with the branch view's pinned flags
/// (prefixes, renames, no color / external drivers, unquoted paths).
fn staged_diff(ctx: &QueryCtx, base: Option<&str>, stat: bool) -> io::Result<String> {
    let mut args = os(&["-c", "core.quotepath=false"]);
    args.extend(os(&COMMON));
    args.push(OsStr::new("--cached"));
    if stat {
        args.push(OsStr::new("--stat"));
    }
    args.extend(base.map(OsStr::new));
    let out = git::read(ctx, &args)?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Whether HEAD has a parent (false for a root commit).
fn parent_exists(ctx: &QueryCtx) -> io::Result<bool> {
    let status = ctx
        .env
        .git_read(ctx.root)
        .args(["rev-parse", "--verify", "-q", "HEAD~1"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    Ok(status.success())
}

fn os<'a>(v: &'a [&'a str]) -> Vec<&'a OsStr> {
    v.iter().map(OsStr::new).collect()
}

/// The message from a CLI's raw answer: trimmed, without one surrounding
/// ``` fence (with an optional language), then without one pair of
/// surrounding `"`, `'` or `` ` ``, trimmed again.
pub fn clean_output(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(inner) = strip_fence(s) {
        s = inner.trim();
    }
    for q in ['"', '\'', '`'] {
        if s.len() >= 2 && s.starts_with(q) && s.ends_with(q) {
            s = s[1..s.len() - 1].trim();
            break;
        }
    }
    s.to_owned()
}

/// The text inside a ```` ```lang\n…\n``` ```` fence around all of `s`.
fn strip_fence(s: &str) -> Option<&str> {
    let rest = s.strip_prefix("```")?;
    let (lang, body) = rest.split_once('\n')?;
    if lang.contains('`') || lang.trim().contains(char::is_whitespace) {
        return None;
    }
    body.trim_end().strip_suffix("```")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::run::{cli_args, Cli};
    use crate::settings::CommitGenerator;
    use std::path::{Path, PathBuf};

    fn file_diff(name: &str, bytes: usize) -> String {
        let mut d = format!(
            "diff --git a/{name} b/{name}\nindex 1..2 100644\n--- a/{name}\n+++ b/{name}\n@@ -0,0 +1 @@\n"
        );
        while d.len() < bytes {
            d.push_str("+0123456789012345678901234567890123456789\n");
        }
        d
    }

    #[test]
    fn prompt_has_20_subjects_and_diff() {
        let subjects: Vec<String> = (0..20).map(|i| format!("feat: change {i}")).collect();
        let p = build_prompt(&subjects, "diff --git a/x b/x\n+y\n", None);
        assert!(p.starts_with(INSTRUCTION), "{p}");
        let examples = p.split("Examples:\n").nth(1).expect("examples");
        for s in &subjects {
            assert!(examples.contains(&format!("{s}\n")), "{p}");
        }
        assert!(p.contains("Diff:\ndiff --git a/x b/x\n+y\n"), "{p}");
        assert!(!p.contains("Diff stat:"), "{p}");
    }

    #[test]
    fn diff_over_60kb_cut_per_file_with_stat() {
        let diff = format!(
            "{}{}",
            file_diff("a.txt", 50 * 1024),
            file_diff("b.txt", 50 * 1024)
        );
        let (cut, truncated) = cap_diff(&diff, DIFF_CAP);
        assert!(truncated);
        let files: Vec<&str> = cut.split_inclusive("[truncated]\n").collect();
        assert_eq!(files.len(), 2, "{cut}");
        for (f, name) in files.iter().zip(["a.txt", "b.txt"]) {
            assert!(
                f.starts_with(&format!("diff --git a/{name} b/{name}\n")),
                "{f}"
            );
            let body = f.strip_suffix("[truncated]\n").unwrap();
            assert!(body.len() <= 30 * 1024, "{}", body.len());
            assert!(body.ends_with('\n'), "cut mid-line");
        }

        let p = build_prompt(&[], &cut, Some(" a.txt | 1 +\n b.txt | 1 +\n"));
        assert!(p.contains("Diff stat:\n a.txt | 1 +\n"), "{p}");
        assert!(p.find("Diff stat:") < p.find("Diff:\n"));

        let small = file_diff("c.txt", 1024);
        assert_eq!(cap_diff(&small, DIFF_CAP), (small.clone(), false));
    }

    #[test]
    fn strips_code_fences_and_quotes() {
        assert_eq!(clean_output("```text\nfeat: x\n```"), "feat: x");
        assert_eq!(
            clean_output("\n```\nfeat: x\n\nbody\n```\n"),
            "feat: x\n\nbody"
        );
        assert_eq!(clean_output("\"fix: y\""), "fix: y");
        assert_eq!(clean_output("  'fix: y'\n"), "fix: y");
        assert_eq!(clean_output("`fix: y`"), "fix: y");
        assert_eq!(clean_output("fix: \"y\" more"), "fix: \"y\" more");
        assert_eq!(clean_output("\""), "\"");
    }

    #[test]
    fn cli_args_model_only_when_set() {
        let out = Path::new("/tmp/out.txt");
        let claude = Cli {
            kind: CommitGenerator::Claude,
            path: PathBuf::from("/bin/claude"),
            model: "  ".into(),
        };
        let args = cli_args(&claude, out);
        assert!(!args.iter().any(|a| a == "--model"), "{args:?}");
        assert_eq!(args.first().map(|a| a.as_os_str()), Some("-p".as_ref()));
        assert_eq!(args.last().map(|a| a.as_os_str()), Some("".as_ref()));

        let codex = Cli {
            kind: CommitGenerator::Codex,
            path: PathBuf::from("/bin/codex"),
            model: "o4".into(),
        };
        let args = cli_args(&codex, out);
        let m = args.iter().position(|a| a == "-m").expect("-m");
        assert_eq!(args[m + 1], "o4");
        let o = args.iter().position(|a| a == "-o").expect("-o");
        assert_eq!(args[o + 1], "/tmp/out.txt");
        assert_eq!(args.last().map(|a| a.as_os_str()), Some("-".as_ref()));
    }
}
