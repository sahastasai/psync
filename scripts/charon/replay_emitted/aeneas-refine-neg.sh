# #1737 negation controls for aeneas-refine-check.sh: the control must pass, and each mutant
# (a changed generated body or a wrong spec) must fail to elaborate. Usage: bash aeneas-refine-neg.sh PROJ_DIR OUT_DIR
set -uo pipefail
proj=${1:?PROJ_DIR}; od=${2:?OUT_DIR}
test ! -e "$od" || { echo "exists: $od"; exit 1; }
mkdir -p "$od"
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
gen=$repo/docs/evidence/1737/aeneas-20261219/V1_inline_empty_match/ReplaySync1737.lean
rs=$here/aeneas/ReplayRefine1737.lean; ss=$here/aeneas/SeqRefine1737.lean
ns=$here/aeneas/NeverRefine1737.lean
sum=$od/summary.txt; bad=0
run() { # name gen proofs expect(pass|fail)
  local rc=0
  GEN=$2 PROOFS=$3 CHECK_FILE=Neg_$1.lean bash "$here/aeneas-refine-check.sh" "$proj" "$od/$1.log" > /dev/null 2>&1 || rc=$?
  local first; first=$(command grep -m1 ': error' "$od/$1.log" | cut -c1-200)
  # A mutant counts only if its first error lies in the proofs, after the (generated) definitions.
  local el; el=$(printf '%s' "$first" | sed -n 's/^[^:]*:\([0-9]*\):.*/\1/p'); local gl; gl=$(wc -l < "$2")
  if { [ "$4" = pass ] && [ $rc = 0 ]; } || { [ "$4" = fail ] && [ $rc != 0 ] && { { [ -n "$el" ] && [ "$el" -gt "$gl" ]; } || command grep -q 'non_std=sorryAx' "$od/$1.log"; }; }; then v=OK; else v=BAD; bad=1; fi
  echo "$v $1 expect=$4 rc=$rc first_error=${first:-none}" | tee -a "$sum"
}
mut() { # name src sed-expr -> mutant path; asserts the edit changed exactly the source
  local m=$od/$1.$(basename "$2"); sed "$3" "$2" > "$m"; echo "$m"
}
run control "$gen" "$rs $ss $ns" pass
# M1: replay_state pushes a value after the first error (writes what it must not).
m=$(mut m1_push_after_err "$gen" 's/^          ok (done (r2, out))$/          let out2 ← alloc.vec.Vec.push out 0#u32\n          ok (done (r2, out2))/')
cmp -s "$gen" "$m" && bad=1
run m1_push_after_err "$m" "$rs $ss $ns" fail
# M2: replay swallows the error and returns Ok.
m=$(mut m2_swallow_err "$gen" 's/^          ok (done r2)$/          ok (done (core.result.Result.Ok out))/')
cmp -s "$gen" "$m" && bad=1
run m2_swallow_err "$m" "$rs $ss $ns" fail
# M3: sequential skips an Err instead of stopping.
m=$(mut m3_seq_skip_err "$gen" 's/^      ok (done r)$/      ok (cont (iter1, out))/')
cmp -s "$gen" "$m" && bad=1
run m3_seq_skip_err "$m" "$rs $ss $ns" fail
# M4: wrong reference spec: the error case keeps the error value in the prefix.
m=$(mut m4_wrong_spec "$rs" 's/^  | .Err e :: _, acc => (.Err e, acc)$/  | .Err e :: _, acc => (.Err e, acc ++ [e])/')
cmp -s "$rs" "$m" && bad=1
run m4_wrong_spec "$gen" "$m $ss $ns" fail
# M5: a proof replaced by sorry elaborates with a warning only; the axiom gate must reject it.
m=$(mut m5_sorry_proof "$ss" 's/^  | nil => intro it out hit _; exact ⟨_, rloop_nil it out hit, rfl⟩$/  | nil => sorry/')
cmp -s "$ss" "$m" && bad=1
run m5_sorry_proof "$gen" "$rs $m $ns" fail
# M6: empty-type elimination must not work for an inhabited payload.
m=$(mut m6_inhabited_payload "$ns" 's/Never/Unit/g')
cmp -s "$ns" "$m" && bad=1
run m6_inhabited_payload "$gen" "$rs $ss $m" fail
# M7: changing the reachable Ok branch must not be justified by an empty Err arm.
m=$(mut m7_changed_ok "$ns" 's/    (match item with | .Ok v => good v | .Err p => left p) =/    (match item with | .Ok v => fail panic | .Err p => left p) =/')
cmp -s "$ns" "$m" && bad=1
run m7_changed_ok "$gen" "$rs $ss $m" fail
command grep -q '^OK control' "$sum" || { echo "control failed: mutant verdicts are void" | tee -a "$sum"; bad=1; }
echo "NEG_RESULT=$([ $bad = 0 ] && echo PASS || echo FAIL)" | tee -a "$sum"
exit $bad
