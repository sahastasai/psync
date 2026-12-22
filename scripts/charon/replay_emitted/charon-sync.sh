#!/usr/bin/env bash
# Extraction evidence only. No Lean value/refinement theorem is produced by this probe.
set -euo pipefail
cd "$(dirname "$0")/../../.."
root="$PWD"
evidence="$root/docs/evidence/1737/state-20261217"
toolchain=/nix/store/0vgyh2na3dczlpbqfv26r1cw98nma5l5-rust-default-1.102.0-nightly-2026-11-25
charon=/nix/store/r1jfikf1pagsskzi1r21xnw4qvk4hlbi-charon-0.1.341/bin/charon
export CHARON_TOOLCHAIN_IS_IN_PATH=1
export PATH="$toolchain/bin:$PATH"
export LD_LIBRARY_PATH="$toolchain/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export CARGO_TARGET_DIR="$root/target/charon-sync1737"
cd "$evidence/sync-source"
"$charon" cargo --preset=aeneas --sysroot default > "$evidence/charon-sync.log" 2>&1
sha256sum replay_sync1737.llbc src/*.rs Cargo.toml > "$evidence/charon-sync.sha256"
set +e
python3 -I "$root/scripts/charon/llbc2lean.py" replay_sync1737.llbc replay_state > "$evidence/llbc2lean-sync.stdout" 2> "$evidence/llbc2lean-sync.stderr"
rc=$?
set -e
printf 'LLBC2LEAN_SYNC_RC=%s\n' "$rc" | tee "$evidence/llbc2lean-sync-status.txt"
[ "$rc" -eq 1 ] && rg -q 'KeyError: 0' "$evidence/llbc2lean-sync.stderr"
echo CHARON_SYNC1737_EXTRACTED_TRANSLATOR_UNSUPPORTED
