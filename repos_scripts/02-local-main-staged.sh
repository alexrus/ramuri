#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 02-local-main-staged "Local repo, no remote, main checked out, only staged changes (one modified file, one new file)." \
  "Nothing is unstaged or untracked."
bk_write a.txt "one"
bk_commit "Add a.txt"

bk_write a.txt "one, changed"
bk_write new.txt "brand new"
git add a.txt new.txt

bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert codes "$(git status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" "A ,M ,"
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
