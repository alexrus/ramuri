//! File groups: ordered gitignore-style pattern lists; first match wins, the
//! last group (Source) takes the rest.

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::settings::FileGroup;

pub struct FileGroupMatcher {
    /// One matcher per group except the last.
    matchers: Vec<Gitignore>,
    /// Index of the catch-all (last) group.
    fallback: u32,
}

impl FileGroupMatcher {
    pub fn new(groups: &[FileGroup]) -> FileGroupMatcher {
        let matchers = groups
            .iter()
            .take(groups.len().saturating_sub(1))
            .map(|g| {
                let mut b = GitignoreBuilder::new("");
                for p in &g.patterns {
                    // An invalid pattern only drops itself.
                    let _ = b.add_line(None, p);
                }
                b.build().unwrap_or_else(|_| Gitignore::empty())
            })
            .collect();
        FileGroupMatcher {
            matchers,
            fallback: groups.len().saturating_sub(1) as u32,
        }
    }

    /// Index into the groups of the first group matching `path` (relative,
    /// `/`-separated), else the last one.
    pub fn group_of(&self, path: &str) -> u32 {
        self.matchers
            .iter()
            .position(|m| m.matched_path_or_any_parents(path, false).is_ignore())
            .map_or(self.fallback, |i| i as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::default_file_groups;

    fn defaults() -> FileGroupMatcher {
        FileGroupMatcher::new(&default_file_groups())
    }

    #[test]
    fn groups_first_match_wins() {
        let m = defaults();
        assert_eq!(m.group_of("src/a.test.ts"), 0);
        assert_eq!(m.group_of("e2e/login.spec.ts"), 0);
        assert_eq!(m.group_of("e2e/run.ts"), 1);
        assert_eq!(m.group_of("Cargo.toml"), 2);
        assert_eq!(m.group_of("README.md"), 3);
        assert_eq!(m.group_of("src/main.rs"), 4);
    }

    #[test]
    fn pattern_without_slash_any_depth() {
        let g = |p: &str| FileGroup {
            name: "x".into(),
            patterns: vec![p.into()],
        };
        let last = FileGroup {
            name: "Source".into(),
            patterns: vec![],
        };
        let md = FileGroupMatcher::new(&[g("*.md"), last.clone()]);
        assert_eq!(md.group_of("a/b/c.md"), 0);
        let tests = FileGroupMatcher::new(&[g("tests/"), last]);
        assert_eq!(tests.group_of("crates/x/tests/y.rs"), 0);
        assert_eq!(tests.group_of("src/tests.rs"), 1);
    }
}
