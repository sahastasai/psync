#!/usr/bin/env bash
# #1737 gate: block matches the emitter's expansion, contract tests pass, the exit-dropping mutant fails.
set -u
cd "$(dirname "$0")" || exit 1
T=$(mktemp -d) || exit 1
python3 -I extract.py --check || { echo GATE_FAIL drift; exit 1; }
rustc --edition 2024 --test src/lib.rs -o "$T/real" || { echo GATE_FAIL build; exit 1; }
"$T/real" > "$T/real.out" 2>&1; rc=$?; cat "$T/real.out"
[ "$rc" -eq 0 ] || { echo GATE_FAIL real rc=$rc; exit 1; }
case "$(cat "$T/real.out")" in *"test result: ok. 2 passed; 0 failed"*) ;; *) echo GATE_FAIL count; exit 1;; esac
rustc --edition 2024 --test --cfg mutant src/lib.rs -o "$T/mutant" || { echo GATE_FAIL mutant build; exit 1; }
"$T/mutant" > "$T/mutant.out" 2>&1; mrc=$?; command grep -E '^test |panicked' "$T/mutant.out"
[ "$mrc" -ne 0 ] || { echo GATE_FAIL mutant survived; exit 1; }
case "$(cat "$T/mutant.out")" in *"0 passed; 2 failed"*) ;; *) echo GATE_FAIL mutant count; exit 1;; esac
echo GATE1737_PASS real=0 mutant=$mrc
