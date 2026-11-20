#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 43-op-rebase-edit-stop "Local repo, no remote, interactive rebase stopped at 'edit' on the first of 3 commits (no conflict)."
git checkout -q -b topic
bk_write t1.txt "1"; bk_commit "Topic 1"
bk_write t2.txt "2"; bk_commit "Topic 2"
bk_write t3.txt "3"; bk_commit "Topic 3"
GIT_EDITOR=true GIT_SEQUENCE_EDITOR="sed -i '' '1s/^pick/edit/'" git rebase -i HEAD~3 >/dev/null 2>&1 || true

bk_assert rebase-dir "$([ -d .git/rebase-merge ] && echo yes || echo no)" yes
bk_assert unmerged "$(git diff --name-only --diff-filter=U)" ""
bk_assert stopped-at "$(git log -1 --format=%s)" "Topic 1"
bk_done
