#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 61-wt-linked-dirty "Local repo, no remote, clean main plus a linked worktree on branch_a that has an unstaged change and an untracked file." \
  "The linked worktree is the sibling directory 61-wt-linked-dirty--wt-a. It is a valid repo to open too."
wt="$(bk_wt_path a)"
git worktree add -q "$wt" -b branch_a
printf 'extra line\n' >> "$wt/README.md"
printf 'untracked\n' > "$wt/new.txt"

bk_assert main-clean "$(git status --porcelain)" ""
bk_assert wt-codes "$(git -C "$wt" status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" " M,??,"
bk_done
