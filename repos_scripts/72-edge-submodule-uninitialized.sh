#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 72-edge-submodule-uninitialized "Fresh clone (origin is a local bare repo) of a project with a submodule at libs/sub that was never initialized." \
  "libs/sub exists as an empty directory; git submodule status shows it with a leading dash."
sub="$(bk_sub_remote)"
git -c protocol.file.allow=always submodule add -q "$sub" libs/sub
bk_commit "Add submodule libs/sub"
bk_remote_init origin
bk_reclone

bk_assert submodule-state "$(git submodule status | cut -c1)" "-"
bk_assert clean "$(git status --porcelain)" ""
bk_assert ahead-behind "$(bk_ahead_behind main)" "0 0"
bk_done
