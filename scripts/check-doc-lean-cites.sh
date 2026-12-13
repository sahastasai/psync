#!/usr/bin/env bash
# Every "`name ...` (File.lean:N)" cite in the given Markdown files points at a
# line N of verify/File.lean that declares `name` (def/theorem/lemma/structure/...),
# and every backticked `File.lean` / `verify/File.lean` names an existing file.
# Usage: scripts/check-doc-lean-cites.sh [DOC.md ...]   (default: docs/**/*.md)
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
files=("$@"); [ $# -gt 0 ] || mapfile -t files < <(command grep -rl --include='*.md' . "$root/docs")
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
m=0
while IFS=: read -r doc file; do
  m=$((m + 1)); file=${file//\`/}
  [ -f "$root/verify/${file#verify/}" ] || { echo "missing file: $doc: $file" >&2; bad=1; }
done < <(command grep -oHE '`(verify/)?[A-Za-z0-9_/]+\.lean`' "${files[@]}" || true)
[ "$bad" = 0 ] && echo "OK: $n Lean cites resolve, $m Lean file names exist"
exit "$bad"
