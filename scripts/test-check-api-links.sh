#!/usr/bin/env bash
# Exercise check-api-links.sh on tiny offline book trees: no site build, no network.
# Exit codes under test: 0 all links resolve, 1 a link is unresolved, 2 no usable input.
set -euo pipefail
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/scripts"
cp "$(dirname "$0")/check-api-links.sh" "$tmp/scripts/"
printf '%s\n' '# fixture allowlist' 'api/psync/index.html -> ../upstream/core.html' > "$tmp/scripts/api-links-allowlist.txt"

# fixture: a valid site at $tmp/book; each case may then break one thing.
fixture() {
  local b="$tmp/book"
  rm -rf "$b"
  mkdir -p "$b/guide" "$b/api/psync/sub"
  cat > "$b/guide/page.html" <<'HTML'
<a href="/api/psync/index.html#top">a</a> <a href="/api/psync/?search=x">dir index + query</a>
<a href="/api/psync/struct.Graph.html?q=1#impl">query + fragment</a> <a href="../other.html">non-api</a>
HTML
  cat > "$b/api/psync/index.html" <<'HTML'
<a href="struct.Graph.html#method.run">rel</a> <a href="sub/">rel dir</a> <a href="../psync/index.html?x">up</a>
<a href="#local">frag</a> <a href="https://docs.rs/x">ext</a> <a href="${f}.html">js</a>
<a href="../upstream/core.html">allowlisted</a>
HTML
  echo '<a href="index.html">up</a>' > "$b/api/psync/struct.Graph.html"
  echo '<a href="../struct.Graph.html#x">back</a>' > "$b/api/psync/sub/index.html"
}
case_no=0
run() {  # run EXPECTED_EXIT DESCRIPTION [EXPECTED_OUTPUT_LINE]
  local expected="$1" what="$2" want="${3:-}" status=0
  case_no=$((case_no + 1))
  bash "$tmp/scripts/check-api-links.sh" "$tmp/book" > "$tmp/out" 2>&1 || status=$?
  if [[ "$status" -ne "$expected" ]] || { [[ -n "$want" ]] && ! command grep -qF -- "$want" "$tmp/out"; }; then
    echo "FAIL case $case_no ($what): exit $status, wanted $expected${want:+ and '$want'}"; cat "$tmp/out"; exit 1
  fi
  echo "ok $case_no: $what (exit $status)"
}

fixture; run 0 "valid absolute and relative links, fragments, queries, directory indexes" \
  "checked 3 unique api hrefs, 0 unresolved"
fixture; echo '<a href="../api/psync/index.html#top">' > "$tmp/book/guide/page.html"
echo '<a href="api/psync/sub/">' > "$tmp/book/intro.html"
run 0 "relative-only links resolve per page directory (regression: 46a545b)" \
  "checked 2 unique api hrefs, 0 unresolved"
fixture; echo '<a href="../api/psync/index.html">' > "$tmp/book/intro.html"
run 1 "relative link climbing above the book root" "unresolved: ../api/psync/index.html (in intro.html)"
fixture; echo '<a href="api/psync/index.html">' >> "$tmp/book/guide/page.html"
run 1 "relative link resolved against the wrong directory" "unresolved: api/psync/index.html (in guide/page.html)"
fixture; echo '<a href="/api/psync/missing.html#x">' >> "$tmp/book/guide/page.html"
run 1 "missing absolute target behind a fragment" "unresolved: /api/psync/missing.html#x"
fixture; echo '<a href="/api/psync/gone/?q">' >> "$tmp/book/guide/page.html"
run 1 "missing directory behind a query" "unresolved: /api/psync/gone/?q"
fixture; rm "$tmp/book/api/psync/sub/index.html"
run 1 "directory without index.html (absolute from book, relative from api)" \
  "unresolved api page link: api/psync/index.html -> sub/"
fixture; echo '<a href="enum.Gone.html#v">' >> "$tmp/book/api/psync/struct.Graph.html"
run 1 "missing relative link inside api pages" \
  "unresolved api page link: api/psync/struct.Graph.html -> enum.Gone.html#v"
fixture; echo '<a href="../upstream/core.html">' >> "$tmp/book/api/psync/struct.Graph.html"
run 1 "allowlist entries are per page, not global" \
  "unresolved api page link: api/psync/struct.Graph.html -> ../upstream/core.html"
# Root containment (#1157): a target outside the book root is unresolved even if it exists.
echo outside > "$tmp/outside.html"; mkdir -p "$tmp/api/psync"; echo up > "$tmp/api/psync/index.html"
fixture; echo '<a href="../api/psync/index.html">' > "$tmp/book/intro.html"
run 1 "relative link climbing to an existing file above the root" \
  "unresolved: ../api/psync/index.html (in intro.html)"
rm -r "$tmp/api"
fixture; echo '<a href="/api/../../outside.html">' >> "$tmp/book/guide/page.html"
run 1 "absolute href escaping the root with .." "unresolved: /api/../../outside.html"
fixture; echo '<a href="../../../outside.html">' >> "$tmp/book/api/psync/struct.Graph.html"
run 1 "api page link escaping the root with .." \
  "unresolved api page link: api/psync/struct.Graph.html -> ../../../outside.html"
fixture; ln -s ../../../outside.html "$tmp/book/api/psync/s.html"
echo '<a href="/api/psync/s.html">' >> "$tmp/book/guide/page.html"
run 1 "book href to a symlink leaving the root" "unresolved: /api/psync/s.html"
fixture; ln -s ../../../outside.html "$tmp/book/api/psync/s.html"
echo '<a href="s.html">' >> "$tmp/book/api/psync/struct.Graph.html"
run 1 "api page link to a symlink leaving the root" \
  "unresolved api page link: api/psync/struct.Graph.html -> s.html"
fixture; ln -s struct.Graph.html "$tmp/book/api/psync/alias.html"
echo '<a href="alias.html">' >> "$tmp/book/api/psync/index.html"
echo '<a href="/api/../guide/page.html">' >> "$tmp/book/guide/page.html"
run 0 "in-root symlink and in-root .. still resolve" "0 unallowed unresolved"
rm "$tmp/outside.html"
fixture; echo '<a href="/api/psync/index.html">' > "$tmp/book/guide/page.html"; rm -r "$tmp/book/api"
run 1 "absent api directory"
fixture; echo '<a href="../other.html">' > "$tmp/book/guide/page.html"
run 2 "no /api/ hrefs in book pages" "no /api/ hrefs found"
rm -rf "$tmp/book"
run 2 "no built book" "no built book"
echo "all $case_no check-api-links cases pass"
