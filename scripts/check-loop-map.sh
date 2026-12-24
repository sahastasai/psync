#!/usr/bin/env bash
# docs/research/loops-proof-map.md covers verify/Loop*.lean exactly: one table row per file,
# no row for a missing file, the header's "The N `verify/Loop*.lean` files" equals the
# file count, and every Loop* file a mapped file imports has an earlier row.
# Usage: scripts/check-loop-map.sh [ROOT]   (default: the repo root)
set -euo pipefail
root=${1:-$(cd "$(dirname "$0")/.." && pwd)}
map=$root/docs/research/loops-proof-map.md
mapfile -t files < <(cd "$root/verify" && ls Loop*.lean | sort)
mapfile -t rows < <(sed -nE 's/^\| `(Loop[A-Za-z0-9_]*\.lean)`.*/\1/p' "$map")
[ "${#files[@]}" -gt 0 ] && [ "${#rows[@]}" -gt 0 ] || { echo "no Loop files or rows under $root" >&2; exit 2; }
bad=0
for f in "${files[@]}"; do
  n=$(printf '%s\n' "${rows[@]}" | command grep -cxF "$f" || true)
  [ "$n" = 1 ] || { echo "$f: $n rows (want 1)" >&2; bad=1; }
done
seen=()
for r in "${rows[@]}"; do
  [ -f "$root/verify/$r" ] || { echo "row for missing file: $r" >&2; bad=1; continue; }
  for imp in $(sed -nE 's/^import (Loop[A-Za-z0-9_]*)$/\1/p' "$root/verify/$r"); do
    printf '%s\n' "${seen[@]}" | command grep -qxF "$imp.lean" \
      || { echo "$r imports $imp, which has no earlier row" >&2; bad=1; }
  done
  seen+=("$r")
done
claim=$(sed -nE 's/.*The ([0-9]+) `verify\/Loop\*\.lean` files.*/\1/p' "$map")
[ "$claim" = "${#files[@]}" ] || { echo "header says ${claim:-nothing}, verify/ has ${#files[@]} Loop files" >&2; bad=1; }
[ "$bad" = 0 ] || exit 1
echo "OK: ${#files[@]} Loop files, one row each, imports listed earlier"
