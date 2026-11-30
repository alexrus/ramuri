//! Read-only git helpers for the branch view: every call passes
//! `--literal-pathspecs`, so a path like `a*.txt` or `:x` never acts as a glob
//! or magic pathspec.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::process::Stdio;

use crate::runtime::QueryCtx;

/// Stdout of `git <args>`; any non-zero exit is an error carrying stderr.
pub(crate) fn read(ctx: &QueryCtx, args: &[&OsStr]) -> io::Result<Vec<u8>> {
    read_allow(ctx, args, &[])
}

/// Like [`read`], but exit codes in `ok_codes` also count as success.
pub(crate) fn read_allow(ctx: &QueryCtx, args: &[&OsStr], ok_codes: &[i32]) -> io::Result<Vec<u8>> {
    let out = ctx
        .env
        .git_read(ctx.root)
        .arg("--literal-pathspecs")
        .args(args)
        .output()?;
    let code = out.status.code();
    if out.status.success() || code.is_some_and(|c| ok_codes.contains(&c)) {
        Ok(out.stdout)
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ))
    }
}

/// Like [`read`], with `input` written to git's stdin (e.g. revisions for
/// `--stdin`, which keeps long lists out of argv).
pub(crate) fn read_stdin(ctx: &QueryCtx, args: &[&OsStr], input: &[u8]) -> io::Result<Vec<u8>> {
    let mut child = ctx
        .env
        .git_read(ctx.root)
        .arg("--literal-pathspecs")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    // written on its own thread: git may fill stdout before it reads all of stdin
    let out = std::thread::scope(|s| {
        let writer = s.spawn(move || {
            let r = stdin.write_all(input);
            drop(stdin);
            r
        });
        let out = child.wait_with_output();
        let written = writer.join().expect("stdin writer");
        (out, written)
    });
    let (out, written) = out;
    let out = out?;
    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    written?;
    Ok(out.stdout)
}

/// Object id of the empty tree (computed, not written).
pub(crate) fn empty_tree(ctx: &QueryCtx) -> io::Result<String> {
    let out = ctx
        .env
        .git_read(ctx.root)
        .args(["hash-object", "-t", "tree", "--stdin"])
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Whether HEAD points at a commit (false on an unborn branch).
pub(crate) fn head_exists(ctx: &QueryCtx) -> io::Result<bool> {
    let status = ctx
        .env
        .git_read(ctx.root)
        .args(["rev-parse", "--verify", "-q", "HEAD"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.success())
}

/// Whether `HEAD` has `path` (false on an unborn branch). `path` is read as
/// a tree path (`HEAD:<path>`), not a pathspec.
pub(crate) fn in_head(ctx: &QueryCtx, path: &str) -> io::Result<bool> {
    let status = ctx
        .env
        .git_read(ctx.root)
        .args(["cat-file", "-e"])
        .arg(format!("HEAD:{path}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.success())
}
