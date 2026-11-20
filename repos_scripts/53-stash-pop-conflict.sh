#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 53-stash-pop-conflict "Local repo, no remote, stash pop stopped on a conflict in conflict.txt; the stash is kept."
bk_write conflict.txt "base"
bk_commit "Add conflict.txt"
bk_write conflict.txt "stashed change"
git stash push -q -m "conflicting stash"
bk_write conflict.txt "committed change"
bk_commit "Change conflict.txt after stashing"
git stash pop >/dev/null 2>&1 || true

bk_assert stashes "$(git stash list | wc -l | tr -d ' ')" 1
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" conflict.txt
bk_done
