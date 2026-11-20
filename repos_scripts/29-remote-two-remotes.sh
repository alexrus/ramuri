#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 29-remote-two-remotes "Local repo with two remotes: origin (main tracked) and upstream (has its own branch up_only)."
bk_remote_init origin
bk_remote_add upstream
git push -q upstream main
bk_remote_advance upstream up_only "Work on up_only"
git fetch -q --all

bk_assert remotes "$(git remote | LC_ALL=C sort | tr '\n' ',')" "origin,upstream,"
bk_assert up_only "$(git rev-parse -q --verify refs/remotes/upstream/up_only >/dev/null && echo yes || echo no)" yes
bk_assert main "$(bk_ahead_behind main)" "0 0"
bk_done
