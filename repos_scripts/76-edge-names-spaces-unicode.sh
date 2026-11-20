#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start "76-edge-names é 日本" "Repo whose directory, remote path, branch and file names contain spaces and unicode." \
  "Branch feature/é-日本 is pushed to origin; the file is 'my file é.txt'."
bk_write "my file é.txt" "unicode file name"
bk_commit "Add file with spaces and unicode"
bk_remote_init origin
git checkout -q -b "feature/é-日本"
bk_write "dir with space/ü.txt" "nested"
bk_commit "Work on unicode branch"
git push -q -u origin "feature/é-日本"

bk_assert files "$(git -c core.quotepath=off ls-files | tr '\n' ',')" "README.md,dir with space/ü.txt,my file é.txt,"
bk_assert branch "$(git symbolic-ref --short HEAD)" "feature/é-日本"
bk_assert ahead-behind "$(bk_ahead_behind "feature/é-日本")" "0 0"
bk_done
