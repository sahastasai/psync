#!/usr/bin/env python3
"""Check that the book's example reports are what psync prints today.

For every Rust example in book/src that is directly followed by a `text` block holding a report
(it starts with `region`), run `psync-expand` on the example and compare its explanation with the
block. A Rust example followed by a `text` block that quotes `psync-scan` (a line starts with
`psync-scan` or `scan.rs` and a tab) is saved as `scan.rs`, and the block is compared with
`psync-scan scan.rs` (standard output, then standard error). The book must quote at least one
such run. Exits with status 1 and a diff for each example that drifted.

    scripts/check-book-examples.py          # from the repository root
"""
import difflib
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import os
import textwrap

root = pathlib.Path(__file__).resolve().parent.parent
subprocess.run(
    ["cargo", "build", "-q", "-p", "psync-graph", "--features", "cli", "--bin", "psync-expand", "--bin", "psync-scan"],
    cwd=root,
    check=True,
)
bins = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", root / "target")) / "debug"
expand, scan = bins / "psync-expand", bins / "psync-scan"
blocks = re.compile(r"```(\S*)\n(.*?)```", re.S)


def norm(s):
    return [line.rstrip() for line in textwrap.dedent(s).strip().splitlines()]


def report_drift(where, book, got):
    print(f"== {where}")
    for d in difflib.unified_diff(norm(book), norm(got), "book", "psync", lineterm="", n=0):
        print("   ", d)


total = drifted = scans = 0
with tempfile.TemporaryDirectory() as tmp:
    for md in sorted((root / "book" / "src").rglob("*.md")):
        found = [(m.group(1), m.group(2), m.start()) for m in blocks.finditer(md.read_text())]
        for (lang, code, pos), (next_lang, report, _) in zip(found, found[1:]):
            if not lang.startswith("rust") or next_lang != "text":
                continue
            where = f"{md.relative_to(root)} (offset {pos})"
            if any(l.startswith(("psync-scan", "scan.rs\t")) for l in norm(report)):
                total += 1
                scans += 1
                case = pathlib.Path(tmp) / f"scan-{md.stem}-{pos}"
                case.mkdir()
                (case / "scan.rs").write_text(textwrap.dedent(code))
                run = subprocess.run([scan, "scan.rs"], cwd=case, capture_output=True, text=True)
                if run.returncode != 0 or norm(run.stdout + run.stderr) != norm(report):
                    drifted += 1
                    report_drift(where, report, run.stdout + run.stderr)
                continue
            # `explain` output starts with a header naming the function.
            report = re.sub(r"\A\s*psync::graph `[^`]*`:\n", "", report)
            if not report.lstrip().startswith("region") or not re.search(r"\bfn\b", code):
                continue
            if "{ /* ... */ }" in code:  # the body is elided; the full function is elsewhere
                continue
            total += 1
            file = pathlib.Path(tmp) / f"{md.stem}-{pos}.rs"
            file.write_text(textwrap.dedent(code))
            # The annotated function if there is one, else the first function.
            lines = code.splitlines()
            marked = [i for i, l in enumerate(lines) if re.match(r"\s*#\[(psync::)?graph", l)]
            start = marked[0] if marked else 0
            line = next(i for i, l in enumerate(lines[start:], start + 1) if re.search(r"\bfn\b", l))
            run = subprocess.run([expand, file, str(line + 1)], capture_output=True, text=True)
            try:
                got = json.loads(run.stdout)["explain"]
            except (ValueError, KeyError):
                drifted += 1
                print(f"!! {where}: psync-expand failed\n{run.stderr[-500:]}")
                continue
            if norm(got) != norm(report):
                drifted += 1
                report_drift(where, report, got)
print(f"{total - drifted} of {total} example reports match psync ({scans} psync-scan runs)")
if not scans:
    print("!! no psync-scan run quoted: the selector missed book/src/contributing/index.md")
sys.exit(1 if drifted or not scans else 0)
