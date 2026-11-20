#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 05-local-main-mixed "Local repo, no remote, main checked out, staged + unstaged + untracked changes at once." \
  "a.txt is staged only, b.txt is unstaged only, c.txt is staged and then modified again, u.txt is untracked."
bk_write a.txt "a"
bk_write b.txt "b"
bk_write c.txt "c"
bk_commit "Add a, b, c"

bk_write a.txt "a staged"
git add a.txt
bk_write b.txt "b unstaged"
bk_write c.txt "c staged"
git add c.txt
bk_write c.txt "c staged then changed again"
bk_write u.txt "untracked"

bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert codes "$(git status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" " M,??,M ,MM,"
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
