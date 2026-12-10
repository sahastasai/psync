#!/usr/bin/env python3
"""List every theorem of the hand-written Lean files in verify/, and check the book names them all.

The generated files (`Certs.lean`, `CharonFixture.lean`, and the `scripts/charon/suite2lean.py`
output `CharonSuite.lean`, `CharonGraph.lean`, `CharonChains.lean`, `CharonLate.lean`,
`CharonLoops.lean`) are left out: their
theorems are one per certificate, described together in the book.

    scripts/theorems.py            # print `file<TAB>name<TAB>first docstring line` per theorem
    scripts/theorems.py --check    # exit 1 unless book/src/safety/proved.md names every theorem,
                                   # and names no theorem that no longer exists
"""
import pathlib
import re
import sys

root = pathlib.Path(__file__).resolve().parent.parent
GENERATED = {
    "Certs.lean", "CharonFixture.lean", "CharonSuite.lean", "CharonGraph.lean", "CharonChains.lean",
    "CharonLate.lean", "CharonLoops.lean", "lakefile.lean",
}
CHAPTER = root / "book" / "src" / "safety" / "proved.md"

# A declaration starts a line: attributes and modifiers, then `theorem` or `lemma` and its name.
DECL = re.compile(
    r"^[ \t]*(?:@\[[^\]]*\]\s*)*(?:(?:private|protected|nonrec)\s+)*"
    r"(?:theorem|lemma)\s+(?P<name>[^\s:(\[{]+)",
    re.M,
)
# Block comments and docstrings (Lean's `/- .. -/`, not nested in this repository).
COMMENT = re.compile(r"/-.*?-/", re.S)
# Its docstring, if one ends right before it.
DOC = re.compile(r"/--((?:(?!/--).)*?)-/\s*$", re.S)


def theorems(generated=False):
    """(file, qualified name as written, short name, docstring) for every theorem; with
    `generated`, also those of the generated files."""
    out = []
    for f in sorted((root / "verify").glob("*.lean")):
        if f.name in GENERATED and not (generated and f.name != "lakefile.lean"):
            continue
        text = f.read_text()
        comments = [c.span() for c in COMMENT.finditer(text)]
        for m in DECL.finditer(text):
            if any(a <= m.start() < b for a, b in comments):
                continue  # prose in a comment that starts a line with "theorem"
            before = DOC.search(text, 0, m.start())
            doc = " ".join(before.group(1).split()) if before else ""
            name = m.group("name")
            out.append((f.name, name, name.split(".")[-1], doc))
    return out


def main():
    found = theorems()
    if "--check" not in sys.argv:
        for f, name, _, doc in found:
            print(f"{f}\t{name}\t{doc[:120]}")
        return 0
    chapter = CHAPTER.read_text()
    named = set(re.findall(r"`([A-Za-z_][\w.']*)`", chapter))
    missing = [(f, n) for f, n, short, _ in found if n not in named and short not in named]
    for f, n in missing:
        print(f"missing from {CHAPTER.relative_to(root)}: {f} `{n}`")
    # Names the chapter lists as theorems (in its tables' first column) that do not exist.
    # A generated theorem may be named, but is not required.
    known = {x for _, n, s, _ in theorems(generated=True) for x in (n, s)}
    # Every name in a table's first column, except file names (`Loops.lean`).
    first = re.findall(r"^\| ([^|]*`[^|]*) \|", chapter, re.M)
    listed = [
        n
        for cell in first
        for n in re.findall(r"`([A-Za-z_][\w.']*)`", cell)
        if not n.endswith(".lean")
    ]
    stale = [n for n in listed if n not in known]
    for n in stale:
        print(f"stale in {CHAPTER.relative_to(root)}: `{n}` is no theorem of verify/")
    print(f"{len(found)} theorems, {len(missing)} missing, {len(stale)} stale")
    return 1 if missing or stale else 0


if __name__ == "__main__":
    sys.exit(main())
