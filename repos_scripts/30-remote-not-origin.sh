#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 30-remote-not-origin "Local repo whose only remote is named github (not origin); main in sync with github/main."
bk_remote_init github

bk_assert remotes "$(git remote | tr '\n' ',')" "github,"
bk_assert ahead-behind "$(bk_ahead_behind main)" "0 0"
bk_done
