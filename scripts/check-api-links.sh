#!/usr/bin/env bash
# Deploy preflight for the built book. Read-only; exits 1 on any unresolved link.
#   1. every api href in the book pages, absolute (/api/...) or relative to the page
#      ((../)*api/...), must resolve under book/book/api;
#   2. every relative href inside the generated book/book/api pages must resolve,
#      except the upstream links in api-links-allowlist.txt (Lean core and rustdoc
#      docstrings we do not own; each entry names its source) and JavaScript
#      template placeholders such as ${f}, which rustdoc fills in at run time.
# Both parts confine targets to the root: a href that climbs out with `..`, or a file
# reached through a symlink pointing outside, is unresolved even if the file exists,
# because it is not part of the deployed site.
# A plain `mdbook build` omits book/book/api, so run scripts/build-site.sh first.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="${1:-$here/../book/book}"
[ -d "$root" ] || { echo "no built book at $root" >&2; exit 2; }
allow="$here/api-links-allowlist.txt"

# Part 1: book pages link into api/ absolutely (/api/...) or relatively ((../)*api/...);
# a relative href resolves against its page's directory, so one href can mean different files.
python3 -I - "$root" <<'PY1' || pages_status=$?
import os, re, sys, time
root = sys.argv[1]
real = os.path.realpath(root)
def ok(t):  # t or t/index.html is a file whose real path stays inside the root
    return any(os.path.isfile(c) and os.path.commonpath([real, os.path.realpath(c)]) == real
               for c in (t, os.path.join(t, "index.html")))
href_re = re.compile(r'href="(/api/[^"]*|(?:\.{1,2}/)*api/[^"]*)"')
links = {}  # root-relative target with suffix -> (href, page) of first use
for dp, ds, fs in os.walk(root):
    if dp == root:
        ds[:] = [d for d in ds if d != "api"]
    for f in fs:
        if not f.endswith(".html"):
            continue
        page = os.path.join(dp, f)
        for href in set(href_re.findall(open(page, encoding="utf-8", errors="replace").read())):
            path = re.split(r"[#?]", href, maxsplit=1)[0]
            base = root if href.startswith("/") else dp
            target = os.path.normpath(os.path.join(base, path.lstrip("/")))
            links.setdefault(target + href[len(path):], (href, os.path.relpath(page, root), target))
if not links:
    sys.exit(print(f"no /api/ hrefs found under {root}", file=sys.stderr) or 2)
start = time.perf_counter()
missing = [(h, p) for h, p, t in links.values() if not ok(t)]
print(f"resolved {len(links)} hrefs in {(time.perf_counter() - start) * 1000:.0f} ms")
for h, p in missing:
    print(f"unresolved: {h} (in {p})")
print(f"checked {len(links)} unique api hrefs, {len(missing)} unresolved")
sys.exit(1 if missing else 0)
PY1
[ "${pages_status:-0}" -eq 2 ] && exit 2

python3 -I - "$root" "$allow" <<'PY'
import os, re, sys
root, allow_path = sys.argv[1], sys.argv[2]
real = os.path.realpath(root)
def ok(t):  # t or t/index.html is a file whose real path stays inside the root
    return any(os.path.isfile(c) and os.path.commonpath([real, os.path.realpath(c)]) == real
               for c in (t, os.path.join(t, "index.html")))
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
            if ok(target) or f"{rel} -> {href}" in allow:
                continue
            bad.append(f"unresolved api page link: {rel} -> {href}")
for line in bad:
    print(line)
print(f"checked {total} relative links in api pages ({skipped} JS template placeholders skipped), {len(bad)} unallowed unresolved")
sys.exit(1 if bad else 0)
PY
api_status=$?

[ "${pages_status:-0}" -eq 0 ] && [ "$api_status" -eq 0 ]
