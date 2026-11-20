#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 77-edge-many-files "Local repo, no remote, 3000 tracked files in 50 directories, 20 of them modified (unstaged)."
d=0
while [ "$d" -lt 50 ]; do mkdir -p "src/d$d"; d=$((d + 1)); done
i=1
while [ "$i" -le 3000 ]; do
  printf 'file %d\n' "$i" > "src/d$((i % 50))/f$i.txt"
  i=$((i + 1))
done
bk_commit "Add 3000 files"
i=1
while [ "$i" -le 20 ]; do
  printf 'modified %d\n' "$i" >> "src/d$((i % 50))/f$i.txt"
  i=$((i + 1))
done

bk_assert tracked "$(git ls-files | wc -l | tr -d ' ')" 3001
bk_assert modified "$(git status --porcelain | grep -c '^ M')" 20
bk_assert fast "$([ "$SECONDS" -lt 60 ] && echo yes || echo "no (${SECONDS}s)")" yes
bk_done
