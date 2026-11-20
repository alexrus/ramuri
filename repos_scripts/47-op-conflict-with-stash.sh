#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 47-op-conflict-with-stash "Local repo, no remote, merge of b into a stopped on a conflict in conflict.txt, and one stash exists."
bk_conflict_branches a b
git checkout -q a
bk_write README.md "$(cat README.md)"$'\n\nLocal edit that gets stashed.'
git stash push -q -m "wip before merge"
git merge --no-edit b >/dev/null 2>&1 || true

bk_assert merge-head "$([ -f .git/MERGE_HEAD ] && echo yes || echo no)" yes
bk_assert stashes "$(git stash list | wc -l | tr -d ' ')" 1
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" conflict.txt
bk_done
