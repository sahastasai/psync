#!/usr/bin/env python3
"""Check that the output a chapter quotes from a `cargo run --example` is what it prints today.

For each chapter in OUTPUTS, run the example and require every `text` block whose first line the
example prints to be a subsequence of the output: each quoted line, in order. Chapters may quote
excerpts, so lines may be skipped, but none may differ. OUTPUTS also pins how many blocks quote
the output, so a block whose first line went stale fails instead of dropping out of the check.
Exits 1 with the stale lines.

    scripts/check-book-outputs.py          # from the repository root
"""
import pathlib
import re
import subprocess
import sys

# chapter: (example arguments, number of `text` blocks quoting its output)
OUTPUTS = {"foundations/dataflow.md": (["-p", "psync-graph", "--example", "dataflow"], 3)}

root = pathlib.Path(__file__).resolve().parent.parent
failed = checked = 0
for chapter, (args, blocks) in OUTPUTS.items():
    out = subprocess.run(["cargo", "run", "-q", *args], cwd=root, check=True,
                         capture_output=True, text=True).stdout.splitlines()
    found = 0
    text = (root / "book" / "src" / chapter).read_text()
    for block in re.findall(r"```text\n(.*?)```", text, re.S):
        quoted = block.rstrip("\n").splitlines()
        if quoted[0] not in out:
            continue
        found += 1
        rest = iter(out[out.index(quoted[0]):])
        stale = [line for line in quoted if line not in rest]  # `in` advances the iterator
        if stale:
            failed += 1
            print(f"{chapter}: block `{quoted[0]}` not in `cargo run {' '.join(args)}`:",
                  *stale, sep="\n  ")
    checked += found
    if found != blocks:
        failed += 1
        print(f"{chapter}: {found} blocks quote the output, OUTPUTS expects {blocks}")
print(f"check-book-outputs: {checked} blocks checked, {failed} stale")
sys.exit(failed > 0)
