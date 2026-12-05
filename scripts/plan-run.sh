#!/usr/bin/env bash
# Plan = run (P5, the third point). Runs every crate psync-cert certifies with psync's `trace`
# feature: tests/graph.rs and tests/sync.rs, the graph_suite example, and the driver fixture's
# `plan_run` example. Each time a rewritten region runs all its statements, or a prefetched loop
# runs every item's turn, psync compares the run with the plan the macro embedded, and a run that
# differs panics.
#
# Then every region in verify/validated.tsv (its file and plan) must have run at least once and
# matched. A region the suites never ran to its end is not tested, and fails this script.
#
#   scripts/plan-run.sh            # CI's job `psync-check` runs it
#
# PSYNC_PLAN_RUN_DIR (default target/plan-run) holds the builds and the log.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=${PSYNC_PLAN_RUN_DIR:-$root/target/plan-run}
rm -rf "$work"
mkdir -p "$work"
log=$work/trace.log
export PSYNC_TRACE_LOG=$log

(cd "$root" && CARGO_TARGET_DIR=$work/psync cargo test --quiet --no-default-features \
    --features trace --test graph --test sync)
(cd "$root" && CARGO_TARGET_DIR=$work/psync cargo run --quiet --no-default-features \
    --features trace --example graph_suite -- --brief >/dev/null)
fixture=$root/psync-check/tests/fixtures/hidden
(cd "$fixture" && CARGO_TARGET_DIR=$work/fixture cargo run --quiet -p app --features trace \
    --example plan_run -- "$work/fixture-run" >/dev/null)

# The log's files are relative to the crate that compiled them; make the fixture's relative to the
# repository, as in verify/validated.tsv.
sed -i 's#\tapp/src/#\tpsync-check/tests/fixtures/hidden/app/src/#' "$log"
# A run that differs, or a statement that ran after its task moved to another thread (not
# comparable, so not a test), fails.
if grep -qE '^(differs|untraceable here)' "$log"; then
    grep -E '^(differs|untraceable here)' "$log" >&2
    exit 1
fi
# (file, function, plan), as verify/validated.tsv has them.
same=$(awk -F'\t' '$1 == "same" { n = split($2, at, ":"); print at[1] "\t" at[n] "\t" $3 }' "$log" |
    LC_ALL=C sort -u)
# A prefetched loop's record (`loop prefix ..`) is wanted once a loop of that function is
# certified: `trace` compares each run of a loop to its end with its plan (each item's prefix in
# order in its own job, each item's turn in order, its rest after its whole prefix). A loop the
# suites never run to its end fails the gate once certified. Every region's record is wanted.
certified_loops=$(awk -F'\t' '$3 ~ /^loop at/ && $5 ~ /^certified/ { print $1 "\t" $2 }' \
    "$root/verify/certified.tsv" | LC_ALL=C sort -u)
wanted=$(awk -F'\t' -v loops="$certified_loops" '
    BEGIN { n = split(loops, l, "\n"); for (i = 1; i <= n; i++) if (l[i] != "") c[l[i]] = 1 }
    $3 !~ /^loop / || ($1 "\t" $2) in c { print $1 "\t" $2 "\t" $3 }' \
    "$root/verify/validated.tsv" | LC_ALL=C sort -u)
missing=$(LC_ALL=C comm -13 <(echo "$same") <(echo "$wanted"))
if [ -n "$missing" ]; then
    echo "plan-run: certified regions the suites never ran to their end:" >&2
    echo "$missing" >&2
    exit 1
fi
echo "plan-run: $(grep -c '^same' "$log") run(s) equal their plan, covering all" \
    "$(echo "$wanted" | wc -l) certified (file, function, plan) regions and loops;" \
    "$(grep -c '^ended early' "$log" || true) ended early, not compared" >&2
