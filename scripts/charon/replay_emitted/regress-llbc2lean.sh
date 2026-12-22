#!/usr/bin/env bash
# Regression for the 9f73a25 llbc2lean patch (linked names, enum-match refusal).
# Re-extracts the committed crates with Charon 0.1.341, translates them with the patched and the
# pre-patch (b2f4067) translator, and compares with the committed verify/Charon*.lean.
# Usage: regress-llbc2lean.sh WORKDIR   (WORKDIR must not exist; receipts go to docs/evidence)
set -euo pipefail
cd "$(dirname "$0")/../../.."
root="$PWD"
work=${1:?WORKDIR}
test ! -e "$work" || { echo "exists: $work"; exit 1; }
out="$root/docs/evidence/1737/regress-20261218"
mkdir -p "$work" "$out"
toolchain=/nix/store/0vgyh2na3dczlpbqfv26r1cw98nma5l5-rust-default-1.102.0-nightly-2026-11-25
charon=/nix/store/r1jfikf1pagsskzi1r21xnw4qvk4hlbi-charon-0.1.341/bin/charon
py=/nix/store/xqnbm0vgqcq9b1b54c80qj9s0qhbwa08-python3-3.13.15/bin/python3.13
export CHARON_TOOLCHAIN_IS_IN_PATH=1
export PATH="$toolchain/bin:$PATH"
export LD_LIBRARY_PATH="$toolchain/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export CARGO_TARGET_DIR="$work/target"
git show b2f4067:scripts/charon/llbc2lean.py > "$work/llbc2lean-old.py"
: > "$out/summary.txt"
# crate entry committed-lean
for row in "drain callers CharonDrain" "replay replay CharonReplay" "replay_ow replay CharonReplayOw"; do
    set -- $row
    crate=$1 entry=$2 lean=$3
    cp -r "scripts/charon/$crate" "$work/$crate"
    (cd "$work/$crate" && "$charon" cargo --preset=aeneas --sysroot default) > "$out/$crate-charon.log" 2>&1
    sha256sum "$work/$crate/$crate.llbc" | sed "s|$work/||" > "$out/$crate-llbc.sha256"
    for v in new old; do
        script="$root/scripts/charon/llbc2lean.py"
        [ "$v" = old ] && script="$work/llbc2lean-old.py"
        set +e
        (cd "$work/$crate" && "$py" -I "$script" "$crate.llbc" "$entry") > "$work/$crate-$v.lean" 2> "$out/$crate-$v.stderr"
        rc=$?
        diff -u "verify/$lean.lean" "$work/$crate-$v.lean" > "$out/$crate-$v.diff"
        drc=$?
        set -e
        echo "$crate $v translate_rc=$rc diff_rc=$drc" | tee -a "$out/summary.txt"
    done
done
# Negation control: the comparison must notice a different committed file.
set +e
diff -q verify/CharonReplay.lean "$work/drain-new.lean" > /dev/null
ctl=$?
set -e
echo "control drain-new-vs-CharonReplay diff_rc=$ctl" | tee -a "$out/summary.txt"
[ "$ctl" -eq 1 ] || { echo CONTROL_FAILED; exit 1; }
# Gate: patched translator reproduces every committed file; the pre-patch one cannot read 0.1.341.
[ "$(rg -c 'new translate_rc=0 diff_rc=0' "$out/summary.txt")" = 3 ] || { echo NEW_DIFFERS; exit 1; }
[ "$(rg -c 'old translate_rc=1' "$out/summary.txt")" = 3 ] || { echo OLD_NOT_REFUSED; exit 1; }
echo REGRESS1737_PASS
