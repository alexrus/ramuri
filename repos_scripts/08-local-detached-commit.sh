#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 08-local-detached-commit "Local repo, no remote, HEAD detached at an older commit (main is 2 commits ahead)."
bk_write f.txt "v2"
bk_commit "Second commit"
bk_write f.txt "v3"
bk_commit "Third commit"
git checkout -q --detach HEAD~2

bk_assert detached "$(git symbolic-ref -q HEAD || echo detached)" detached
bk_assert main-commits "$(git rev-list --count main)" 3
bk_assert head-commits "$(git rev-list --count HEAD)" 1
bk_assert remotes "$(git remote | wc -l | tr -d ' ')" 0
bk_done
