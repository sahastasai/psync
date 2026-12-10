#!/usr/bin/env bash
# Fails if a Lean build log shows a `sorry` or an axiom beyond Lean's three standard ones.
# `#print axioms` only prints; this turns its output into a gate.
# Usage: lake build ... 2>&1 | tee build.log; scripts/check-axioms.sh build.log
set -euo pipefail
log=${1:?usage: check-axioms.sh BUILD_LOG}
std='^(propext|Classical\.choice|Quot\.sound)$'
bad=$(
  { command grep -n "declaration uses 'sorry'" "$log" || true
    command grep -o "depends on axioms: \[[^]]*\]" "$log" | sed 's/.*\[//; s/\]$//' | tr ',' '\n' \
      | sed 's/^ *//; s/ *$//' | command grep -Ev "$std" | sort -u | sed 's/^/axiom: /' || true; }
)
n=$(command grep -c "depends on axioms\|does not depend on any axioms" "$log" || true)
if [ -n "$bad" ]; then echo "check-axioms: FAIL"; echo "$bad"; exit 1; fi
[ "$n" -gt 0 ] || { echo "check-axioms: FAIL, no '#print axioms' output in $log (cached build?)"; exit 1; }
echo "check-axioms: OK, $n '#print axioms' results use only propext/Classical.choice/Quot.sound"
