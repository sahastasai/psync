#!/usr/bin/env bash
# Build the package, then check the fixtures: Clean must pass; Sorry, Native and Missing must fail.
set -u
cd "$(dirname "$0")/.."
lake build 2>&1 | tail -3 || exit 1
lake build FamilyTest 2>&1 | tail -1
rc=0
expect() { # expect <pass|fail> <file>
  out=$(lake env lean "tests/$2.lean" 2>&1); got=$?
  flagged=$(printf "%s\n" "$out" | command grep -cE "BAD:|BAD discharge|MISSING expected")
  if { [ "$1" = pass ] && [ $got -eq 0 ] && [ $flagged -eq 0 ]; } || { [ "$1" = fail ] && [ $got -ne 0 ] && [ $flagged -gt 0 ]; }; then echo "ok   $2 ($1)"; else echo "FAIL $2 (expected $1, rc=$got)"; rc=1; fi
  printf "%s\n" "$out" | sed -n "1,12p" | sed "s/^/       /"
}
expect pass Clean; expect pass Timing; expect pass ModDoc; expect pass Tcb; expect fail TcbSorry; expect fail Sorry; expect fail Native; expect fail Missing
exit $rc
