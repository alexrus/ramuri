#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 42-op-rebase-conflict "Local repo, no remote, rebase of branch b onto branch a stopped on a conflict in conflict.txt."
bk_conflict_branches a b
git checkout -q b
git rebase a >/dev/null 2>&1 || true

bk_assert rebase-dir "$([ -d .git/rebase-merge ] && echo yes || echo no)" yes
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" conflict.txt
bk_done
