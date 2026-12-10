#!/usr/bin/env bash
# Deploy preflight: every /api/ link in the built book must resolve to a file
# under book/book/api. A plain `mdbook build` omits that directory, so run
# scripts/build-site.sh first. Read-only; exits 1 on any unresolved link.
set -euo pipefail
root="${1:-$(cd "$(dirname "$0")/.." && pwd)/book/book}"
[ -d "$root" ] || { echo "no built book at $root" >&2; exit 2; }

missing=0
total=0
while IFS= read -r href; do
  total=$((total + 1))
  path="${href%%[#?]*}"
  target="$root${path}"
  [ -d "$target" ] && target="$target/index.html"
  if [ ! -f "$target" ]; then
    echo "unresolved: $href (in $root)"
    missing=$((missing + 1))
  fi
done < <(
  find "$root" -name '*.html' -not -path "$root/api/*" -print0 \
    | xargs -0 grep -ho 'href="/api/[^"]*"' \
    | sed -e 's/^href="//' -e 's/"$//' \
    | sort -u
)

echo "checked $total unique /api/ hrefs, $missing unresolved"
[ "$missing" -eq 0 ]
