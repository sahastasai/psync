#!/usr/bin/env bash
# The Lean gate CI runs, in one command that also works without elan's shims on PATH (trs jobs):
# build with the toolchain pinned in verify/lean-toolchain, keep the log, then check-axioms.sh on it.
# Usage: scripts/lean-gate.sh [LOG] [TARGET...]   (default: verify/build.log, PsyncVerify GeneratedCerts)
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
log=$(realpath -m "${1:-$root/verify/build.log}"); shift $(( $# > 0 ))
targets=("${@:-PsyncVerify}"); [ $# -gt 0 ] || targets+=(GeneratedCerts)
tc=$(<"$root/verify/lean-toolchain")
bin=${LEAN_BIN:-$HOME/.elan/toolchains/$(sed 's|/|--|; s|:|---|' <<<"$tc")/bin}
[ -x "$bin/lake" ] || { echo "lean-gate: FAIL, no lake for $tc at $bin (set LEAN_BIN)"; exit 2; }
(cd "$root/verify" && PATH="$bin:$PATH" lake build "${targets[@]}") 2>&1 | tee "$log"
"$root/scripts/check-axioms.sh" "$log"
