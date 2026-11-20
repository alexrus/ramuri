#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 46-op-pull-would-conflict "Local repo with remote origin, main diverged (1 ahead, 1 behind) and both sides changed conflict.txt: a pull would conflict. No operation is in progress."
bk_write conflict.txt "base"
bk_commit "Add conflict.txt"
bk_remote_init origin
bk_write conflict.txt "local change"
bk_commit "Local change"
bk_remote_advance origin main "remote change" conflict.txt
git fetch -q origin

bk_assert ahead-behind "$(bk_ahead_behind main)" "1 1"
bk_assert merge-head "$([ -f .git/MERGE_HEAD ] && echo yes || echo no)" no
bk_assert would-conflict "$(git merge-tree --write-tree main origin/main >/dev/null 2>&1 && echo clean || echo conflict)" conflict
bk_done
