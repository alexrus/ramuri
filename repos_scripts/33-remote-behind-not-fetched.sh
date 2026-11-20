#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 33-remote-behind-not-fetched "Local repo with remote origin that has 2 new commits on main, but nothing was fetched: looks in sync until a fetch."
bk_remote_init origin
bk_remote_advance origin main "Remote commit 1"
bk_remote_advance origin main "Remote commit 2"

bk_assert ahead-behind "$(bk_ahead_behind main)" "0 0"
remote_sha="$(git ls-remote origin refs/heads/main | cut -f1)"
if [ "$remote_sha" = "$(git rev-parse origin/main)" ]; then
  bk_assert stale-tracking-ref same different
fi
bk_done
