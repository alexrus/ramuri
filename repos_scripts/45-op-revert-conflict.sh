#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 45-op-revert-conflict "Local repo, no remote, revert of an older commit stopped on a conflict in conflict.txt (a later commit changed the same line)."
bk_write conflict.txt "v1"; bk_commit "conflict.txt v1"
bk_write conflict.txt "v2"; bk_commit "conflict.txt v2"
target=$(git rev-parse HEAD)
bk_write conflict.txt "v3"; bk_commit "conflict.txt v3"
GIT_EDITOR=true git revert --no-edit "$target" >/dev/null 2>&1 || true

bk_assert revert-head "$([ -f .git/REVERT_HEAD ] && echo yes || echo no)" yes
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" conflict.txt
bk_done
