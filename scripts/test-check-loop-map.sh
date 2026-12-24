#!/usr/bin/env bash
# Exercise check-loop-map.sh on a tiny offline tree. Exit codes under test:
# 0 complete map (a forward import is allowed only when its row names it), 1 a missing/duplicate/stale row, wrong count or import order, 2 nothing to check.
set -euo pipefail
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
check="$(cd "$(dirname "$0")" && pwd)/check-loop-map.sh"

# fixture: Loops <- LoopB, mapped in order with a correct count; each case then breaks one thing.
fixture() {
  rm -rf "$tmp/verify" "$tmp/docs"
  mkdir -p "$tmp/verify" "$tmp/docs/research"
  echo 'theorem a : True := trivial' > "$tmp/verify/Loops.lean"
  printf 'import Loops\ntheorem b : True := trivial\n' > "$tmp/verify/LoopB.lean"
  cat > "$tmp/docs/research/loops-proof-map.md" <<'MD'
The 2 `verify/Loop*.lean` files prove this in layers.
| `Loops.lean` | model |
| `LoopB.lean` | uses it |
MD
}
map="$tmp/docs/research/loops-proof-map.md"
expect() {  # expect RC NAME: run the check, compare the exit code
  local rc=0; bash "$check" "$tmp" >/dev/null 2>&1 || rc=$?
  [ "$rc" = "$1" ] || { echo "FAIL $2: rc $rc, want $1" >&2; exit 1; }
  echo "ok $2"
}
fixture; expect 0 complete
fixture; sed -i '/LoopB.lean/d' "$map"; sed -i 's/The 2/The 1/' "$map"; expect 1 missing-row
fixture; echo '| `LoopB.lean` | again |' >> "$map"; expect 1 duplicate-row
fixture; echo '| `LoopGone.lean` | stale |' >> "$map"; expect 1 stale-row
fixture; sed -i 's/The 2/The 3/' "$map"; expect 1 wrong-count
fixture; printf 'The 2 `verify/Loop*.lean` files\n| `LoopB.lean` | x |\n| `Loops.lean` | y |\n' > "$map"; expect 1 import-order
fixture; printf 'The 2 `verify/Loop*.lean` files\n| `LoopB.lean` (← Loops) | x |\n| `Loops.lean` | y |\n' > "$map"; expect 0 declared-forward
fixture; printf 'The 2 `verify/Loop*.lean` files\n| `LoopB.lean` (← Family) | x |\n| `Loops.lean` | y |\n' > "$map"; expect 1 note-names-other
fixture; : > "$map"; expect 2 empty-map
