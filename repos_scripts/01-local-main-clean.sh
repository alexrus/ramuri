#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 01-local-main-clean "Local repo, no remote, main checked out, no changes."

bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert clean "$(git status --porcelain)" ""
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
