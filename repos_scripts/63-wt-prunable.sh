#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 63-wt-prunable "Local repo, no remote, main checked out; a linked worktree was registered but its directory was deleted (prunable)."
wt="$(bk_wt_path a)"
git worktree add -q "$wt" -b branch_a
rm -rf "$wt"

bk_assert dir "$([ -e "$wt" ] && echo present || echo missing)" missing
bk_assert prunable "$(git worktree list --porcelain | grep -c '^prunable')" 1
bk_done
