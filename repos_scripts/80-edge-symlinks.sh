#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 80-edge-symlinks "Local repo, no remote, three committed symlinks: to a file, to a directory, and a dangling one."
mkdir real_dir
printf 'inside\n' > real_dir/x.txt
ln -s README.md link-to-file
ln -s real_dir link-to-dir
ln -s does-not-exist dangling
bk_commit "Add symlinks"

bk_assert symlinks "$(git ls-files -s | grep -c '^120000')" 3
bk_assert clean "$(git status --porcelain)" ""
bk_done
