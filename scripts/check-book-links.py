#!/usr/bin/env python3
"""Every link in the built book resolves: `scripts/check-book-links.py [book/book]`.

Run after `mdbook build`. For each page, every `href` and `src` that is not an outside URL must
name a file of the build, and its `#anchor` an `id` in that file. A link to the site's root
(`/...`) is refused outright: it breaks under `mdbook serve`, in an offline copy, and under any
base path other than `/`, so links between pages are relative.

The API reference (`api/`) is built afterwards, by `scripts/build-site.sh`, from Rustdoc and
doc-gen4. When `api/` is in the build it is checked like any page; when it is not, a link into it
is checked against what that script documents: a crate of the workspace or of `psync-check`, or
a Lean module of `verify/`. Exit status 1 on any broken link.
"""
from html.parser import HTMLParser
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
# What `scripts/build-site.sh` writes under api/, by first path segments.
CRATES = {
    "psync": ROOT / "src/lib.rs",
    "psync_macros": ROOT / "psync-macros/src/lib.rs",
    "psync_graph": ROOT / "psync-graph/src/lib.rs",
    "check/psync_check": ROOT / "psync-check/src/lib.rs",
    "check/psync_driver": ROOT / "psync-check/src/bin/psync-driver.rs",
    "check/cargo_psync": ROOT / "psync-check/src/bin/cargo-psync.rs",
}


def api_source(rel: str) -> bool:
    """Whether `rel` (a path under api/) is a page build-site.sh writes."""
    if rel == "index.html":
        return True
    if rel.startswith("lean/"):
        name = rel[len("lean/"):]
        return name == "index.html" or (ROOT / "verify" / name.replace(".html", ".lean")).is_file()
    return any(rel.startswith(c + "/") and src.is_file() for c, src in CRATES.items())


def third_party(where: str) -> bool:
    """A doc-gen4 page of Lean's core, Lake or Std, rendered because verify/ imports it.

    Its links come from upstream docstrings, written for upstream's tree, so they are not checked;
    links from our pages into it still are. Pages of verify/ modules are always checked."""
    return where.startswith("api/lean/") and not api_source(where[len("api/"):])


# doc-gen4 links a definition to the auxiliary declarations Lean made for it (`f._proof_1`,
# `instRepr._@.M._hyg.162`) but renders no entry for them, so their anchors never exist.
LEAN_AUXILIARY = re.compile(r"\._proof_\d+$|\._hyg\.\d+$")
# Exact generator defects outside our sources, each line `page: link`. A line that no longer
# occurs on a page of the build is reported, so the list can only shrink.
KNOWN = ROOT / "scripts/book-links-known.txt"


class Page(HTMLParser):
    """Read actual HTML attributes, excluding script text, comments and escaped examples."""

    def __init__(self, text: str):
        super().__init__(convert_charrefs=True)
        self.ids = set()
        self.links = []
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if value is not None:
                if name == "id":
                    self.ids.add(value)
                elif name in {"href", "src"}:
                    self.links.append(value)

    handle_startendtag = handle_starttag


def has_anchor(rel: str, anchor: str, ids: set) -> bool:
    # HTML scrolls to the page's top for the fragment "top" when no element has that id.
    if anchor in ids or anchor.lower() == "top":
        return True
    # Rustdoc's source viewer interprets #start-end; both lines must exist.
    if rel.startswith(("api/src/", "api/check/src/")):
        match = re.fullmatch(r"([0-9]+)-([0-9]+)", anchor)
        if match:
            start, end = match.groups()
            return int(start) <= int(end) and start in ids and end in ids
    return False


def main() -> int:
    book = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "book/book").resolve()
    api_built = (book / "api").is_dir()
    pages = [p for p in book.rglob("*.html") if api_built or "api" not in p.relative_to(book).parts]
    if not any(p.name != "print.html" for p in pages):
        print(f"{book}: no book pages; run mdbook build first")
        return 1
    parsed = {p: Page(p.read_text(errors="ignore")) for p in pages}
    bad = []
    foreign = 0
    for page in pages:
        if page.name == "print.html":  # every chapter again, with rewritten links
            continue
        where = page.relative_to(book)
        if third_party(where.as_posix()):
            foreign += 1
            continue
        for link in parsed[page].links:
            if re.match(r"[a-zA-Z][a-zA-Z0-9+.-]*:", link) or link.startswith("//"):
                continue  # an outside URL
            if link.startswith("/"):
                if where.name == "404.html":  # a 404 page can't know its depth, so it links to the root
                    continue
                bad.append(f"{where}: {link}: a link to the site's root; make it relative")
                continue
            path, _, anchor = link.partition("#")
            target = (page.parent / path).resolve() if path else page
            if target.is_dir():
                target = target / "index.html"
            try:
                rel = target.relative_to(book).as_posix()
            except ValueError:
                bad.append(f"{where}: {link}: outside the book")
                continue
            if not api_built and rel.startswith("api/"):
                if not api_source(rel[len("api/"):]):
                    bad.append(f"{where}: {link}: nothing in the source documents it")
                continue
            if target.suffix == ".html":
                if target not in parsed:
                    bad.append(f"{where}: {link}: no such page")
                elif anchor and not has_anchor(rel, anchor, parsed[target].ids):
                    if rel.startswith("api/lean/") and LEAN_AUXILIARY.search(anchor):
                        continue
                    bad.append(f"{where}: {link}: no such anchor")
            elif not target.exists():
                bad.append(f"{where}: {link}: no such file")
    known = set()
    for number, line in enumerate(KNOWN.read_text().splitlines() if KNOWN.is_file() else [], 1):
        if not line.strip() or line.startswith("#"):
            continue
        source, separator, link = line.partition(": ")
        path = pathlib.PurePosixPath(source)
        if (not separator or not link.strip() or source != path.as_posix()
                or path.is_absolute() or ".." in path.parts or path.suffix != ".html"):
            bad.append(f"{KNOWN.name}:{number}: invalid known-defect record: {line}")
        elif (book / source).is_file():
            known.add(line)
    hits = {b.rsplit(": ", 1)[0] for b in bad} & known
    bad = [b for b in bad if b.rsplit(": ", 1)[0] not in known]
    bad += [f"{k}: listed in {KNOWN.name} but no longer broken; delete the line" for k in sorted(known - hits)]
    for b in bad:
        print(b)
    skipped = f"{foreign} third-party Lean page(s) not checked as sources, " if foreign else ""
    print(f"{len(pages)} page(s), {skipped}{len(bad)} broken link(s)")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
