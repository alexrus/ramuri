#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 32-remote-unreachable "Local repo whose remote origin points to a host that cannot be reached (fetch and push fail)."
bk_remote_init origin
git remote set-url origin ssh://git@invalid.invalid/x.git

bk_assert url "$(git remote get-url origin)" "ssh://git@invalid.invalid/x.git"
bk_assert ahead-behind "$(bk_ahead_behind main)" "0 0"
bk_done
