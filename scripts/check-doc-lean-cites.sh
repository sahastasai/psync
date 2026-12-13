#!/usr/bin/env bash
# Every "`name ...` (File.lean:N)" cite in the given Markdown files points at a
# line N of verify/File.lean that declares `name` (def/theorem/lemma/structure/...),
# every backticked `File.lean` / `verify/File.lean` names an existing file, and every
# other backticked identifier (3+ chars) on a line that names a .lean file is declared
# in verify/ (decl head or structure field; the last dotted component is matched).
# Usage: scripts/check-doc-lean-cites.sh [DOC.md ...]   (default: docs/**/*.md and book/src/**/*.md)
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
files=("$@"); [ $# -gt 0 ] || mapfile -t files < <(command grep -rl --include='*.md' . "$root/docs" "$root/book/src")
[ "${#files[@]}" -gt 0 ] || { echo "no cites found" >&2; exit 2; }
n=0 bad=0
while IFS=$'\t' read -r doc name file line; do
  n=$((n + 1))
  src=$root/verify/$file
  text=$([ -f "$src" ] && sed -n "${line}p" "$src" || true)
  [[ $text =~ (def|theorem|lemma|abbrev|structure|inductive|instance|class)[[:space:]]+([^[:space:]]+\.)?$name([[:space:]]|:|$) ]] \
    || { echo "stale cite: $doc: \`$name\` ($file:$line) -> ${text:-<no such line>}" >&2; bad=1; }
done < <(command grep -oHE '`[^` ]+[^`]*` \([A-Za-z]+\.lean:[0-9]+\)' "${files[@]}" \
           | sed -E 's/^([^:]+):`([^` ]+)[^`]*` \(([A-Za-z]+\.lean):([0-9]+)\)$/\1\t\2\t\3\t\4/')
[ "$n" -gt 0 ] || { echo "no cites found in $*" >&2; exit 2; }
m=0
while IFS=: read -r doc file; do
  m=$((m + 1)); file=${file//\`/}
  [ -f "$root/verify/${file#verify/}" ] || { echo "missing file: $doc: $file" >&2; bad=1; }
done < <(command grep -oHE '`(verify/)?[A-Za-z0-9_/]+\.lean`' "${files[@]}" || true)
decls=$(command grep -rhoE '^[[:space:]]*(private |protected |noncomputable |@\[[^]]*\] )*(def|theorem|lemma|abbrev|structure|inductive|instance|class|opaque|axiom)[[:space:]]+[^[:space:](:]+|^[[:space:]]+[A-Za-z_][A-Za-z0-9_'"'"']*[[:space:]]*:[^=]' \
           "$root/verify" --include='*.lean' | sed -E 's/[[:space:]]*:.*$//; s/.*[[:space:]]//; s/.*\.//' | sort -u)
# The undeclared-name heuristic covers docs/ and the Lean-facing book/src/internals/;
# other book chapters mix many Rust names, so they get only the cite and file checks.
prose=(); for f in "${files[@]}"; do [[ $f == */book/src/* && $f != */book/src/internals/* ]] || prose+=("$f"); done
k=0
while IFS=$'\t' read -r loc name; do
  [ "${#name}" -ge 3 ] || continue
  # Rust rewrite names in mixed prose, never an exemption for explicit cites.
  case "$name" in hoist_guard|invert_guard) continue ;; esac
  k=$((k + 1))
  command grep -qxF "${name##*.}" <<<"$decls" || { echo "undeclared name: $loc \`$name\`" >&2; bad=1; }
done < <([ "${#prose[@]}" -eq 0 ] || command grep -nHE '\.lean' "${prose[@]}" | command grep -oE '^[^:]+:[0-9]+:|`[A-Za-z_][A-Za-z0-9_.'"'"']*`' \
           | awk '/:$/ {loc = $0; next} {t = $0; gsub(/`/, "", t); if (t !~ /\.lean$/) print loc "\t" t}')
[ "$bad" = 0 ] && echo "OK: $n Lean cites resolve, $m Lean file names exist, $k Lean-context names declared"
exit "$bad"
