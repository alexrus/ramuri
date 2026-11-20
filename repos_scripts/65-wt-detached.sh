#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 65-wt-detached "Local repo, no remote, main checked out plus a linked worktree with a detached HEAD one commit behind main." \
  "The linked worktree is the sibling directory 65-wt-detached--wt-d. It is a valid repo to open too."
bk_write a.txt "second commit"
bk_commit "Second commit"
wt="$(bk_wt_path d)"
git worktree add -q --detach "$wt" HEAD~1

bk_assert wt-detached "$(git -C "$wt" symbolic-ref -q HEAD || echo detached)" detached
bk_assert worktrees "$(git worktree list | wc -l | tr -d ' ')" 2
bk_done
