#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 11-local-base-master "Local repo, no remote, base branch is master (there is no main), plus a feature branch."
git branch -m main master
git checkout -q -b feature
bk_write feature.txt "feature work"
bk_commit "Work on feature"
git checkout -q master

bk_assert branches "$(git branch --format='%(refname:short)' | LC_ALL=C sort | tr '\n' ',')" "feature,master,"
bk_assert head "$(git symbolic-ref --short HEAD)" master
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
