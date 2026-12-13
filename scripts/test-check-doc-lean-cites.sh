#!/usr/bin/env bash
# Exercise check-doc-lean-cites.sh on a tiny offline tree (fixture verify/ + docs/), no Lean build.
# Exit codes under test: 0 all cites/names resolve, 1 a stale or unknown one, 2 no cites at all.
set -euo pipefail
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/scripts"
cp "$(dirname "$0")/check-doc-lean-cites.sh" "$tmp/scripts/"

# fixture: a valid tree; each case may then break one thing.
fixture() {
  rm -rf "$tmp/verify" "$tmp/docs"
  mkdir -p "$tmp/verify" "$tmp/docs"
  cat > "$tmp/verify/Loops.lean" <<'LEAN'
structure Lane where
  stepOk : Nat
theorem fold_eq : True := trivial
LEAN
  cat > "$tmp/docs/ch.md" <<'MD'
`fold_eq` (Loops.lean:3) proves it; see `verify/Loops.lean` and its field `Lane.stepOk`.
Unrelated prose may say `cargo` freely: this line names no Lean source.
MD
}
case_no=0
run() {  # run EXPECTED_EXIT DESCRIPTION EXPECTED_OUTPUT_LINE
  local expected="$1" what="$2" want="$3" status=0
  case_no=$((case_no + 1))
  bash "$tmp/scripts/check-doc-lean-cites.sh" > "$tmp/out" 2>&1 || status=$?
  if [[ "$status" -ne "$expected" ]] || ! command grep -qF -- "$want" "$tmp/out"; then
    echo "FAIL case $case_no ($what): exit $status, wanted $expected and '$want'"; cat "$tmp/out"; exit 1
  fi
  echo "ok $case_no: $what (exit $status)"
}

fixture; run 0 "valid cite, file name, field; out-of-scope line ignored" \
  "OK: 1 Lean cites resolve, 1 Lean file names exist, 2 Lean-context names declared"
fixture; sed -i 's/Loops.lean:3/Loops.lean:2/' "$tmp/docs/ch.md"
run 1 "cite points at the wrong line" "stale cite: "
fixture; sed -i 's/fold_eq` (/fold_eqq` (/' "$tmp/docs/ch.md"
run 1 "cited name not declared on that line" "stale cite: "
fixture; sed -i 's#verify/Loops.lean`#verify/Gone.lean`#' "$tmp/docs/ch.md"
run 1 "backticked .lean file does not exist" "missing file: "
fixture; sed -i 's/Lane.stepOk/Lane.stepOK/' "$tmp/docs/ch.md"
run 1 "misspelled field in Lean context" "undeclared name: "
fixture; sed -i 's/`cargo`/`cargo` in Loops.lean/' "$tmp/docs/ch.md"
run 1 "same unknown name becomes in scope once the line names a .lean" "\`cargo\`"
fixture; printf 'theorem other_thm : True := trivial\n' > "$tmp/verify/Other.lean"
sed -i 's/`cargo` freely/`other_thm` in the Loops.lean style/' "$tmp/docs/ch.md"
run 0 "name declared in another verify/ file: a .lean mention is context, not the source (#1397)" \
  "3 Lean-context names declared"
fixture; echo 'no cites here' > "$tmp/docs/ch.md"
run 2 "no cites at all is an error, not a vacuous pass" "no cites found"
echo "all $case_no cases pass"
