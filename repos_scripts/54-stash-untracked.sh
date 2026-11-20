#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 54-stash-untracked "Local repo, no remote, main checked out, clean working tree, one stash that contains an untracked file (stash -u)."
bk_write untracked.txt "untracked content"
git stash push -q -u -m "with untracked"

bk_assert stashes "$(git stash list | wc -l | tr -d ' ')" 1
bk_assert clean "$(git status --porcelain)" ""
bk_assert untracked-in-stash "$(git ls-tree -r --name-only 'stash@{0}^3')" untracked.txt
bk_done
