#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 24-remote-no-upstream "Local repo with remote origin, main in sync, plus local branch feature_x that was never pushed (no upstream)."
bk_remote_init origin
git checkout -q -b feature_x
bk_write x.txt "x"
bk_commit "Work on feature_x"
git checkout -q main

bk_assert main-ahead-behind "$(bk_ahead_behind main)" "0 0"
bk_assert feature_x-upstream "$(git rev-parse --abbrev-ref feature_x@{upstream} 2>/dev/null || echo none)" none
bk_done
