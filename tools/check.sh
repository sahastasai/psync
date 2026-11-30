#!/usr/bin/env bash
# The one family check: build each project's FamilyCheck target and summarise.
#
#   tools/check.sh [--json FILE] DIR [DIR ...]
#
# Each DIR is a Lake project with a `FamilyCheck` lib whose module runs `#family_check`.
# Prints, per project, the lane lines and its TCB line, then one summary:
#   TCB: ofReduceBool (D135): <modules>     (union over all projects)
# With --json FILE, also writes a machine-readable summary of this run (tools/summary.py):
# per project its head commit and lanes (axioms, object:, CONDITIONAL premises), the TCB
# line and the run time. Present-tense facts only.
# Exit 0 only if every project's check is green (no sorry, lanes on standard axioms,
# discharges adding only Lean.ofReduceBool, every expected lane present).
set -u
json=""
if [ "${1:-}" = "--json" ]; then json=$2; shift 2; fi
[ $# -ge 1 ] || { echo "usage: $0 [--json FILE] DIR [DIR ...]" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
t0=$(date +%s)
rc=0
tcb=""
specs=()
i=0
for d in "$@"; do
  i=$((i + 1))
  out=$(cd "$d" && lake build FamilyCheck 2>&1)
  r=$?
  printf '%s\n' "$out" > "$logs/$i.txt"
  specs+=("$(cd "$d" && pwd)=$logs/$i.txt=$r")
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
if [ -n "$json" ]; then
  python3 -I "$here/summary.py" "$json" "$t0" "$(date +%s)" "${specs[@]}" && echo "json: $json"
fi
exit $rc
