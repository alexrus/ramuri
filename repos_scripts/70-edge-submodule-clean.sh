#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 70-edge-submodule-clean "Local repo with one initialized, clean submodule at libs/sub." \
  "The submodule remote is a bare repo in repos/remotes/."
sub="$(bk_sub_remote)"
git -c protocol.file.allow=always submodule add -q "$sub" libs/sub
bk_commit "Add submodule libs/sub"

bk_assert submodule-state "$(git submodule status | cut -c1)" " "
bk_assert clean "$(git status --porcelain)" ""
bk_done
