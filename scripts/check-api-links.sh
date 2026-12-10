#!/usr/bin/env bash
# Deploy preflight for the built book. Read-only; exits 1 on any unresolved link.
#   1. every /api/ href in the book pages must resolve under book/book/api;
#   2. every relative href inside the generated book/book/api pages must resolve,
#      except the upstream links in api-links-allowlist.txt (Lean core and rustdoc
#      docstrings we do not own; each entry names its source) and JavaScript
#      template placeholders such as ${f}, which rustdoc fills in at run time.
# A plain `mdbook build` omits book/book/api, so run scripts/build-site.sh first.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="${1:-$here/../book/book}"
[ -d "$root" ] || { echo "no built book at $root" >&2; exit 2; }
allow="$here/api-links-allowlist.txt"

hrefs="$(
  find "$root" -name '*.html' -not -path "$root/api/*" -print0 \
    | xargs -0 grep -ho 'href="/api/[^"]*"' \
    | sed -e 's/^href="//' -e 's/"$//' \
    | sort -u
)" || true
[ -n "$hrefs" ] || { echo "no /api/ hrefs found under $root" >&2; exit 2; }

resolve() {
  local href="$1" path target
  path="${href%%[#?]*}"
  target="$root${path}"
  [ -d "$target" ] && target="$target/index.html"
  [ -f "$target" ]
}

# Preflight sample: time the first SAMPLE hrefs so a per-link cost regression
# (for example a fork per href) shows before the full pass. Informational.
sample="${SAMPLE:-25}"
start=$(date +%s%N)
sampled=0
while IFS= read -r href; do
  [ "$sampled" -lt "$sample" ] || break
  resolve "$href" || true
  sampled=$((sampled + 1))
done <<< "$hrefs"
elapsed_ms=$(( ($(date +%s%N) - start) / 1000000 ))
echo "sample: $sampled hrefs in ${elapsed_ms} ms"

missing=0
total=0
while IFS= read -r href; do
  total=$((total + 1))
  if ! resolve "$href"; then
    echo "unresolved: $href (in $root)"
    missing=$((missing + 1))
  fi
done <<< "$hrefs"
echo "checked $total unique /api/ hrefs, $missing unresolved"

python3 -I - "$root" "$allow" <<'PY'
import os, re, sys
root, allow_path = sys.argv[1], sys.argv[2]
allow = {l.strip() for l in open(allow_path, encoding="utf-8") if l.strip() and not l.startswith("#")}
href_re = re.compile(r'href="([^"]*)"')
total = skipped = 0
bad = []
for dp, _, fs in os.walk(os.path.join(root, "api")):
    for f in fs:
        if not f.endswith(".html"):
            continue
        page = os.path.join(dp, f)
        rel = os.path.relpath(page, root)
        for href in set(href_re.findall(open(page, encoding="utf-8", errors="replace").read())):
            if not href or href.startswith(("#", "http", "mailto:", "javascript:", "/")):
                continue
            if "${" in href:
                skipped += 1
                continue
            total += 1
            path = href.split("#", 1)[0].split("?", 1)[0]
            target = os.path.normpath(os.path.join(dp, path))
            if os.path.isdir(target):
                target = os.path.join(target, "index.html")
            if os.path.isfile(target) or f"{rel} -> {href}" in allow:
                continue
            bad.append(f"unresolved api page link: {rel} -> {href}")
for line in bad:
    print(line)
print(f"checked {total} relative links in api pages ({skipped} JS template placeholders skipped), {len(bad)} unallowed unresolved")
sys.exit(1 if bad else 0)
PY
api_status=$?

[ "$missing" -eq 0 ] && [ "$api_status" -eq 0 ]
