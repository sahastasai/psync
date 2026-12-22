#!/usr/bin/env bash
# #1509: named loop proof pins, plus rejection of two source mutations.
set -euo pipefail
cd "$(dirname "$0")/.."
tc=$(<lean-toolchain)
bin=${LEAN_BIN:-$HOME/.elan/toolchains/$(sed 's|/|--|; s|:|---|' <<<"$tc")/bin}
LAKE=${LAKE:-$bin/lake}
[ -x "$LAKE" ] || { echo "loop-srcmut: no lake at $LAKE"; exit 2; }
export PATH="$bin:$PATH"
D=${LOOP_MUT_LOG_DIR:-$(mktemp -d /tmp/psync-loop-logs.XXXXXX)}
mkdir -p "$D"
D=$(cd "$D" && pwd)
W=$(mktemp -d /tmp/psync-loop-mut.XXXXXX)
trap 'rm -rf "$W"' EXIT
"$LAKE" build Loops CharonReplayEq > "$D/build.log" 2>&1
for src in Loops CharonReplayEq; do
  "$LAKE" env lean "$src.lean" > "$D/$src-control.log" 2>&1
done
# Exact axiom outputs pin both the declaration and its trust boundary.
command grep -Fx "'Psync.prefetch_correct' depends on axioms: [propext, Classical.choice, Quot.sound]" "$D/Loops-control.log"
command grep -Fx "'PsyncCharon.Replay.mutant_breaks_fold' does not depend on any axioms" "$D/CharonReplayEq-control.log"
# Remove only prefetch_correct's rest/prefix independence premise.
awk '
  /^theorem prefetch_correct / {inside=1}
  inside && /\(h : ∀ i j, i < j → j < n → Independent \(r i\) \(p j\)\)/ {
    sub(/\(h : ∀ i j, i < j → j < n → Independent \(r i\) \(p j\)\)/, "(h : True)"); count++
  }
  {print}
  inside && /^\/\-!/ {inside=0}
  END {if (count != 1) exit 2}
' Loops.lean > "$W/NoIndependence.lean"
# Restore the original rest argument: the next-slot write witness disappears.
anchor='if k = 1 then (2, [1]) else σ k'
[ "$(command grep -cF "$anchor" CharonReplayEq.lean)" = 1 ]
sed 's/if k = 1 then (2, \[1\]) else σ k/σ k/' CharonReplayEq.lean > "$W/NoAlias.lean"
reject_at() {
  local file=$1 src=$2 theorem=$3 lo hi
  lo=$(awk -v name="$theorem" '$1=="theorem" && $2==name {print NR}' "$src.lean")
  hi=$(awk -v lo="$lo" 'NR>lo && /^(theorem |end )/ {print NR; exit}' "$src.lean")
  [ -n "$lo" ] && [ -n "$hi" ]
  if "$LAKE" env lean "$W/$file.lean" > "$D/$file.log" 2>&1; then
    echo "UNEXPECTED_PASS $file"; exit 1
  fi
  # A nonzero exit alone is insufficient: require an error in this declaration.
  awk -F: -v lo="$lo" -v hi="$hi" -v file="$file.lean" '
    index($1,file) && $2>=lo && $2<hi && /: error:/ {found=1}
    END {exit !found}
  ' "$D/$file.log"
  echo "REJECTED $file at $theorem"
}
reject_at NoIndependence Loops prefetch_correct
reject_at NoAlias CharonReplayEq mutant_breaks_fold
printf 'LOOP_SRCMUT_PASS logs=%s\n' "$D"
