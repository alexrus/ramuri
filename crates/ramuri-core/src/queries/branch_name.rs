//! Branch-name validation as the user types (spec: New branch).

use std::io;

use serde::{Deserialize, Serialize};

use crate::runtime::QueryCtx;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum NameCheck {
    Ok,
    /// Git refuses the name; `reason` is plain language.
    Invalid {
        reason: String,
        suggestion: String,
    },
    /// A local branch of that name exists.
    Exists {
        suggestion: String,
    },
}

/// Checks `name` with `git check-ref-format --branch` and the local branches.
pub fn check_name(ctx: &QueryCtx, name: &str) -> io::Result<NameCheck> {
    let valid = valid_branch_name(ctx, name)?;
    if !valid {
        let base = sanitize(name);
        return Ok(NameCheck::Invalid {
            reason: reason(name),
            suggestion: first_free(ctx, &base)?,
        });
    }
    if branch_exists(ctx, name)? {
        return Ok(NameCheck::Exists {
            suggestion: first_free(ctx, name)?,
        });
    }
    Ok(NameCheck::Ok)
}

/// True when git accepts `name` as a branch name. A leading `-` is refused
/// first: git would read it as an option.
pub(crate) fn valid_branch_name(ctx: &QueryCtx, name: &str) -> io::Result<bool> {
    if name.starts_with('-') {
        return Ok(false);
    }
    Ok(ctx
        .env
        .git_read(ctx.root)
        .args(["check-ref-format", "--branch", name])
        .output()?
        .status
        .success())
}

fn branch_exists(ctx: &QueryCtx, name: &str) -> io::Result<bool> {
    Ok(ctx
        .env
        .git_read(ctx.root)
        .args(["rev-parse", "--verify", "--quiet"])
        .arg(format!("refs/heads/{name}"))
        .output()?
        .status
        .success())
}

/// `base` when free, else the first free `base-2`, `base-3`...
fn first_free(ctx: &QueryCtx, base: &str) -> io::Result<String> {
    if !branch_exists(ctx, base)? {
        return Ok(base.to_owned());
    }
    for n in 2u32.. {
        let candidate = format!("{base}-{n}");
        if !branch_exists(ctx, &candidate)? {
            return Ok(candidate);
        }
    }
    unreachable!("u32 range exhausted")
}

/// Plain-language reason why git refuses `name`.
fn reason(name: &str) -> String {
    let text = if name.is_empty() {
        "Branch names can't be empty"
    } else if name.chars().any(char::is_whitespace) {
        "Branch names can't contain spaces"
    } else if name.starts_with('-') {
        "Branch names can't start with a dash"
    } else if name.contains("..") {
        "Branch names can't contain two dots in a row"
    } else if name.contains("@{") || name == "@" {
        "Branch names can't contain @{ or be just @"
    } else if name
        .chars()
        .any(|c| c.is_control() || "~^:?*[\\".contains(c))
    {
        "Branch names can't contain ~ ^ : ? * [ \\ or control characters"
    } else if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        "Branch names can't start or end with a slash, or have empty parts"
    } else if name.ends_with('.') {
        "Branch names can't end with a dot"
    } else if name.ends_with(".lock") || name.contains(".lock/") {
        "Branch names can't end with .lock"
    } else if name.split('/').any(|part| part.starts_with('.')) {
        "Branch names can't have a part that starts with a dot"
    } else {
        "That isn't a valid branch name"
    };
    text.to_owned()
}

/// A valid-looking version of `name`: whitespace runs become `-`, characters
/// git forbids are dropped, `..` becomes `.`, empty slash parts and edge
/// `/` `.` `-` are trimmed, a `.lock` suffix is dropped.
pub fn sanitize(name: &str) -> String {
    let mut out = String::new();
    let mut in_space = false;
    for c in name.chars() {
        if c.is_whitespace() {
            if !in_space {
                out.push('-');
            }
            in_space = true;
            continue;
        }
        in_space = false;
        if c.is_control() || "~^:?*[\\".contains(c) {
            continue;
        }
        out.push(c);
    }
    while out.contains("..") {
        out = out.replace("..", ".");
    }
    out = out.replace("@{", "@");
    let parts: Vec<String> = out
        .split('/')
        .map(|part| {
            let part = part.trim_matches(|c| c == '.' || c == '-');
            part.strip_suffix(".lock").unwrap_or(part).to_owned()
        })
        .filter(|part| !part.is_empty())
        .collect();
    let joined = parts.join("/");
    if joined.is_empty() || joined == "@" {
        "branch".to_owned()
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn sanitize_cases() {
        assert_eq!(sanitize("my branch"), "my-branch");
        assert_eq!(sanitize("  a   b  "), "a-b");
        assert_eq!(sanitize("a..b"), "a.b");
        assert_eq!(sanitize("a~b^c:d?e*f[g\\h"), "abcdefgh");
        assert_eq!(sanitize("/.-feat/x.lock/-"), "feat/x");
        assert_eq!(sanitize("topic.lock"), "topic");
        assert_eq!(sanitize("a//b"), "a/b");
        assert_eq!(sanitize("???"), "branch");
    }
}
