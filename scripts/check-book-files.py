#!/usr/bin/env python3
"""Every source file of psync, psync-graph and psync-check is named somewhere a reader looks.

A file counts as named when its path relative to its crate's `src/` (`effects/names.rs`,
`driver/calls.rs`), or its file name, appears in the book (`book/src`) or, for psync-check, in
its README. A module directory's `mod.rs` is named by the directory (`effects/`), and a binary
by its tool name (`psync-cert`). Exits 1 and lists the files no page names.
"""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATES = {
    "src": [ROOT / "book/src"],
    "psync-graph/src": [ROOT / "book/src"],
    "psync-macros/src": [ROOT / "book/src"],
    "psync-check/src": [ROOT / "book/src", ROOT / "psync-check/README.md"],
}
# Files no `mod` declares: never compiled, so no chapter describes them.
UNCOMPILED = {"src/core_manager.rs", "src/kernel_context_switch.rs", "src/single_peripheral_manager.rs"}


def text(paths):
    out = []
    for p in paths:
        files = [p] if p.is_file() else sorted(p.rglob("*.md"))
        out += [f.read_text() for f in files]
    return "\n".join(out)


def names(rel: pathlib.Path):
    """The ways a page may name the file at `rel` (relative to its crate's src/)."""
    if rel.name == "mod.rs":
        yield f"{rel.parent.as_posix()}/"
    elif rel.parts[0] == "bin":
        yield rel.stem
    else:
        yield rel.as_posix()
        yield f"`{rel.name}`"


def main() -> int:
    missing, stale = [], []
    for crate, where in CRATES.items():
        pages = text(where)
        for f in sorted((ROOT / crate).rglob("*.rs")):
            key = f.relative_to(ROOT).as_posix()
            if key in UNCOMPILED:
                continue
            if not any(n in pages for n in names(f.relative_to(ROOT / crate))):
                missing.append(key)
    stale = [u for u in sorted(UNCOMPILED) if not (ROOT / u).exists()]
    for m in missing:
        print(f"{m}: named on no page of the book")
    for s in stale:
        print(f"{s}: listed as uncompiled but gone; remove it from UNCOMPILED")
    total = sum(1 for c in CRATES for _ in (ROOT / c).rglob("*.rs"))
    print(f"{total} source file(s), {len(missing)} unnamed")
    return 1 if missing or stale else 0


if __name__ == "__main__":
    sys.exit(main())
