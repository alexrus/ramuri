#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start_in 87-edge-same-name-second project "Local repo, no remote, branch_a checked out with an unstaged change. Same folder name (project) as 86-edge-same-name-first/project, different parent folder." \
  "Open this together with 86-edge-same-name-first/project to see how the app tells two repos with the same name apart."
bk_write a.txt "one"
bk_commit "Add a.txt"
git checkout -q -b branch_a
bk_write a.txt "one, changed on branch_a"

bk_assert dir-name "$(basename "$PWD")" project
bk_assert branch "$(git symbolic-ref --short HEAD)" branch_a
bk_assert codes "$(git status --porcelain | cut -c1-2 | tr '\n' ',')" " M,"
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
