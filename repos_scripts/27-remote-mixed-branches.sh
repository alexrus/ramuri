#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 27-remote-mixed-branches "Local repo with remote origin and many branches in different states, HEAD on a." \
  "main: in sync. a: ahead 1. b: behind 1. c: diverged (1 ahead, 1 behind). d: no upstream. e: upstream gone."
bk_remote_init origin

# a: ahead 1
git checkout -q -b a
bk_write a.txt "a"; bk_commit "a: pushed"
git push -q -u origin a
bk_write a2.txt "a2"; bk_commit "a: local only"
git checkout -q main

# b: behind 1
git checkout -q -b b
bk_write b.txt "b"; bk_commit "b: pushed"
git push -q -u origin b
bk_remote_advance origin b "b: remote only"
git checkout -q main

# c: diverged
git checkout -q -b c
bk_write c.txt "c"; bk_commit "c: pushed"
git push -q -u origin c
bk_write c2.txt "c2"; bk_commit "c: local only"
bk_remote_advance origin c "c: remote only"
git checkout -q main

# d: no upstream
git checkout -q -b d
bk_write d.txt "d"; bk_commit "d: never pushed"
git checkout -q main

# e: upstream gone
git checkout -q -b e
bk_write e.txt "e"; bk_commit "e: pushed then deleted remotely"
git push -q -u origin e
git checkout -q main
git --git-dir="$(bk_remote_path origin)" branch -q -D e

git fetch -q --prune origin
git checkout -q a

bk_assert head "$(git symbolic-ref --short HEAD)" a
bk_assert main "$(bk_ahead_behind main)" "0 0"
bk_assert a "$(bk_ahead_behind a)" "1 0"
bk_assert b "$(bk_ahead_behind b)" "0 1"
bk_assert c "$(bk_ahead_behind c)" "1 1"
bk_assert d "$(git rev-parse --abbrev-ref d@{upstream} 2>/dev/null || echo none)" none
bk_assert e "$(git for-each-ref --format='%(upstream:track)' refs/heads/e)" "[gone]"
bk_done
