#!/usr/bin/env bash
# Each learning/2026-*.md entry needs a heading for each part of BRAHMAN rule 3.
# Usage: scripts/check-learning-headings.sh [DIR]   (DIR defaults to the repo root)
set -u
cd "${1:-$(dirname "$0")/..}" || exit 2
rc=0
shopt -s nullglob
entries=(learning/2026-*.md)
((${#entries[@]})) || { echo "no learning entries found"; exit 2; }
for f in "${entries[@]}"; do
  for p in "see it how it is" "see it better than it is" "make it how you see it"; do
    if ! grep -q -i -E "^#+ .*${p}" "$f"; then echo "MISSING [$p] in $f"; rc=1; fi
  done
done
echo "checked ${#entries[@]} entries, rc=$rc"
exit $rc
