#!/usr/bin/env bash
# #1796 r2: non-vacuity controls for the r1 ladder's Prusti passes, and one invariant probe.
# A `*_false` fixture adds `#[ensures(false)]` (or `body_invariant!(false)`) to a fixture that
# r1 accepted: it must fail with a Prusti verification error, else r1's pass is vacuous.
set -uo pipefail
cd "$(dirname "$0")/../../.."
tag=${1:?run tag}
r1="$PWD/docs/evidence/1796/r1/fixtures"
ev="$PWD/docs/evidence/1796/$tag"
test ! -e "$ev" || { echo "evidence dir exists: $ev"; exit 2; }
mkdir -p "$ev/fixtures"
s=$(mktemp -d "${SCRATCH_ROOT:-/tmp}/vec1796c-XXXX")

variant() { # new base sed-expr (applied to src/lib.rs; must change it)
  cp -r "$r1/$2" "$s/$1"
  sed -i "s/name = \"f1796_$2\"/name = \"f1796_$1\"/" "$s/$1/Cargo.toml"
  sed -i "$3" "$s/$1/src/lib.rs"
  cmp -s "$r1/$2/src/lib.rs" "$s/$1/src/lib.rs" && { echo "$1: edit did not apply"; exit 3; }
  cp -r "$s/$1" "$ev/fixtures/$1"
}
variant for_owned_false for_owned 's/^pub fn f/#[ensures(false)]\npub fn f/'
variant while_owned_false while_owned 's/^pub fn f/#[ensures(false)]\npub fn f/'
variant while_owned_inv_false while_owned 's/while i < n { /while i < n { body_invariant!(false); /'
variant for_borrowed_untouched_false for_borrowed_untouched 's/^pub fn f/#[ensures(false)]\npub fn f/'
variant full_owned_false full_owned 's/^pub fn replay_state/#[ensures(false)]\npub fn replay_state/'
# Does an explicit loop invariant change the borrowed diagnostic? (true: nothing to establish)
variant while_borrowed_u32_inv while_borrowed_u32 's/while i < n { /while i < n { body_invariant!(true); /'
names="for_owned_false while_owned_false while_owned_inv_false for_borrowed_untouched_false full_owned_false while_borrowed_u32_inv"
for n in $names; do sha256sum "$ev/fixtures/$n/src/"*.rs; done | sed "s#$ev/##" > "$ev/fixtures.sha256"
rc_all=0
for n in $names; do
  CARGO_TARGET_DIR="$s/native-$n" cargo build --offline --manifest-path "$s/$n/Cargo.toml" > "$ev/$n.native.log" 2>&1
  nrc=$?
  CARGO_TARGET_DIR="$s/prusti-$n" PRUSTI_CHECK_OVERFLOWS=true \
    /mnt/ssrhdd/tools/prusti/bin/cargo-prusti --offline --manifest-path "$s/$n/Cargo.toml" > "$ev/$n.prusti.log" 2>&1
  prc=$?
  checked=$(command grep -c "Checking f1796_$n\|Checking rest_isolation1790" "$ev/$n.prusti.log")
  verr=$(command grep -c 'Prusti: verification error' "$ev/$n.prusti.log")
  ids=$(command grep -o 'full_id: "[^"]*"' "$ev/$n.prusti.log" | sort -u | tr '\n' ' ')
  kinds=$(command grep -o '\[Prusti: [a-z ]*\]' "$ev/$n.prusti.log" | sort | uniq -c | tr -s ' ' | tr '\n' ';')
  printf '%s\tnative=%s\tprusti=%s\tchecked=%s\tverification_errors=%s\tkinds=%s\tids=%s\n' "$n" "$nrc" "$prc" "$checked" "$verr" "$kinds" "$ids" | tee -a "$ev/summary.tsv"
  [ "$nrc" = 0 ] && [ "$checked" -ge 1 ] || rc_all=1
  case $n in *_false) [ "$prc" != 0 ] && [ "$verr" -ge 1 ] || rc_all=1 ;; esac
done
echo "VEC1796_CONTROLS tag=$tag controls_killed_and_harness_ok=$((1-rc_all))"
exit $rc_all
