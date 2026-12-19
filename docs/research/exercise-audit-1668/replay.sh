#!/usr/bin/env bash
# Run through trs with 6G RAM and 2 CPUs. Mutants are local and always restored.
set -euo pipefail
cd "$(dirname "$0")/../../.."
evidence=docs/research/exercise-audit-1668
finder=psync-graph/src/effects/finder.rs
backup=$(mktemp)
cp "$finder" "$backup"
trap 'cp "$backup" "$finder"; rm -f "$backup"' EXIT

cargo test -p psync-graph --no-default-features --lib > "$evidence/nofeat.log" 2>&1
cargo test -p psync-graph --features cli --lib > "$evidence/cli.log" 2>&1

reject() {
  local name=$1 status=0
  cargo test -p psync-graph --no-default-features --lib \
    tests::a_rename_orders_reads_of_both_paths -- --exact \
    > "$evidence/$name.log" 2>&1 || status=$?
  test "$status" = 101
  rg -q 'tests::a_rename_orders_reads_of_both_paths \.\.\. FAILED' "$evidence/$name.log"
  rg -q 'test result: FAILED\. 0 passed; 1 failed' "$evidence/$name.log"
  if rg -q 'error\[E[0-9]+\]' "$evidence/$name.log"; then return 1; fi
  echo "REJECTED $name exit=$status"
}

sed 's/self.push(Domain::Fs, kind, target_of(arg0), op.clone(), false);/if last != "rename" { self.push(Domain::Fs, kind, target_of(arg0), op.clone(), false); }/' \
  "$backup" > "$finder"
reject drop-source

sed 's/"rename" | "copy" | "hard_link"/"copy" | "hard_link"/' "$backup" > "$finder"
reject drop-destination

sed 's/Target::Literal(s.value())/Target::Any/' "$backup" > "$finder"
reject erase-literal-distinction

cp "$backup" "$finder"
cmp "$backup" "$finder"
cargo test -p psync-graph --no-default-features --lib \
  tests::a_rename_orders_reads_of_both_paths -- --exact > "$evidence/restored.log" 2>&1
scripts/check-book.sh > "$evidence/book.log" 2>&1
printf 'RENAME_EXERCISE_REPLAY_PASS\n'
