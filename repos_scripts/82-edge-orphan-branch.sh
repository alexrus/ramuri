#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 82-edge-orphan-branch "Local repo, no remote, main checked out; branch unrelated has a history with no common ancestor with main."
git checkout -q --orphan unrelated
git rm -rfq .
bk_write other.txt "unrelated history"
bk_commit "Unrelated root commit"
git checkout -q main

bk_assert head "$(git symbolic-ref --short HEAD)" main
bk_assert no-merge-base "$(git merge-base main unrelated 2>/dev/null || echo none)" none
bk_done
