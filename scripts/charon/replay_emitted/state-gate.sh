#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
cargo test --locked --no-default-features --features std --test loop_replay_source --test loop_correspondence --test loop_runtime_drift --test graph
bash scripts/charon/replay_emitted/gate.sh
cargo test --manifest-path scripts/charon/replay_emitted/Cargo.toml --test state --test never
scratch=$(mktemp -d)
rustc --edition 2024 scripts/charon/replay_emitted/mutants.rs -o "$scratch/mutants"
"$scratch/mutants" "$PWD/scripts/charon/replay_emitted" "$scratch/runs"
# Keep each compiling mutant and its exact assertion failure with the acceptance evidence.
for result in "$scratch"/runs/*; do
    receipt="docs/evidence/1737/state-20261217/mutant-runs/$(basename "$result")"
    mkdir -p "$receipt"
    cp "$result"/*.log "$receipt/"
done
rustfmt --edition 2024 --check tests/loop_replay_source.rs scripts/charon/replay_emitted/src/lib.rs scripts/charon/replay_emitted/tests/state.rs scripts/charon/replay_emitted/tests/never.rs
git diff --check
echo STATE1737_PASS
