#!/usr/bin/env bash
# Prusti controls for the emitted decoder: positive passes, negation probe and a body mutant fail.
set -euo pipefail
cd "$(dirname "$0")/../../.."
tag=${1:?run tag}
evidence="$PWD/docs/evidence/1737/decoder-20261218"
scratch=$(mktemp -d "${SCRATCH_ROOT:-/tmp}/decoder1737-XXXX")
rustc --edition 2021 scripts/charon/replay_emitted/decoder_contract.rs -o "$scratch/materialize"
"$scratch/materialize" "$PWD/scripts/charon/replay_emitted" "$scratch/good"
cmp "$scratch/good/src/lib.rs" "$evidence/source/src/lib.rs"
cp -r "$scratch/good" "$scratch/mutant"
good='Err(e) => (Some(rt::ResultResidual(e)), None),'
[ "$(command grep -cF "$good" "$scratch/mutant/src/lib.rs")" = 1 ]
sed -i "s/Err(e) => (Some(rt::ResultResidual(e)), None),/Err(e) => (None, Some((e,))),/" "$scratch/mutant/src/lib.rs"
cmp -s "$scratch/good/src/lib.rs" "$scratch/mutant/src/lib.rs" && exit 3
# A target dir per control: a shared one let r3's mutant reuse the positive fingerprint unchecked.
prusti() { # name manifest [features]
  set +e
  CARGO_TARGET_DIR="$scratch/target-$1" PRUSTI_CHECK_OVERFLOWS=true \
    /mnt/ssrhdd/tools/prusti/bin/cargo-prusti --manifest-path "$2/Cargo.toml" ${3:+--features "$3"} \
    > "$evidence/$1-$tag.log" 2>&1
  echo $? > "$evidence/$1-$tag.exit"
  set -e
}
prusti positive "$scratch/good"
prusti negative "$scratch/good" vacuity
prusti mutant "$scratch/mutant"
verr='Prusti: verification error'
ok=1
[ "$(cat "$evidence/positive-$tag.exit")" = 0 ] || ok=0
for c in positive negative mutant; do # each control must have actually run Prusti on its crate
  command grep -qF "Checking decoder_contract1737" "$evidence/$c-$tag.log" || ok=0
done
for c in negative mutant; do
  [ "$(cat "$evidence/$c-$tag.exit")" != 0 ] && command grep -qF "$verr" "$evidence/$c-$tag.log" || ok=0
done
command grep -F -A3 "$verr" "$evidence/mutant-$tag.log" | head -8 || true
echo "DECODER1737_CONTROLS tag=$tag positive=$(cat "$evidence/positive-$tag.exit") negative=$(cat "$evidence/negative-$tag.exit") mutant=$(cat "$evidence/mutant-$tag.exit") ok=$ok"
[ "$ok" = 1 ]
