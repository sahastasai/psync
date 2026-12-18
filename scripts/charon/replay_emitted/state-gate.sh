#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
cargo test --locked --no-default-features --features std --test loop_replay_source --test loop_correspondence --test loop_runtime_drift --test graph
bash scripts/charon/replay_emitted/gate.sh
cargo test --manifest-path scripts/charon/replay_emitted/Cargo.toml --test state
rustfmt --edition 2024 --check tests/loop_replay_source.rs scripts/charon/replay_emitted/src/lib.rs scripts/charon/replay_emitted/tests/state.rs
git diff --check
echo STATE1737_PASS
