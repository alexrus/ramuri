#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 26-remote-only-branches "Local repo with remote origin; origin has branches r1 and r2 that do not exist locally (only main does)."
bk_remote_init origin
bk_remote_advance origin r1 "Work on r1"
bk_remote_advance origin r2 "Work on r2"
git fetch -q origin

bk_assert local-branches "$(git branch --format='%(refname:short)' | tr '\n' ',')" "main,"
bk_assert r1 "$(git rev-parse -q --verify refs/remotes/origin/r1 >/dev/null && echo yes || echo no)" yes
bk_assert r2 "$(git rev-parse -q --verify refs/remotes/origin/r2 >/dev/null && echo yes || echo no)" yes
bk_done
