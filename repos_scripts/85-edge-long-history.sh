#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_init 85-edge-long-history
bk_readme "Local repo, no remote, 5000 commits on main (built with git fast-import), clean working tree."

readme=$(cat README.md)
{
  i=1
  while [ "$i" -le 5000 ]; do
    ts=$((BK_CLOCK + i * 600))
    msg="Commit $i"
    body="version $i"
    printf 'commit refs/heads/main\ncommitter %s <%s> %s +0000\n' "$GIT_COMMITTER_NAME" "$GIT_COMMITTER_EMAIL" "$ts"
    printf 'data %d\n%s\n' "${#msg}" "$msg"
    if [ "$i" -eq 1 ]; then
      printf 'M 100644 inline README.md\ndata %d\n%s\n' "$((${#readme} + 1))" "$readme"
    fi
    printf 'M 100644 inline f.txt\ndata %d\n%s\n' "${#body}" "$body"
    i=$((i + 1))
  done
} | git fast-import --quiet
git reset -q --hard

bk_assert commits "$(git rev-list --count HEAD)" 5000
bk_assert clean "$(git status --porcelain)" ""
bk_assert fast "$([ "$SECONDS" -lt 60 ] && echo yes || echo "no (${SECONDS}s)")" yes
bk_done
