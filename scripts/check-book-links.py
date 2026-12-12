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
import html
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


def main() -> int:
    book = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "book/book").resolve()
    api_built = (book / "api").is_dir()
    pages = [p for p in book.rglob("*.html") if api_built or "api" not in p.relative_to(book).parts]
    if not any(p.name != "print.html" for p in pages):
        print(f"{book}: no book pages; run mdbook build first")
        return 1
    ids = {p: set(re.findall(r'\bid="([^"]+)"', p.read_text(errors="ignore"))) for p in pages}
    bad = []
    for page in pages:
        if page.name == "print.html":  # every chapter again, with rewritten links
            continue
        text = page.read_text(errors="ignore")
        body = text  # whole page: sidebar, header and footer links count too
        where = page.relative_to(book)
        for link in re.findall(r'\b(?:href|src)="([^"]*)"', body):
            link = html.unescape(link)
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
                if target not in ids:
                    bad.append(f"{where}: {link}: no such page")
                elif anchor and anchor not in ids[target]:
                    bad.append(f"{where}: {link}: no such anchor")
            elif not target.exists():
                bad.append(f"{where}: {link}: no such file")
    for b in bad:
        print(b)
    print(f"{len(pages)} page(s), {len(bad)} broken link(s)")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
