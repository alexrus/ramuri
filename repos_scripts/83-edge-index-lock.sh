#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 83-edge-index-lock "Local repo, no remote, a stale .git/index.lock is left behind: any command that writes the index fails."
touch .git/index.lock
out=$(git add -A 2>&1 || true)

found=no
if printf '%s' "$out" | grep -q 'index.lock'; then found=yes; fi
bk_assert lock-error "$found" yes
bk_done
