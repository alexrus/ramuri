#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 41-op-merge-resolved-uncommitted "Local repo, no remote, merge in progress: conflict in conflict.txt was resolved and staged, merge commit not made yet."
bk_conflict_branches a b
git checkout -q a
git merge --no-edit b >/dev/null 2>&1 || true
bk_write conflict.txt "resolved"
git add conflict.txt

bk_assert merge-head "$([ -f .git/MERGE_HEAD ] && echo yes || echo no)" yes
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" ""
bk_assert staged "$(git diff --cached --name-only)" conflict.txt
bk_done
