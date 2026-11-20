//! Read-only git helpers for the branch view: every call passes
//! `--literal-pathspecs`, so a path like `a*.txt` or `:x` never acts as a glob
//! or magic pathspec.

use std::ffi::OsStr;
use std::io;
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
