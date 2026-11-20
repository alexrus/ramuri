#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 48-op-conflict-multiple-kinds "Local repo, no remote, merge stopped with four kinds of conflict at once." \
  "mod.txt: both modified (UU). del_us.txt: deleted by us, modified by them (DU). del_them.txt: modified by us, deleted by them (UD). both.txt: added by both (AA)."
bk_write mod.txt "base"
bk_write del_us.txt "base"
bk_write del_them.txt "base"
bk_commit "Add base files"

git checkout -q -b ours
bk_write mod.txt "ours"
git rm -q del_us.txt
bk_write del_them.txt "ours edit"
bk_write both.txt "ours"
bk_commit "ours"
git checkout -q main

git checkout -q -b theirs
bk_write mod.txt "theirs"
bk_write del_us.txt "theirs edit"
git rm -q del_them.txt
bk_write both.txt "theirs"
bk_commit "theirs"

git checkout -q ours
git merge --no-edit theirs >/dev/null 2>&1 || true

bk_assert codes "$(git status --porcelain | cut -c1-2 | LC_ALL=C sort | tr '\n' ',')" "AA,DU,UD,UU,"
bk_done
