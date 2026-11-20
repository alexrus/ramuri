#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

BK_NAME=75-edge-not-a-repo
bk_wipe_repo "$BK_NAME"
mkdir -p "$REPOS_DIR/$BK_NAME"
cd "$REPOS_DIR/$BK_NAME"
bk_readme "A plain folder that is not a git repository (no .git)." \
  "If repos/ lives inside another repository (as in the BranchKite checkout), git resolves this folder to that outer repository."

bk_assert no-git "$([ -e .git ] && echo present || echo absent)" absent
bk_done
