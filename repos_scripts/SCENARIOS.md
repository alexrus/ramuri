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
