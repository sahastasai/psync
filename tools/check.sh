#!/usr/bin/env bash
# The one family check: build each project's FamilyCheck target and summarise.
#
#   tools/check.sh DIR [DIR ...]
#
# Each DIR is a Lake project with a `FamilyCheck` lib whose module runs `#family_check`.
# Prints, per project, the lane lines and its TCB line, then one summary:
#   TCB: ofReduceBool (D135): <modules>     (union over all projects)
# Exit 0 only if every project's check is green (no sorry, lanes on standard axioms,
# discharges adding only Lean.ofReduceBool, every expected lane present).
set -u
[ $# -ge 1 ] || { echo "usage: $0 DIR [DIR ...]" >&2; exit 2; }
rc=0
tcb=""
for d in "$@"; do
  out=$(cd "$d" && lake build FamilyCheck 2>&1)
  r=$?
  echo "== $d (lake rc=$r)"
  printf '%s\n' "$out" | grep -E "family check:|^ +[A-Za-z_.]+ \(|object:|BAD|MISSING|^TCB:|^error:" | sed 's/^/  /'
  line=$(printf '%s\n' "$out" | grep -E "^TCB:" | tail -1)
  [ -n "$line" ] || { echo "  NO family check output"; rc=1; }
  [ $r -eq 0 ] || rc=1
  case "$line" in
    "TCB: ofReduceBool (D135): "*) tcb="$tcb ${line#TCB: ofReduceBool (D135): }";;
  esac
done
mods=$(printf '%s\n' $tcb | tr -d '[],' | grep -v '^$' | sort -u | paste -sd, -)
if [ -n "$mods" ]; then echo "TCB: ofReduceBool (D135): $mods"; else echo "TCB: none"; fi
[ $rc -eq 0 ] && echo "family: GREEN" || echo "family: RED"
exit $rc
