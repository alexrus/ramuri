#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 06-local-branch-a-dirty "Local repo, no remote, branch_a checked out (1 commit past main), with an unstaged change."
bk_write a.txt "one"
bk_commit "Add a.txt"

git checkout -q -b branch_a
bk_write feature.txt "feature work"
bk_commit "Add feature.txt on branch_a"
bk_write a.txt "one, changed on branch_a"

bk_assert branch "$(git symbolic-ref --short HEAD)" branch_a
bk_assert ahead-of-main "$(git rev-list --count main..branch_a)" 1
bk_assert codes "$(git status --porcelain | cut -c1-2 | tr '\n' ',')" " M,"
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
