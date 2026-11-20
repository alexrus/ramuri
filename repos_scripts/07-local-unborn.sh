#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_init 07-local-unborn
bk_readme "Local repo, no remote, no commits yet (unborn main)." \
  "This README is untracked: the repo has no commit to put it in."

bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert head-unborn "$(git rev-parse --verify -q HEAD 2>/dev/null || echo none)" none
bk_assert status "$(git status --porcelain)" "?? README.md"
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
