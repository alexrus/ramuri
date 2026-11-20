#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 09-local-detached-tag "Local repo, no remote, HEAD detached at tag v1.0 (main is 2 commits ahead)."
git tag v1.0
bk_write f.txt "v2"
bk_commit "Second commit"
bk_write f.txt "v3"
bk_commit "Third commit"
git checkout -q v1.0

bk_assert detached "$(git symbolic-ref -q HEAD || echo detached)" detached
bk_assert tag "$(git describe --tags --exact-match)" v1.0
bk_assert main-commits "$(git rev-list --count main)" 3
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
