#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 71-edge-submodule-dirty "Local repo with a submodule at libs/sub whose own working tree is dirty (modified tracked file and an untracked file)." \
  "The superproject sees libs/sub as modified; the submodule commit itself is unchanged."
sub="$(bk_sub_remote)"
git -c protocol.file.allow=always submodule add -q "$sub" libs/sub
bk_commit "Add submodule libs/sub"
printf 'changed\n' >> libs/sub/lib.txt
printf 'untracked\n' > libs/sub/new.txt

bk_assert status "$(git status --porcelain)" " M libs/sub"
bk_assert submodule-state "$(git submodule status | cut -c1)" " "
bk_done
