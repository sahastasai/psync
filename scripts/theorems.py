#!/usr/bin/env python3
"""List every theorem of the hand-written Lean files in verify/, and check the book names them all.

The generated files (`Certs.lean`, `CharonFixture.lean`, and the `scripts/charon/suite2lean.py`
output `CharonSuite.lean`, `CharonGraph.lean`, `CharonChains.lean`, `CharonLate.lean`,
`CharonLoops.lean`) are left out: their
theorems are one per certificate, described together in the book.

    scripts/theorems.py            # print `file<TAB>name<TAB>first docstring line` per theorem
    scripts/theorems.py --check    # exit 1 unless book/src/safety/proved.md names every theorem,
                                   # and names no theorem that no longer exists, and every
                                   # certificate the book names (`c44`, `c49_ok`) is still that one,
                                   # and the chapter's "holds N theorems" is the true count

Certificate numbers change whenever `psync-cert` regenerates `Certs.lean` with a function added
before them, so the book's "c49 (`peek_both`)" can silently come to mean another function. The
check reads each certificate's function from `Certs.lean` and compares every place the book pairs
a number with a name: "cN (`f`)", "cN, `f`", "`f`, cN". It also requires every
theorem or certificate the book names, such as `c49_ok`, to exist in a generated file.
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


def cert_functions():
    """Certificate name (`c44`, `l3`) -> its function's name, from the generated Certs.lean."""
    out, current = {}, None
    for line in (root / "verify" / "Certs.lean").read_text().splitlines():
        m = re.match(r"/-- \S+: `([^`]+)`, ", line)
        if m:
            current = m.group(1)
        m = re.match(r"def ([cl]\d+) : Cert", line)
        if m:
            out[m.group(1)] = current
    return out


# Where the book pairs a certificate's number with its function's name.
PAIRS = [
    re.compile(r"\b(?P<c>c\d+) \(`(?P<f>[\w:]+)`\)"),
    re.compile(r"\b(?P<c>c\d+), `(?P<f>[\w:]+)`"),
    re.compile(r"`(?P<f>[\w:]+)`, (?:now )?(?P<c>c\d+)\b"),
]
CERT_THEOREM = re.compile(r"`((?:c|l)\d+_[A-Za-z_]+)`")


def check_cert_refs():
    """Problems with the certificates the book names, one line each."""
    funcs = cert_functions()
    generated = "".join((root / "verify" / g).read_text() for g in sorted(GENERATED - {"lakefile.lean"})
                        if (root / "verify" / g).exists())
    problems = []
    for page in sorted((root / "book" / "src").rglob("*.md")):
        for n, line in enumerate(page.read_text().splitlines(), 1):
            where = f"{page.relative_to(root)}:{n}"
            for pat in PAIRS:
                for m in pat.finditer(line):
                    c, f = m.group("c"), m.group("f")
                    if c not in funcs:
                        problems.append(f"{where}: {c} is no certificate of verify/Certs.lean")
                    elif f.split("::")[-1] != funcs[c] and f != funcs[c]:
                        problems.append(f"{where}: the book pairs {c} with `{f}`, Certs.lean with `{funcs[c]}`")
            for t in CERT_THEOREM.findall(line):
                if not re.search(rf"\b(?:theorem|def) {re.escape(t)}\b", generated):
                    problems.append(f"{where}: `{t}` is no theorem of the generated Lean files")
    return problems


def main():
    found = theorems()
    if "--check" not in sys.argv:
        for f, name, _, doc in found:
            print(f"{f}\t{name}\t{doc[:120]}")
        return 0
    chapter = CHAPTER.read_text()
    named = set(re.findall(r"`([A-Za-z_][\w.'?!]*)`", chapter))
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
    # The chapter's opening sentence states the count; it must be the true one.
    claims = [int(n) for n in re.findall(r"holds (\d+) theorems", chapter)]
    counts = [f"{CHAPTER.relative_to(root)}: says it holds {n} theorems, verify/ has {len(found)}"
              for n in claims if n != len(found)]
    if not claims:
        counts = [f"{CHAPTER.relative_to(root)}: no \"holds N theorems\" sentence to check"]
    refs = counts + check_cert_refs()
    for r in refs:
        print(r)
    print(f"{len(found)} theorems, {len(missing)} missing, {len(stale)} stale; "
          f"{len(refs)} stale count or certificate references in the book")
    return 1 if missing or stale or refs else 0


if __name__ == "__main__":
    sys.exit(main())
