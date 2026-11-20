#!/bin/bash
# Builds all test repos into $REPOS_DIR (default: <project>/repos).
# Usage: generate.sh [prefix]    e.g. generate.sh 07   or   generate.sh 2
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
. "$HERE/lib.sh"

PREFIX="${1:-}"

case "$REPOS_DIR" in
  ""|/|"$HOME") echo "generate.sh: refusing to use REPOS_DIR='$REPOS_DIR'" >&2; exit 1 ;;
esac

scripts=()
for f in "$HERE"/[0-9][0-9]-*.sh; do
  [ -e "$f" ] || continue
  b=$(basename "$f" .sh)
  case "$b" in "$PREFIX"*) scripts+=("$f") ;; esac
done

if [ "${#scripts[@]}" -eq 0 ]; then
  echo "generate.sh: no scripts match '$PREFIX'" >&2
  exit 1
fi

mkdir -p "$REPOS_DIR"
if [ -z "$PREFIX" ]; then
  # Only generated entries: NN-* repos (and their --wt- siblings) and remotes/.
  for p in "$REPOS_DIR"/[0-9][0-9]-* "$REPOS_DIR/remotes"; do
    if [ -e "$p" ] || [ -L "$p" ]; then
      chmod -R u+w "$p" 2>/dev/null || true
      rm -rf "$p"
    fi
  done
else
  for f in "${scripts[@]}"; do bk_wipe_repo "$(basename "$f" .sh)"; done
fi
mkdir -p "$REMOTES_DIR"

fails=()
built=0
for f in "${scripts[@]}"; do
  b=$(basename "$f" .sh)
  if [ ! -f "$HERE/SCENARIOS.md" ] || ! grep -qF "$b" "$HERE/SCENARIOS.md"; then
    echo "WARN: $b not in SCENARIOS.md"
  fi
  if /bin/bash "$f"; then
    built=$((built + 1))
  else
    echo "FAILED: $b" >&2
    fails+=("$b")
  fi
done

echo "built $built, failed ${#fails[@]}"
if [ "${#fails[@]}" -ne 0 ]; then
  echo "failed scripts: ${fails[*]}" >&2
  exit 1
fi
