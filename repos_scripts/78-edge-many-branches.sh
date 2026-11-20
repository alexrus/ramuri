#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 78-edge-many-branches "Repo with remote origin: 300 local branches (branch_N) and 300 more branches that exist only on origin (remote_N)."
for i in 1 2 3 4 5 6 7 8 9 10; do
  bk_write f.txt "version $i"
  bk_commit "Commit $i"
done
bk_remote_init origin

i=1
while [ "$i" -le 300 ]; do
  printf 'create refs/heads/branch_%d HEAD~%d\n' "$i" "$((i % 10))"
  printf 'create refs/heads/remote_%d HEAD~%d\n' "$i" "$(((i + 3) % 10))"
  i=$((i + 1))
done | git update-ref --stdin
git push -q origin 'refs/heads/remote_*:refs/heads/remote_*'
git for-each-ref --format='delete %(refname)' 'refs/heads/remote_*' | git update-ref --stdin
git fetch -q origin

bk_assert local-branches "$(git for-each-ref refs/heads | wc -l | tr -d ' ')" 301
bk_assert remote-branches "$(git for-each-ref 'refs/remotes/origin/remote_*' | wc -l | tr -d ' ')" 300
bk_assert fast "$([ "$SECONDS" -lt 60 ] && echo yes || echo "no (${SECONDS}s)")" yes
bk_done
