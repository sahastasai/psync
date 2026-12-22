#!/usr/bin/env bash
# Fails if a Lean build log shows a failed build, a `sorry` or an axiom beyond Lean's three standard ones.
# `#print axioms` only prints; this turns its output into a gate.
# Usage: set -o pipefail; lake build ... 2>&1 | tee build.log && scripts/check-axioms.sh build.log
set -euo pipefail
log=${1:?usage: check-axioms.sh BUILD_LOG}
[ -f "$log" ] && [ -r "$log" ] || { echo "check-axioms: FAIL, unreadable log: $log"; exit 1; }
# A failed build can still print complete reports for the modules that built;
# without pipefail upstream, only the log shows the failure (Lake 4.22 markers).
fail=$(command grep -m1 -nE '^(error:|✖ )|^Some required builds logged failures' "$log" || true)
[ -z "$fail" ] || { echo "check-axioms: FAIL, build failed: $fail"; exit 1; }
# Count only reports whose entire dependency list we can inspect. A wrapped or
# truncated list must not count as checked merely because its header was seen.
reports=$(command grep -c 'depends on axioms:' "$log" || true)
complete=$(command grep -c 'depends on axioms: \[[^]]*\]' "$log" || true)
[ "$reports" = "$complete" ] || { echo "check-axioms: FAIL, incomplete or wrapped axiom report"; exit 1; }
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
