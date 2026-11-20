#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 23-remote-diverged "Local repo with remote origin, main diverged: 1 commit ahead and 2 behind, different files (a merge would be clean)."
bk_remote_init origin
bk_write local.txt "local"
bk_commit "Local commit"
bk_remote_advance origin main "Remote commit 1"
bk_remote_advance origin main "Remote commit 2"
git fetch -q origin

bk_assert ahead-behind "$(bk_ahead_behind main)" "1 2"
bk_done
