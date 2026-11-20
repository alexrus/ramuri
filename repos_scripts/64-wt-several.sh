#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 64-wt-several "Local repo, no remote, main checked out plus three linked worktrees (w1, w2, w3), each on its own branch." \
  "The linked worktrees are the sibling directories 64-wt-several--wt-w1, -w2 and -w3."
for w in w1 w2 w3; do
  git worktree add -q "$(bk_wt_path "$w")" -b "branch_$w"
done

bk_assert worktrees "$(git worktree list | wc -l | tr -d ' ')" 4
bk_done
