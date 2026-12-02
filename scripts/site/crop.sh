#!/usr/bin/env bash
# Cuts the focused feature crops for the landing page from the demo captures.
#
#   scripts/site/crop.sh [shots-dir]   # default: /Users/Shared/RamuriDemo/shots
#
# Rectangles come from scripts/site/crops.json, in 1600 x 991 window space, and
# are scaled to each capture's real size. Output: site/images/crops/<name>[-dark].png,
# at most 1400 px wide.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
SHOTS=${1:-/Users/Shared/RamuriDemo/shots}
OUT=$ROOT/site/images/crops
mkdir -p "$OUT"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

names=$(node -e 'for (const k of Object.keys(require(process.argv[1]))) if (!k.startsWith("_")) console.log(k)' "$ROOT/scripts/site/crops.json")
for name in $names; do
  for suffix in "" "-dark"; do
    base=$(node -e 'const v = require(process.argv[1])[process.argv[2]]; console.log(Array.isArray(v) ? process.argv[2] : v.src)' "$ROOT/scripts/site/crops.json" "$name")
    src=$SHOTS/$base$suffix.png
    [[ -f $src ]] || { echo "missing $src" >&2; exit 1; }
    read -r width height < <(sips -g pixelWidth -g pixelHeight "$src" | awk '/pixel/ {printf "%s ", $2}'; echo)
    # sips silently skips a crop that touches the bottom edge, so stop one pixel short of it.
    read -r x y w h < <(node -e '
      const v = require(process.argv[1])[process.argv[2]];
      const [x, y, w, h] = Array.isArray(v) ? v : v.rect;
      const s = Number(process.argv[3]) / 1600;
      const [sx, sy, sw, sh] = [x, y, w, h].map((v) => Math.round(v * s));
      console.log(sx, sy, Math.min(sw, Number(process.argv[3]) - sx), Math.min(sh, Number(process.argv[4]) - sy - 1));' \
      "$ROOT/scripts/site/crops.json" "$name" "$width" "$height")
    # --cropOffset must come before -c, or sips crops around the centre.
    sips --cropOffset "$y" "$x" -c "$h" "$w" "$src" --out "$TMP/c.png" >/dev/null
    got=$(sips -g pixelWidth -g pixelHeight "$TMP/c.png" | awk '/pixel/ {printf "%s ", $2}')
    [[ $got == "$w $h " ]] || { echo "crop of $name$suffix came out $got, wanted $w $h" >&2; exit 1; }
    if (( w > 1400 )); then sips --resampleWidth 1400 "$TMP/c.png" --out "$OUT/$name$suffix.png" >/dev/null
    else cp "$TMP/c.png" "$OUT/$name$suffix.png"; fi
    echo "$name$suffix $(sips -g pixelWidth -g pixelHeight "$OUT/$name$suffix.png" | awk '/pixel/ {printf "%s ", $2}')"
  done
done
