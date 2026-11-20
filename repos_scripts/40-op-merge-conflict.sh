#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 40-op-merge-conflict "Local repo, no remote, merge of branch b into branch a stopped on a conflict in conflict.txt."
bk_conflict_branches a b
git checkout -q a
git merge --no-edit b >/dev/null 2>&1 || true

bk_assert merge-head "$([ -f .git/MERGE_HEAD ] && echo yes || echo no)" yes
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" conflict.txt
bk_done
