#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 51-stash-many "Local repo, no remote, main checked out, clean working tree, five stashes with distinct messages."
bk_write a.txt "base"
bk_commit "Add a.txt"
for i in 1 2 3 4 5; do
  bk_write a.txt "change $i"
  git stash push -q -m "stash $i"
done

bk_assert stashes "$(git stash list | wc -l | tr -d ' ')" 5
bk_assert clean "$(git status --porcelain)" ""
bk_done
