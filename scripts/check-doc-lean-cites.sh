#!/usr/bin/env bash
# Every "`name ...` (File.lean:N)" cite in the given Markdown files points at a
# line N of verify/File.lean that declares `name` (def/theorem/lemma/structure/...).
# Usage: scripts/check-doc-lean-cites.sh [DOC.md ...]   (default: docs/**/*.md)
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
[ $# -gt 0 ] || set -- $(command grep -rlE '\([A-Za-z]+\.lean:[0-9]+\)' "$root/docs" || true)
[ $# -gt 0 ] || { echo "no cites found" >&2; exit 2; }
n=0 bad=0
while IFS=$'\t' read -r doc name file line; do
  n=$((n + 1))
  src=$root/verify/$file
  text=$([ -f "$src" ] && sed -n "${line}p" "$src" || true)
  [[ $text =~ (def|theorem|lemma|abbrev|structure|inductive|instance|class)[[:space:]]+([^[:space:]]+\.)?$name([[:space:]]|:|$) ]] \
    || { echo "stale cite: $doc: \`$name\` ($file:$line) -> ${text:-<no such line>}" >&2; bad=1; }
done < <(command grep -oHE '`[^` ]+[^`]*` \([A-Za-z]+\.lean:[0-9]+\)' "$@" \
           | sed -E 's/^([^:]+):`([^` ]+)[^`]*` \(([A-Za-z]+\.lean):([0-9]+)\)$/\1\t\2\t\3\t\4/')
[ "$n" -gt 0 ] || { echo "no cites found in $*" >&2; exit 2; }
[ "$bad" = 0 ] && echo "OK: $n Lean cites resolve"
exit "$bad"
