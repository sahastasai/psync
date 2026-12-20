# #1737: check the proof files appended to the Aeneas V1 output, in a proj built by aeneas-lean-elab.sh,
# and print the axioms of every theorem they state. Usage: bash aeneas-refine-check.sh PROJ_DIR OUT_FILE
# Overrides (negation controls): GEN=generated Lean, PROOFS="file ..." (default: aeneas/*Refine1737.lean in order).
set -euo pipefail
proj=${1:?PROJ_DIR}; log=${2:?OUT_FILE}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
gen=${GEN:-$repo/docs/evidence/1737/aeneas-20261219/V1_inline_empty_match/ReplaySync1737.lean}
proofs=${PROOFS:-"$here/aeneas/ReplayRefine1737.lean $here/aeneas/SeqRefine1737.lean $here/aeneas/NeverRefine1737.lean"}
export PATH=$HOME/.elan/toolchains/leanprover--lean4---v4.36.0/bin:$PATH
out=${CHECK_FILE:-ReplayRefine1737.lean}
cd "$proj"
{ cat "$gen"; echo
  for f in $proofs; do cat "$f"; echo; done
  for f in $proofs; do sed -n 's/^theorem \([A-Za-z_0-9.]*\).*/#print axioms replay_sync1737.\1/p' "$f"; done
} > "$out"
rc=0; lake env lean "$out" > "$log" 2>&1 || rc=$?
# Axiom gate: every stated theorem reports axioms, all within the standard three (no sorryAx).
want=$(cat $proofs | command grep -c '^theorem ')
got=$(command grep -E -c "depends on axioms: \[|does not depend on any axioms$" "$log" || true)
extra=$(command grep -o "depends on axioms: \[[^]]*\]" "$log" | sed 's/.*\[//; s/\]//' | tr ',' '\n' | tr -d ' ' \
  | command grep -v -x -e propext -e Classical.choice -e Quot.sound | sort -u | paste -sd, || true)
echo "axiom_gate theorems=$want reported=$got non_std=${extra:-none}" >> "$log"
if [ "$rc" = 0 ] && { [ "$got" != "$want" ] || [ -n "$extra" ]; }; then rc=3; fi
echo "refine_rc=$rc" >> "$log"; cat "$log"; exit $rc
