#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 44-op-cherry-pick-conflict "Local repo, no remote, cherry-pick of the tip of branch b onto branch a stopped on a conflict in conflict.txt."
bk_conflict_branches a b
git checkout -q a
git cherry-pick b >/dev/null 2>&1 || true

bk_assert cherry-pick-head "$([ -f .git/CHERRY_PICK_HEAD ] && echo yes || echo no)" yes
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" conflict.txt
bk_done
