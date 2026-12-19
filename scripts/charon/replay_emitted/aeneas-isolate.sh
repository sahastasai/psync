#!/usr/bin/env bash
# Diagnostic only (#1737): which construct of the unchanged emitted replay stops Aeneas b89ab1e
# (paired with Charon 0.1.341)? Variants are scratch edits of the block; the committed source is unchanged.
# V0 must reproduce the error (control). No variant is a semantics-preserving claim.
# Usage: bash aeneas-isolate.sh OUT_DIR   (OUT_DIR on SSD, must not exist)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
out="${1:?OUT_DIR}"
test ! -e "$out" || { echo "exists: $out"; exit 1; }
mkdir -p "$out"
toolchain=/nix/store/0vgyh2na3dczlpbqfv26r1cw98nma5l5-rust-default-1.102.0-nightly-2026-11-25
charon=/nix/store/r1jfikf1pagsskzi1r21xnw4qvk4hlbi-charon-0.1.341/bin/charon
aeneas=/nix/store/07yfy51npvzqflyvjghvw2ja8l56xmzb-ocaml5.5.1-aeneas-0.1.0/bin/aeneas
export CHARON_TOOLCHAIN_IS_IN_PATH=1
export PATH="$toolchain/bin:$PATH"
export LD_LIBRARY_PATH="$toolchain/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
src="$root/docs/evidence/1737/state-20261217/sync-source"
cmp "$src/src/replay_block.rs" "$here/src/replay_block.rs"
"$charon" version > "$out/versions.txt"; "$aeneas" -version >> "$out/versions.txt"

ERRARM='        ::core::result::Result::Err(p) => rt::resume(p),'
MATCH='    let (__psync_e2_0_0, __psync_out) = match __psync_item {
        ::core::result::Result::Ok(v) => v,
        #[allow(unreachable_patterns)]
'"$ERRARM"'
    };'
EXIT='    if let ::core::option::Option::Some(r) = __psync_e2_0_0 {
        rt::exit_at::<2, 0>();
        rt::Rethrow::rethrow(r)?;
    }'
# name|old|new  (old must occur exactly once)
variants=(
  "V0_unchanged|||"
  "V1_inline_empty_match|$ERRARM|        ::core::result::Result::Err(p) => match p {},"
  "V2_irrefutable_ok|$MATCH|    let ::core::result::Result::Ok((__psync_e2_0_0, __psync_out)) = __psync_item;"
  "V3_no_exit_block|$EXIT|    let _ = __psync_e2_0_0;"
)
for v in "${variants[@]}"; do
  IFS='|' read -r -d '' name old new <<< "$v" || true
  new="${new%$'\n'}"
  d="$out/$name"; mkdir -p "$d"; cp -r "$src/." "$d/"
  python3 -I - "$d/src/replay_block.rs" "$old" "$new" <<'PY'
import sys
p, old, new = sys.argv[1:4]
s = open(p).read()
if old:
    assert s.count(old) == 1, ("old occurs", s.count(old))
    s = s.replace(old, new)
open(p, "w").write(s)
PY
  diff "$here/src/replay_block.rs" "$d/src/replay_block.rs" > "$d/block.diff" || true
  (cd "$d" && CARGO_TARGET_DIR="$d/target" "$charon" cargo --preset=aeneas --sysroot default > charon.log 2>&1) && crc=0 || crc=$?
  arc=skip; errs=0
  if [ "$crc" -eq 0 ]; then
    (cd "$d" && "$aeneas" -backend lean -dest lean replay_sync1737.llbc > aeneas.log 2>&1) && arc=0 || arc=$?
    errs=$(command grep -a -c 'Not allowed to expand enumerations' "$d/aeneas.log" || true)
    sorry=$(command grep -c sorry "$d/lean/ReplaySync1737.lean" 2>/dev/null || true)
  fi
  printf '%s charon_rc=%s aeneas_rc=%s expand_errors=%s sorry=%s\n' "$name" "$crc" "$arc" "$errs" "${sorry:-na}" | tee -a "$out/summary.txt"
  rm -rf "$d/target"
done
# Control: V0 must reproduce the original failure, or this diagnostic is vacuous.
command grep -q '^V0_unchanged charon_rc=0 aeneas_rc=1 expand_errors=[1-9]' "$out/summary.txt" || { echo AENEAS1737_CONTROL_FAILED; exit 1; }
echo AENEAS1737_ISOLATE_DONE
