#!/usr/bin/env bash
# Every Lean root in verify/lakefile.lean is named in verify/README.md as `Root.lean`.
# Usage: scripts/check-verify-docs.sh [LAKEFILE] [README]
set -euo pipefail
here=$(dirname "$0")/../verify
lakefile=${1:-$here/lakefile.lean}
readme=${2:-$here/README.md}
roots=$(sed -n 's/.*roots := #\[\(.*\)\].*/\1/p' "$lakefile" | tr -d '`,' | tr ' ' '\n' | sed '/^$/d')
[ -n "$roots" ] || { echo "no roots found in $lakefile" >&2; exit 2; }
missing=0
for r in $roots; do
  command grep -qE '[`/]'"$r"'\.lean`' "$readme" || { echo "undocumented root: $r.lean" >&2; missing=1; }
done
[ "$missing" = 0 ] && echo "OK: $(echo "$roots" | wc -l) roots documented in $readme"
exit "$missing"
