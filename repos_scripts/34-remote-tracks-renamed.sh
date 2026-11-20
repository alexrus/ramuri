#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 34-remote-tracks-renamed "Local repo with remote origin; local branch feature tracks origin/other_name (different name than its upstream)."
bk_remote_init origin
bk_remote_advance origin other_name "Work on other_name"
git fetch -q origin
git checkout -q -b feature --track origin/other_name
git checkout -q main

bk_assert upstream "$(git rev-parse --abbrev-ref feature@{upstream})" origin/other_name
bk_assert ahead-behind "$(bk_ahead_behind feature)" "0 0"
bk_done
