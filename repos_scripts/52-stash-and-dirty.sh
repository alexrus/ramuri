#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 52-stash-and-dirty "Local repo, no remote, main checked out, one stash plus a dirty working tree (unstaged change and untracked file)."
bk_write a.txt "base"
bk_commit "Add a.txt"
bk_write a.txt "stashed change"
git stash push -q -m "one"
bk_write a.txt "new unstaged change"
bk_write untracked.txt "untracked"

bk_assert stashes "$(git stash list | wc -l | tr -d ' ')" 1
bk_assert codes "$(git status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" " M,??,"
bk_done
