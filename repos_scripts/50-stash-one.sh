#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 50-stash-one "Local repo, no remote, main checked out, clean working tree, one stash."
bk_write a.txt "one"
bk_commit "Add a.txt"
bk_write a.txt "one, stashed change"
git stash push -q -m "one"

bk_assert stashes "$(git stash list | wc -l | tr -d ' ')" 1
bk_assert clean "$(git status --porcelain)" ""
bk_done
