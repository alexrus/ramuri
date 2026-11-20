#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 31-remote-deleted "Local repo whose remote origin directory no longer exists; the remote-tracking refs are still there."
bk_remote_init origin
bk_write a.txt "a"
bk_commit "Local commit"
bare="$(bk_remote_path origin)"
chmod -R u+w "$bare"
rm -rf "$bare"

bk_assert remote-dir "$([ -e "$bare" ] && echo present || echo missing)" missing
bk_assert tracking-ref "$(git rev-parse -q --verify refs/remotes/origin/main >/dev/null && echo yes || echo no)" yes
bk_assert ahead-behind "$(bk_ahead_behind main)" "1 0"
bk_done
