#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
out=docs/research/exercise-audit-1668
ex3=$out/loops/ex3a.rs
ex5=$out/loops/ex5.rs
bak3=$(mktemp) bak5=$(mktemp)
cp "$ex3" "$bak3"
cp "$ex5" "$bak5"
trap 'cp "$bak3" "$ex3"; cp "$bak5" "$ex5"; rm -f "$bak3" "$bak5"' EXIT
export CARGO_BUILD_JOBS=2
cargo test -p psync-graph --no-default-features --lib > "$out/remaining-nofeat.log" 2>&1
cargo test -p psync-graph --features cli --lib > "$out/remaining-cli.log" 2>&1
cargo test --no-default-features --test graph > "$out/remaining-runtime.log" 2>&1
reject() {
 local logfile=$1 testname=$2
 shift 2
 local rc=0
 "$@" > "$out/$logfile.log" 2>&1 || rc=$?
 test "$rc" = 101
 rg -Fq "$testname ... FAILED" "$out/$logfile.log"
 if rg -q 'error\[E[0-9]+\]' "$out/$logfile.log"; then return 1; fi
 printf 'REJECTED %s exit=%s\n' "$logfile" "$rc"
}
sed 's/"out.json"/format!("{}.json", item.id)/' "$bak3" > "$ex3"
! cmp -s "$bak3" "$ex3"
reject remaining-constant-target-mutant tests::remaining_loop_exercise_reports_match_the_answers cargo test -p psync-graph --no-default-features --lib tests::remaining_loop_exercise_reports_match_the_answers -- --exact
cp "$bak3" "$ex3"
sed 's/    for key in keys {/    #[psync::seq]\n    for key in keys {/' "$bak5" > "$ex5"
! cmp -s "$bak5" "$ex5"
reject remaining-early-return-mutant loop_exercise::all_thousand_prefixes_finish_before_the_first_return cargo test --no-default-features --test graph loop_exercise::all_thousand_prefixes_finish_before_the_first_return -- --exact
cp "$bak5" "$ex5"
cmp "$bak3" "$ex3"
cmp "$bak5" "$ex5"
cargo test -p psync-graph --no-default-features --lib loop_exercise > "$out/remaining-restored-reports.log" 2>&1
cargo test --no-default-features --test graph loop_exercise::all_thousand_prefixes_finish_before_the_first_return -- --exact > "$out/remaining-restored-runtime.log" 2>&1
git diff --exit-code -- "$ex3" "$ex5"
scripts/check-book.sh > "$out/remaining-book.log" 2>&1
printf 'REMAINING_LOOP_EXERCISES_PASS\n'
