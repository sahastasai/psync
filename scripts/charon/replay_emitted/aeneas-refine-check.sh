# #1737: check ReplayRefine1737.lean appended to the Aeneas V1 output, in a proj built by
# aeneas-lean-elab.sh. Usage: bash aeneas-refine-check.sh PROJ_DIR OUT_FILE
set -euo pipefail
proj=${1:?PROJ_DIR}; log=${2:?OUT_FILE}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
gen=$repo/docs/evidence/1737/aeneas-20261219/V1_inline_empty_match/ReplaySync1737.lean
export PATH=$HOME/.elan/toolchains/leanprover--lean4---v4.36.0/bin:$PATH
cd "$proj"
{ cat "$gen"; echo; cat "$here/aeneas/ReplayRefine1737.lean"; echo
  for t in replaySpec_seqSpec loop_nil loop_err loop_ok replay_state_loop_spec; do echo "#print axioms replay_sync1737.$t"; done
} > ReplayRefine1737.lean
rc=0; lake env lean ReplayRefine1737.lean > "$log" 2>&1 || rc=$?
echo "refine_rc=$rc" >> "$log"; cat "$log"; exit $rc
