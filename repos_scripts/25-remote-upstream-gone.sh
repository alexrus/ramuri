#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 25-remote-upstream-gone "Local repo with remote origin, branch_a tracks origin/branch_a but that branch was deleted on the remote (upstream gone)."
bk_remote_init origin
git checkout -q -b branch_a
bk_write a.txt "a"
bk_commit "Work on branch_a"
git push -q -u origin branch_a
git checkout -q main
git --git-dir="$(bk_remote_path origin)" branch -q -D branch_a
git fetch -q --prune origin

bk_assert upstream-config "$(git config branch.branch_a.merge)" refs/heads/branch_a
bk_assert tracking-ref "$(git rev-parse -q --verify refs/remotes/origin/branch_a || echo none)" none
bk_assert track "$(git for-each-ref --format='%(upstream:track)' refs/heads/branch_a)" "[gone]"
bk_done
