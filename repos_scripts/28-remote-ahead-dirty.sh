#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 28-remote-ahead-dirty "Local repo with remote origin, main 1 commit ahead of origin/main, plus an unstaged change and an untracked file."
bk_write a.txt "one"
bk_commit "Add a.txt"
bk_remote_init origin
bk_write b.txt "local commit"
bk_commit "Local commit"
bk_write a.txt "one, changed"
bk_write untracked.txt "untracked"

bk_assert ahead-behind "$(bk_ahead_behind main)" "1 0"
bk_assert codes "$(git status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" " M,??,"
bk_done
