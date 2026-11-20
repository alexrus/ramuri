#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 62-wt-branch-in-other-wt "Local repo, no remote, main checked out; branch_b is checked out in a linked worktree, so it cannot be checked out here." \
  "The linked worktree is the sibling directory 62-wt-branch-in-other-wt--wt-b. It is a valid repo to open too."
wt="$(bk_wt_path b)"
git branch branch_b
git worktree add -q "$wt" branch_b

bk_assert checkout-blocked "$(git checkout -q branch_b >/dev/null 2>&1 && echo allowed || echo blocked)" blocked
bk_assert head "$(git symbolic-ref --short HEAD)" main
bk_done
