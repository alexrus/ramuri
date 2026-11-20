#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 12-local-base-trunk "Local repo, no remote, base branch is trunk (there is no main or master), plus a feature branch."
git branch -m main trunk
git checkout -q -b feature
bk_write feature.txt "feature work"
bk_commit "Work on feature"
git checkout -q trunk

bk_assert branches "$(git branch --format='%(refname:short)' | LC_ALL=C sort | tr '\n' ',')" "feature,trunk,"
bk_assert head "$(git symbolic-ref --short HEAD)" trunk
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
