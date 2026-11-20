#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 20-remote-in-sync "Local repo with remote origin, main in sync with origin/main."
bk_remote_init origin

bk_assert ahead-behind "$(bk_ahead_behind main)" "0 0"
bk_assert clean "$(git status --porcelain)" ""
bk_done
