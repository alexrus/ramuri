#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/lib.sh"

bk_start 79-edge-large-binary "Local repo, no remote, a committed 20 MB binary file (big.bin) plus the same file modified in the working tree."
# Deterministic binary content (a NUL makes git treat it as binary): header + 20 MiB of zeros.
{ printf 'BIN\0'; dd if=/dev/zero bs=1048576 count=20 2>/dev/null; } > big.bin
bk_commit "Add big.bin"
printf 'tail' >> big.bin

bk_assert size-ok "$([ "$(wc -c < big.bin)" -ge 20971520 ] && echo yes || echo no)" yes
bk_assert tracked "$(git ls-files big.bin)" big.bin
bk_assert status "$(git status --porcelain)" " M big.bin"
bk_assert fast "$([ "$SECONDS" -lt 60 ] && echo yes || echo "no (${SECONDS}s)")" yes
bk_done
