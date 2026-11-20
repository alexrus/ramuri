#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 21-remote-ahead "Local repo with remote origin, main is 2 commits ahead of origin/main."
bk_remote_init origin
bk_write one.txt "one"
bk_commit "Local commit 1"
bk_write two.txt "two"
bk_commit "Local commit 2"

bk_assert ahead-behind "$(bk_ahead_behind main)" "2 0"
bk_done
