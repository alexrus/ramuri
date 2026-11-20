#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 73-edge-shallow-clone "Shallow clone (depth 1) of a remote that has 10 commits; origin is a local bare repo."
for i in 2 3 4 5 6 7 8 9 10; do
  bk_write f.txt "version $i"
  bk_commit "Commit $i"
done
bk_remote_init origin
bk_reclone --depth 1

bk_assert shallow "$(git rev-parse --is-shallow-repository)" true
bk_assert commits "$(git rev-list --count HEAD)" 1
bk_assert remote-commits "$(git --git-dir="$(bk_remote_path origin)" rev-list --count main)" 10
bk_done
