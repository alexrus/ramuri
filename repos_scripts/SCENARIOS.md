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
| B20 | in sync with upstream | `20-remote-in-sync` |
| B21 | ahead of upstream | `21-remote-ahead` |
| B22 | behind upstream (fetched) | `22-remote-behind` |
| B23 | diverged, clean merge | `23-remote-diverged` |
| B24 | local branch without upstream | `24-remote-no-upstream` |
| B25 | upstream gone (deleted on remote) | `25-remote-upstream-gone` |
| B26 | remote-only branches, no local counterpart | `26-remote-only-branches` |
| B27 | many branches, each in a different sync state | `27-remote-mixed-branches` |
| B28 | ahead plus dirty working tree | `28-remote-ahead-dirty` |
| B29 | two remotes | `29-remote-two-remotes` |
| B30 | only remote not named origin | `30-remote-not-origin` |
| B31 | remote directory deleted | `31-remote-deleted` |
| B32 | remote URL unreachable | `32-remote-unreachable` |
| B33 | remote has new commits, not fetched | `33-remote-behind-not-fetched` |
| B34 | local branch tracks a differently named remote branch | `34-remote-tracks-renamed` |

## C. Operations and conflicts

| ID | Scenario | Repo(s) |
|----|----------|---------|
| C40 | merge stopped on a conflict | `40-op-merge-conflict` |
| C41 | merge in progress, conflict resolved but not committed | `41-op-merge-resolved-uncommitted` |
| C42 | rebase stopped on a conflict | `42-op-rebase-conflict` |
| C43 | interactive rebase stopped at `edit` | `43-op-rebase-edit-stop` |
| C44 | cherry-pick stopped on a conflict | `44-op-cherry-pick-conflict` |
| C45 | revert stopped on a conflict | `45-op-revert-conflict` |
| C46 | diverged with remote, a pull would conflict | `46-op-pull-would-conflict` |
| C47 | merge conflict while a stash exists | `47-op-conflict-with-stash` |
| C48 | UU, DU, UD and AA conflicts at once | `48-op-conflict-multiple-kinds` |

## D. Stash

| ID | Scenario | Repo(s) |
|----|----------|---------|
| D50 | one stash, clean tree | `50-stash-one` |
| D51 | several stashes | `51-stash-many` |
| D52 | stash plus dirty tree | `52-stash-and-dirty` |
| D53 | stash pop stopped on a conflict | `53-stash-pop-conflict` |
| D54 | stash containing untracked files | `54-stash-untracked` |

## E. Worktrees

| ID | Scenario | Repo(s) |
|----|----------|---------|
| E60 | linked worktree, clean | `60-wt-linked-clean` |
| E61 | linked worktree, dirty | `61-wt-linked-dirty` |
| E62 | branch checked out in another worktree | `62-wt-branch-in-other-wt` |
| E63 | linked worktree directory deleted (prunable) | `63-wt-prunable` |
| E64 | several linked worktrees | `64-wt-several` |
| E65 | linked worktree with detached HEAD | `65-wt-detached` |

## F. Edge cases

| ID | Scenario | Repo(s) |
|----|----------|---------|
| F70 | submodule initialized, clean | `70-edge-submodule-clean` |
| F71 | submodule with a dirty working tree | `71-edge-submodule-dirty` |
| F72 | submodule never initialized (fresh clone) | `72-edge-submodule-uninitialized` |
| F73 | shallow clone | `73-edge-shallow-clone` |
| F74 | bare repository | `74-edge-bare-repo` |
| F75 | folder that is not a repo | `75-edge-not-a-repo` |
| F76 | spaces and unicode in directory, remote, branch and file names | `76-edge-names-spaces-unicode` (directory `76-edge-names é 日本`) |
| F77 | 3000 tracked files | `77-edge-many-files` |
| F78 | 300 local and 300 remote-only branches | `78-edge-many-branches` |
| F79 | large binary file | `79-edge-large-binary` |
| F80 | symlinks (file, directory, dangling) | `80-edge-symlinks` |
| F81 | only ignored files in the working tree | `81-edge-only-ignored` |
| F82 | orphan branch with unrelated history | `82-edge-orphan-branch` |
| F83 | stale `index.lock` | `83-edge-index-lock` |
| F84 | corrupted repository | `84-edge-corrupt` |
| F85 | 5000-commit history | `85-edge-long-history` |
| F86 | two repos with the same folder name in different parents (clean main one) | `86-edge-same-name-first` (repo at `86-edge-same-name-first/project`) |
| F87 | two repos with the same folder name in different parents (dirty branch_a one) | `87-edge-same-name-second` (repo at `87-edge-same-name-second/project`) |

## Not covered yet

- A repo nested inside another repo's working tree (inner `.git` inside the outer worktree, untracked or ignored in the outer one). Note: `repos/` itself sits inside the BranchKite checkout, so `75-edge-not-a-repo` already resolves to the outer repo in git.
