#!/usr/bin/env python3
"""The contributor testing chapter quotes CI and .gitignore exactly.

Each quoted string must appear in its source (`.github/workflows/rust.yml` or `.gitignore`)
and in `book/src/contributing/tests.md`; exits 1 and lists every one missing. Paths can be
given as `CHAPTER CI GITIGNORE` to check other copies, for example a mutant.
"""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
chapter, ci, ignore = (pathlib.Path(p) for p in sys.argv[1:4]) if len(sys.argv) == 4 else (
    ROOT / "book/src/contributing/tests.md", ROOT / ".github/workflows/rust.yml", ROOT / ".gitignore")
QUOTES = {
    "cargo test -p psync-graph --no-default-features --lib": ci,
    "cargo test -p psync-graph --features cli --lib": ci,
    "cargo fmt --all --check && cargo fmt --check --manifest-path psync-check/Cargo.toml": ci,
    "psync-check/tests/fixtures/**/Cargo.lock": ignore,
}
book = chapter.read_text()
missing = [f"{q!r} not in {p.name if q in book else chapter.name}"
           for q, p in QUOTES.items() if q not in book or q not in p.read_text()]
print("\n".join(missing) or f"check-test-docs: {len(QUOTES)} quotes match")
sys.exit(1 if missing else 0)
