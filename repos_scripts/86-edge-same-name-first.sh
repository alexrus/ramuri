#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start_in 86-edge-same-name-first project "Local repo, no remote, main checked out, no changes. Same folder name (project) as 87-edge-same-name-second/project, different parent folder." \
  "Open this together with 87-edge-same-name-second/project to see how the app tells two repos with the same name apart."

bk_assert dir-name "$(basename "$PWD")" project
bk_assert branch "$(git symbolic-ref --short HEAD)" main
bk_assert clean "$(git status --porcelain)" ""
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
