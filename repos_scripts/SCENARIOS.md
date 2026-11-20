# Scenarios

Map of git scenarios to the test repos built by `generate.sh`.

Rules:

- Every repo appears at least once; every scenario has at least one repo.
- Update this file whenever a script is added (`generate.sh` warns about scripts missing here).
- New scenario ideas go in "Not covered yet" until a script exists.
- Naming: `NN-slug`. Ranges: A 01–19, B 20–39, C 40–49, D 50–59, E 60–69, F 70–99.

Build: `bash repos_scripts/generate.sh` (all) or `bash repos_scripts/generate.sh 07` (prefix filter). Output: `repos/`, remotes in `repos/remotes/`.

## A. Local, no remote

| ID | Scenario | Repo(s) |
|----|----------|---------|
| A01 | main checked out, no changes | `01-local-main-clean` |
| A02 | only staged changes | `02-local-main-staged` |
| A03 | only unstaged changes (modified + deleted) | `03-local-main-unstaged` |
| A04 | only untracked files and dirs | `04-local-main-untracked` |
| A05 | staged, unstaged, untracked and staged-then-modified together | `05-local-main-mixed` |
| A06 | non-main branch checked out, ahead of main, with changes | `06-local-branch-a-dirty` |
| A07 | unborn branch, no commits | `07-local-unborn` |
| A08 | detached HEAD on a commit | `08-local-detached-commit` |
| A09 | detached HEAD on a tag | `09-local-detached-tag` |
| A10 | branches merged (ff and merge commit) and unmerged into base | `10-local-branches-merged-unmerged` |
| A11 | base branch is `master` | `11-local-base-master` |
| A12 | base branch is `trunk` | `12-local-base-trunk` |

## B. With remote

| ID | Scenario | Repo(s) |
|----|----------|---------|

## C. Operations and conflicts

| ID | Scenario | Repo(s) |
|----|----------|---------|

## D. Stash

| ID | Scenario | Repo(s) |
|----|----------|---------|

## E. Worktrees

| ID | Scenario | Repo(s) |
|----|----------|---------|

## F. Edge cases

| ID | Scenario | Repo(s) |
|----|----------|---------|

## Not covered yet

- (none yet)
