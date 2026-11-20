#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 10-local-branches-merged-unmerged "Local repo, no remote, main checked out, branches merged into main and branches not merged." \
  "merged_a was fast-forward merged, merged_b was merged with a merge commit, wip_c has 1 unmerged commit, wip_d has 3."
bk_write base.txt "base"
bk_commit "Add base.txt"

git checkout -q -b merged_a
bk_write merged_a.txt "a"
bk_commit "Work on merged_a"
git checkout -q main
git merge -q --ff-only merged_a

git checkout -q -b merged_b
bk_write merged_b.txt "b"
bk_commit "Work on merged_b"
git checkout -q main
bk_write main-only.txt "main moves on"
bk_commit "Main moves on"
bk_tick
git merge -q --no-ff -m "Merge merged_b" merged_b

git checkout -q -b wip_c
bk_write wip_c.txt "c"
bk_commit "Work on wip_c"
git checkout -q main

git checkout -q -b wip_d
bk_write wip_d1.txt "d1"
bk_commit "wip_d step 1"
bk_write wip_d2.txt "d2"
bk_commit "wip_d step 2"
bk_write wip_d3.txt "d3"
bk_commit "wip_d step 3"
git checkout -q main

bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert merged "$(git branch --merged main --format='%(refname:short)' | LC_ALL=C sort | tr '\n' ',')" "main,merged_a,merged_b,"
bk_assert wip_d-ahead "$(git rev-list --count main..wip_d)" 3
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
