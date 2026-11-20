#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

BK_NAME=74-edge-bare-repo
bk_wipe_repo "$BK_NAME"
tmp=$(mktemp -d)
git init -q -b main "$tmp/w"
bk_tick
(
  cd "$tmp/w"
  printf 'content\n' > a.txt
  git add -A
  git commit -q -m "Initial commit"
)
git clone -q --bare "$tmp/w" "$REPOS_DIR/$BK_NAME"
chmod -R u+w "$tmp"
rm -rf "$tmp"

cd "$REPOS_DIR/$BK_NAME"
bk_readme "Bare repository (no working tree), one commit." \
  "README.md sits next to the git data (HEAD, objects, refs), not inside any commit."

bk_assert bare "$(git rev-parse --is-bare-repository)" true
bk_assert commits "$(git rev-list --count main)" 1
bk_done
