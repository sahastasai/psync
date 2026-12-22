#!/usr/bin/env bash
# #1796: minimise #1790 r2's Prusti `invariant.not.established:insufficient.permission`.
# Every fixture is its own crate with its own native and Prusti target dirs. `full` is r2's
# source copied byte for byte; `full_owned` changes only the carried state to an owned Vec.
set -uo pipefail
cd "$(dirname "$0")/../../.."
tag=${1:?run tag}
r2="$PWD/docs/evidence/1790/r2/source"
ev="$PWD/docs/evidence/1796/$tag"
test ! -e "$ev" || { echo "evidence dir exists: $ev"; exit 2; }
mkdir -p "$ev"
s=$(mktemp -d "${SCRATCH_ROOT:-/tmp}/vec1796-XXXX")
prusti_dep='prusti-contracts = { path = "/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts" }'

crate() { # name, lib.rs on stdin
  mkdir -p "$s/$1/src"
  printf '[package]\nname = "f1796_%s"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\n%s\n[workspace]\n' "$1" "$prusti_dep" > "$s/$1/Cargo.toml"
  { printf '#![no_std]\n#![allow(unused)]\nuse prusti_contracts::*;\nextern crate alloc;\nuse alloc::vec::Vec;\n'; cat; } > "$s/$1/src/lib.rs"
}

# Exact reproduction and the owned-state variant of the unchanged included block.
cp -r "$r2" "$s/full"
rm -f "$s/full/Cargo.lock"
cmp "$r2/src/lib.rs" "$s/full/src/lib.rs" && cmp "$r2/src/replay_block.rs" "$s/full/src/replay_block.rs" || exit 3
cp -r "$s/full" "$s/full_noensures"
sed -i '/^#\[ensures(out.len() >= old(out.len()))\]$/d' "$s/full_noensures/src/lib.rs"
cp -r "$s/full" "$s/full_owned"
sed -i -e '/^#\[ensures(out.len() >= old(out.len()))\]$/d' \
  -e 's/^pub fn replay_state(__psync_items: Vec<Item>, out: &mut Vec<u32>) -> Result<(), u32> {$/pub fn replay_state(__psync_items: Vec<Item>, mut out: Vec<u32>) -> Result<(), u32> {/' \
  -e '/^#\[cfg(test)\] mod tests {$/,$d' "$s/full_owned/src/lib.rs"
for f in full_noensures full_owned; do
  cmp -s "$s/full/src/lib.rs" "$s/$f/src/lib.rs" && { echo "$f unchanged"; exit 3; }
  cmp "$s/full/src/replay_block.rs" "$s/$f/src/replay_block.rs" || exit 3
done
command grep -q 'mut out: Vec<u32>) -> Result' "$s/full_owned/src/lib.rs" || exit 3

# Minimal ladder: iterator vs counter loop, borrowed vs owned state, Vec vs u32, touched vs untouched.
crate for_borrowed <<'EOF'
pub fn f(items: Vec<u32>, out: &mut Vec<u32>) { for x in items { out.push(x); } }
EOF
crate for_owned <<'EOF'
pub fn f(items: Vec<u32>, mut out: Vec<u32>) -> Vec<u32> { for x in items { out.push(x); } out }
EOF
crate for_borrowed_untouched <<'EOF'
pub fn f(items: Vec<u32>, out: &mut Vec<u32>) { for _x in items {} out.push(0); }
EOF
crate for_borrowed_u32 <<'EOF'
pub fn f(items: Vec<u32>, acc: &mut u32) { for x in items { *acc = x; } }
EOF
crate for_none <<'EOF'
pub fn f(items: Vec<u32>) { for _x in items {} }
EOF
crate while_borrowed <<'EOF'
pub fn f(n: usize, out: &mut Vec<u32>) { let mut i = 0; while i < n { out.push(1); i += 1; } }
EOF
crate while_borrowed_untouched <<'EOF'
pub fn f(n: usize, out: &mut Vec<u32>) { let mut i = 0; while i < n { i += 1; } out.push(0); }
EOF
crate while_owned <<'EOF'
pub fn f(n: usize, mut out: Vec<u32>) -> Vec<u32> { let mut i = 0; while i < n { out.push(1); i += 1; } out }
EOF
crate while_borrowed_u32 <<'EOF'
pub fn f(n: usize, acc: &mut u32) { let mut i = 0; while i < n { *acc = 1; i += 1; } }
EOF

names="full full_noensures full_owned for_borrowed for_owned for_borrowed_untouched for_borrowed_u32 for_none while_borrowed while_borrowed_untouched while_owned while_borrowed_u32"
sha256sum $(for n in $names; do echo "$s/$n/src/"*.rs; done) | sed "s#$s/##" > "$ev/fixtures.sha256"
mkdir -p "$ev/fixtures"
for n in $names; do cp -r "$s/$n" "$ev/fixtures/$n"; done
rc_all=0
for n in $names; do
  # Native: every fixture compiles; `full` also runs r2's three status+state tests.
  if [ "$n" = full ]; then cmd=test; else cmd=build; fi
  CARGO_TARGET_DIR="$s/native-$n" cargo $cmd --offline --manifest-path "$s/$n/Cargo.toml" > "$ev/$n.native.log" 2>&1
  nrc=$?
  CARGO_TARGET_DIR="$s/prusti-$n" PRUSTI_CHECK_OVERFLOWS=true \
    /mnt/ssrhdd/tools/prusti/bin/cargo-prusti --offline --manifest-path "$s/$n/Cargo.toml" > "$ev/$n.prusti.log" 2>&1
  prc=$?
  checked=$(command grep -c "Checking f1796_$n\|Checking rest_isolation1790" "$ev/$n.prusti.log")
  ids=$(command grep -o 'full_id: "[^"]*"' "$ev/$n.prusti.log" | sort -u | tr '\n' ' ')
  kinds=$(command grep -o '\[Prusti: [a-z ]*\]' "$ev/$n.prusti.log" | sort | uniq -c | tr -s ' ' | tr '\n' ';')
  printf '%s\tnative=%s\tprusti=%s\tchecked=%s\tkinds=%s\tids=%s\n' "$n" "$nrc" "$prc" "$checked" "$kinds" "$ids" | tee -a "$ev/summary.tsv"
  [ "$nrc" = 0 ] && [ "$checked" -ge 1 ] || rc_all=1
done
command grep -q 'test result: ok. 3 passed' "$ev/full.native.log" || rc_all=1
echo "VEC1796_LADDER tag=$tag harness_ok=$((1-rc_all))"
exit $rc_all
