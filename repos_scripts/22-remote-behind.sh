#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 22-remote-behind "Local repo with remote origin, main is 2 commits behind origin/main (already fetched)."
bk_remote_init origin
bk_remote_advance origin main "Remote commit 1"
bk_remote_advance origin main "Remote commit 2"
git fetch -q origin

bk_assert ahead-behind "$(bk_ahead_behind main)" "0 2"
bk_done
