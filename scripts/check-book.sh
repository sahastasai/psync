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
  if command -v mdbook >/dev/null 2>&1; then
    (cd book && mdbook build)
  else
    (cd book && nix-shell -p mdbook --run 'mdbook build')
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

echo "== example outputs (scripts/check-book-outputs.py)"
python3 scripts/check-book-outputs.py

echo "== learning entries (scripts/check-learning-headings.sh)"
scripts/check-learning-headings.sh

echo "== testing chapter quotes (scripts/check-test-docs.py)"
python3 scripts/check-test-docs.py

echo "check-book: all checks passed"
