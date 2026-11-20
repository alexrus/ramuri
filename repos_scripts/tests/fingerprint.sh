#!/bin/bash
# Prints a stable state dump of every repo (and bare remote) under <repos_dir>.
# Two generate.sh runs into different dirs must give identical output.
# Usage: fingerprint.sh <repos_dir>
set -u
dir="${1:?usage: fingerprint.sh <repos_dir>}"
dir="${dir%/}"

dump() {
  local label=$1 path=$2
  echo "== $label"
  { git -C "$path" rev-parse HEAD 2>&1 || echo ERR; } | sed "s#$dir#<DIR>#g"
  { git -C "$path" for-each-ref --format='%(refname) %(objectname)' 2>&1 || echo ERR; } | sed "s#$dir#<DIR>#g"
  { git -C "$path" status --porcelain 2>&1 || echo ERR; } | sed "s#$dir#<DIR>#g"
  { git -C "$path" stash list 2>&1 || echo ERR; } | sed "s#$dir#<DIR>#g"
}

for r in "$dir"/*/; do
  name=$(basename "$r")
  [ "$name" = remotes ] && continue
  dump "$name" "${r%/}"
done
for r in "$dir"/remotes/*/; do
  [ -d "$r" ] || continue
  dump "remotes/$(basename "$r")" "${r%/}"
done
