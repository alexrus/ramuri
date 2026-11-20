#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 84-edge-corrupt "Local repo, no remote, corrupted: the loose object of HEAD's root tree was truncated to zero bytes (git fsck fails)."
bk_write a.txt "content"
bk_commit "Second commit"
tree=$(git rev-parse 'HEAD^{tree}')
obj=".git/objects/${tree:0:2}/${tree:2}"
chmod u+w "$obj"
: > "$obj"

bk_assert fsck "$(git fsck >/dev/null 2>&1 && echo ok || echo corrupt)" corrupt
bk_done
