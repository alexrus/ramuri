#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 81-edge-only-ignored "Local repo, no remote, the working tree contains only ignored files besides tracked ones: git status is clean."
bk_write .gitignore $'*.log\nbuild/'
bk_commit "Add .gitignore"
bk_write debug.log "ignored log"
bk_write build/out.bin "ignored build output"

bk_assert clean "$(git status --porcelain)" ""
bk_assert ignored "$(git status --ignored --porcelain | grep -c '^!!')" 2
bk_done
