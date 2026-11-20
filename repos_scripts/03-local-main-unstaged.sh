#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 03-local-main-unstaged "Local repo, no remote, main checked out, only unstaged changes (one modified file, one deleted file)." \
  "Nothing is staged or untracked."
bk_write a.txt "one"
bk_write b.txt "two"
bk_commit "Add a.txt and b.txt"

bk_write a.txt "one, changed"
rm b.txt

bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert codes "$(git status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" " D, M,"
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
