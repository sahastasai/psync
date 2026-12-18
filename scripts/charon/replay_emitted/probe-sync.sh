#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
evidence="$PWD/docs/evidence/1737/state-20261217"
scratch=$(mktemp -d)
rustc --edition 2024 scripts/charon/replay_emitted/sync_probe.rs -o "$scratch/materialize"
"$scratch/materialize" "$PWD/scripts/charon/replay_emitted" "$scratch/sync"
mkdir -p "$evidence/sync-source/src"
cp "$scratch/sync/Cargo.toml" "$evidence/sync-source/"
cp "$scratch/sync/src/"*.rs "$evidence/sync-source/src/"
set +e
PRUSTI_CHECK_OVERFLOWS=true /mnt/ssrhdd/tools/prusti/bin/cargo-prusti --manifest-path "$scratch/sync/Cargo.toml" > "$evidence/prusti-sync.log" 2>&1
rc=$?
set -e
printf 'PRUSTI_SYNC_RC=%s\n' "$rc" | tee "$evidence/prusti-sync-status.txt"
# This is an evidence probe; propagate failure. It is never a passing semantic gate.
exit "$rc"
