#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 60-wt-linked-clean "Local repo, no remote, main checked out plus one clean linked worktree on branch_a." \
  "The linked worktree is the sibling directory 60-wt-linked-clean--wt-a. It is a valid repo to open too."
wt="$(bk_wt_path a)"
git worktree add -q "$wt" -b branch_a

bk_assert worktrees "$(git worktree list | wc -l | tr -d ' ')" 2
bk_assert main-clean "$(git status --porcelain)" ""
bk_assert wt-clean "$(git -C "$wt" status --porcelain)" ""
bk_assert wt-branch "$(git -C "$wt" symbolic-ref --short HEAD)" branch_a
bk_done
