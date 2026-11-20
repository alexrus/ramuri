#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 04-local-main-untracked "Local repo, no remote, main checked out, only untracked items (two files and one directory)." \
  "Nothing is staged or modified."
bk_write u1.txt "untracked one"
bk_write u2.txt "untracked two"
bk_write newdir/inside.txt "inside an untracked directory"

bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert codes "$(git status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" "??,??,??,"
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
