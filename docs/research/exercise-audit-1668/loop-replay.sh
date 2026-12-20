#!/usr/bin/env bash
# Run through trs with 6G RAM and 2 CPUs. Mutants and the old page are local and always restored.
set -euo pipefail
cd "$(dirname "$0")/../../.."
evidence=docs/research/exercise-audit-1668
names=psync-graph/src/effects/names.rs
page=book/src/contributing/tests.md
test=tests::a_second_lookup_is_prefetched_only_when_declared_a_read
names_bak=$(mktemp) page_bak=$(mktemp)
cp "$names" "$names_bak"; cp "$page" "$page_bak"
trap 'cp "$names_bak" "$names"; cp "$page_bak" "$page"; rm -f "$names_bak" "$page_bak"' EXIT

cargo test -p psync-graph --no-default-features --lib > "$evidence/loop-nofeat.log" 2>&1
cargo test -p psync-graph --features cli --lib > "$evidence/loop-cli.log" 2>&1

reject() {
  local name=$1 status=0
  cargo test -p psync-graph --no-default-features --lib "$test" -- --exact \
    > "$evidence/$name.log" 2>&1 || status=$?
  test "$status" = 101
  rg -q "$test \.\.\. FAILED" "$evidence/$name.log"
  if rg -q 'error\[E[0-9]+\]' "$evidence/$name.log"; then return 1; fi
  echo "REJECTED $name exit=$status"
}

sed 's/^    "head",$/    "head",\n    "tags",/' "$names_bak" > "$names"
if cmp -s "$names_bak" "$names"; then echo "mutant did not apply" >&2; exit 1; fi
reject tags-global-read-verb

sed 's/} else if user(&self.reads) {/} else if false \&\& user(\&self.reads) {/' "$names_bak" > "$names"
if cmp -s "$names_bak" "$names"; then echo "mutant did not apply" >&2; exit 1; fi
reject declared-reads-ignored

cp "$names_bak" "$names"
cmp "$names_bak" "$names"
cargo test -p psync-graph --no-default-features --lib "$test" -- --exact \
  > "$evidence/loop-restored.log" 2>&1

# The gate must reject the page as committed at f79aeef (include inside a list item).
git show f79aeef147acb48039b3d84b7fe83ae96cc82c4d:"$page" > "$page"
status=0
scripts/check-book.sh > "$evidence/book-old-layout.log" 2>&1 || status=$?
test "$status" != 0
rg -q 'unclosed HTML tag' "$evidence/book-old-layout.log"
echo "REJECTED old-layout exit=$status"
cp "$page_bak" "$page"
cmp "$page_bak" "$page"

scripts/check-book.sh > "$evidence/loop-book.log" 2>&1
printf 'LOOP_EXERCISE_REPLAY_PASS\n'
