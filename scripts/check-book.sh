#!/usr/bin/env bash
# One command that builds the book and runs every book check, failing on the first problem.
#
#   scripts/check-book.sh            # build with mdbook, then check links and examples
#   BOOK_SKIP_BUILD=1 scripts/check-book.sh   # check an existing build without rebuilding
#
# Each step's exit status is kept: a pipeline such as `mdbook build | tail` would hide a failed
# build, so no step's output is piped. The mdbook step runs under nix-shell, as the book's README
# describes, unless `mdbook` is already on PATH.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ "${BOOK_SKIP_BUILD:-0}" != 1 ]]; then
  echo "== mdbook build (book/)"
  build_log="$(mktemp)"
  trap 'rm -f "$build_log"' EXIT
  status=0
  if command -v mdbook >/dev/null 2>&1; then
    (cd book && mdbook build) >"$build_log" 2>&1 || status=$?
  else
    (cd book && nix-shell -p mdbook --run 'mdbook build') >"$build_log" 2>&1 || status=$?
  fi
  cat "$build_log"
  [[ $status == 0 ]] || exit "$status"
  # An unclosed tag means Markdown escaped its block: an unindented include in a list item
  # turns the rest of the page into a code block, and every link check still passes.
  if grep -q 'unclosed HTML tag' "$build_log"; then
    echo "check-book: mdbook reported an unclosed HTML tag (see above)" >&2
    exit 1
  fi
fi

if [[ ! -f book/book/index.html ]]; then
  echo "check-book: no book/book/index.html after the build" >&2
  exit 1
fi

echo "== links (scripts/check-book-links.py)"
python3 scripts/check-book-links.py book/book

echo "== examples (scripts/check-book-examples.py)"
python3 scripts/check-book-examples.py

echo "== exercise answers (Rust CLI regressions)"
cargo test -q -p psync-graph --features cli --test book_answers

echo "== example outputs (scripts/check-book-outputs.py)"
python3 scripts/check-book-outputs.py

echo "== learning entries (scripts/check-learning-headings.sh)"
scripts/check-learning-headings.sh

echo "== testing chapter quotes (scripts/check-test-docs.py)"
python3 scripts/check-test-docs.py

echo "check-book: all checks passed"
