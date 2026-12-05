#!/usr/bin/env python3
"""Draw the guide's dependence graphs from psync's own report: book/src/figures/graph-*.svg.

Each figure is one function of `examples/profile.rs` (the guide's running example), as
`psync-expand` reports it: its nodes, its edges with their reasons, its chains (one column each)
and its levels (one band each, top to bottom). A prefetched loop is drawn below the region: the
prefix of every item at once, then the rest of the body item by item. A chapter includes a figure
with `{{#include ../figures/graph-NAME.svg}}`, so it follows mdbook's theme (`currentColor`).

Nothing here is drawn by hand: when psync's analysis changes, rerun this, and `--check` fails in CI
until you do.

    scripts/book-graphs.py            # from the repository root: rewrite the figures
    scripts/book-graphs.py --check    # exit 1 if a figure differs from what psync reports now

Set PSYNC_EXPAND to a built `psync-expand` to skip the build.
"""
import html
import json
import os
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "book" / "src" / "figures"
EXAMPLE = ROOT / "examples" / "profile.rs"

# (function in examples/profile.rs, caption). The chapter that includes each is named beside it.
FIGURES = [
    # guide/concepts.md
    ("profile_page", "psync's dependence graph of <code>profile_page</code>: three chains in one level."),
    # guide/loops.md
    ("friend_names", "psync's graph of <code>friend_names</code>: the loop's lookups start together."),
    # guide/hints.md
    ("visit", "<code>visit</code>: the write waits for the <code>?</code> before it."),
    ("visit_speculated", "<code>visit_speculated</code>: with <code>#[psync::speculate]</code>, the write runs beside it."),
    # guide/specs.md
    ("related_guessed", "<code>related_guessed</code>: <code>post_search</code> has no verb, so it is a write and waits."),
    ("related", "<code>related</code>: with <code>#[psync::spec(read)]</code>, the search runs beside <code>posts</code>."),
]

FONT = 13  # px, monospace
SMALL = 11
CHAR = 7.9  # width of one character at FONT, monospace
SMALL_CHAR = 6.7
BOX_H = 44
GAP_X = 28
GAP_Y = 46
LEFT = 76  # room for the level labels
PAD = 12


def expand_binary():
    if "PSYNC_EXPAND" in os.environ:
        return os.environ["PSYNC_EXPAND"]
    subprocess.run(
        ["cargo", "build", "-q", "-p", "psync-graph", "--features", "cli", "--bin", "psync-expand"],
        cwd=ROOT,
        check=True,
    )
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return str(target / "debug" / "psync-expand")


def report_of(expand, name):
    lines = EXAMPLE.read_text().split("\n")
    fn = re.compile(rf"^\s*pub async fn {re.escape(name)}\b")
    at = next(i for i, line in enumerate(lines) if fn.match(line))
    # psync-expand takes the line just before the `fn`: the attribute's.
    run = subprocess.run([expand, str(EXAMPLE), str(at)], capture_output=True, text=True, check=True)
    return json.loads(run.stdout)["report"]


def esc(s):
    return html.escape(s, quote=True)


def plain(s):
    """A report string for a figure: no backticks, single spaces."""
    s = re.sub(r"\s+", " ", s.replace("`", "")).strip()
    return s.replace(" . ", ".").replace(" :: ", "::").replace(" ()", "()")


def fit(s, width, char):
    n = max(4, int(width // char))
    return s if len(s) <= n else s[: n - 1] + "…"


def node_text(i, node):
    return f"n{i}: {plain(node['label'])}", "; ".join(plain(e) for e in node["effects"])


class Svg:
    def __init__(self):
        self.parts = []
        self.width = 0
        self.height = 0

    def add(self, s):
        self.parts.append(s)

    def box(self, x, y, w, title, sub, dashed=False):
        dash = ' stroke-dasharray="5 3"' if dashed else ""
        self.add(f'<rect x="{x:.0f}" y="{y:.0f}" width="{w:.0f}" height="{BOX_H}" rx="6" '
                 f'fill="none" stroke="currentColor" stroke-width="1.5"{dash}/>')
        self.add(f'<text x="{x + 8:.0f}" y="{y + 18:.0f}" fill="currentColor">'
                 f"{esc(fit(title, w - 14, CHAR))}</text>")
        if sub:
            self.add(f'<text x="{x + 8:.0f}" y="{y + 35:.0f}" fill="currentColor" opacity="0.7" '
                     f'font-size="{SMALL}">{esc(fit(sub, w - 14, SMALL_CHAR))}</text>')
        self.width = max(self.width, x + w)
        self.height = max(self.height, y + BOX_H)

    def arrow(self, x1, y1, x2, y2, label=None):
        self.add(f'<line x1="{x1:.0f}" y1="{y1:.0f}" x2="{x2:.0f}" y2="{y2:.0f}" stroke="currentColor" '
                 f'stroke-width="1.5" marker-end="url(#psync-arrow)"/>')
        if label:
            # Just below the start, clear of the dashed line between levels.
            mx, my = (x1 + x2) / 2 + 6, y1 + 15
            self.add(f'<text x="{mx:.0f}" y="{my:.0f}" fill="currentColor" font-size="{SMALL}">'
                     f"{esc(label)}</text>")
            self.width = max(self.width, mx + len(label) * SMALL_CHAR)

    def note(self, x, y, s, size=SMALL, opacity=0.7):
        self.add(f'<text x="{x:.0f}" y="{y:.0f}" fill="currentColor" font-size="{size}" '
                 f'opacity="{opacity}">{esc(s)}</text>')
        self.width = max(self.width, x + len(s) * (SMALL_CHAR if size == SMALL else CHAR))
        self.height = max(self.height, y + 4)

    def render(self, aria):
        w, h = self.width + PAD, self.height + PAD
        head = (f'<svg viewBox="0 0 {w:.0f} {h:.0f}" role="img" aria-label="{esc(aria)}" '
                f'style="max-width:{w:.0f}px;width:100%;font-family:var(--mono-font,monospace);'
                f'font-size:{FONT}px">\n'
                '<defs><marker id="psync-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" '
                'markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" '
                'fill="currentColor"/></marker></defs>\n')
        return head + "\n".join(self.parts) + "\n</svg>"


def box_width(region):
    """Wide enough for the longest label and effects line, up to a limit (then they are cut)."""
    need = 170
    for i, n in enumerate(region["nodes"]):
        title, sub = node_text(i, n)
        if n["speculate"]:
            sub = "speculated; " + sub
        need = max(need, len(title) * CHAR + 18, len(sub) * SMALL_CHAR + 18)
    return min(need, 340)


def draw_region(svg, region, y, title, loops):
    """Lay out a region: a band per level, a column per chain, a row per node of a chain."""
    # A rewritten loop is one node whose label is psync's own join call: name it by its header.
    for node in region["nodes"]:
        for loop in loops:
            if node["line"] == loop["line"] and node["label"].startswith("__private::"):
                node["label"] = f"{loop['label']} (the loop, below)"
    w = box_width(region)
    svg.note(PAD, y + 12, title, size=FONT, opacity=1)
    y += 26
    at = {}
    for k, level in enumerate(region["levels"]):
        rows = max(len(region["chains"][c]) for c in level)
        if k:
            svg.add(f'<line x1="{PAD}" y1="{y - GAP_Y / 2:.0f}" x2="{LEFT + len(level) * (w + GAP_X):.0f}" '
                    f'y2="{y - GAP_Y / 2:.0f}" stroke="currentColor" stroke-dasharray="2 4" opacity="0.5"/>')
        svg.note(PAD, y + BOX_H / 2 + 4, f"level {k}")
        for col, c in enumerate(level):
            x = LEFT + col * (w + GAP_X)
            for row, n in enumerate(region["chains"][c]):
                at[n] = (x, y + row * (BOX_H + GAP_Y))
        y += rows * (BOX_H + GAP_Y)
    for i, node in enumerate(region["nodes"]):
        title, sub = node_text(i, node)
        if node["speculate"]:
            sub = "speculated; " + sub
        svg.box(*at[i], w, title, sub, dashed=node["speculate"])
    for a, b, why in region["edges"]:
        (xa, ya), (xb, yb) = at[a], at[b]
        label = fit(plain(why), 440, SMALL_CHAR)
        if xa == xb and yb - ya > BOX_H + GAP_Y:
            # It skips boxes of its own column: go round them on the right.
            out = xa + w + 16 + 10 * (a % 3)
            svg.add(f'<path d="M{xa + w:.0f},{ya + BOX_H / 2:.0f} H{out:.0f} V{yb + BOX_H / 2:.0f} '
                    f'H{xb + w + 2:.0f}" fill="none" stroke="currentColor" stroke-width="1.5" '
                    f'marker-end="url(#psync-arrow)"/>')
            svg.note(out + 6, (ya + yb + BOX_H) / 2 + 4, label, opacity=1)
        else:
            svg.arrow(xa + w / 2, ya + BOX_H, xb + w / 2, yb - 2, label)
    return y - GAP_Y + 10


def draw_loop(svg, loop, y):
    """A prefetched loop: every item's prefix at once (up to `bound`), then the rest in order."""
    pre = "; ".join(plain(p) for p in loop["prefetched"])
    svg.note(PAD, y + 12, f"loop {plain(loop['label'])}: up to {loop['bound']} items at a time",
             size=FONT, opacity=1)
    y += 26
    w = min(max(170, len(pre) * CHAR + 18), 260)
    items = ["item 1", "item 2", "item 3"]
    for j, item in enumerate(items):
        x = LEFT + j * (w + GAP_X)
        svg.box(x, y, w, pre, f"{item}, prefetched")
        svg.box(x, y + BOX_H + GAP_Y, w, "rest of the body", item)
        svg.arrow(x + w / 2, y + BOX_H, x + w / 2, y + BOX_H + GAP_Y - 2)
        if j:
            svg.arrow(x - GAP_X, y + BOX_H + GAP_Y + BOX_H / 2, x - 2, y + BOX_H + GAP_Y + BOX_H / 2)
    svg.note(LEFT + 3 * (w + GAP_X) - GAP_X / 2, y + BOX_H / 2 + 4, "…", size=FONT, opacity=1)
    svg.note(PAD, y + BOX_H / 2 + 4, "at once")
    svg.note(PAD, y + BOX_H + GAP_Y + BOX_H / 2 + 4, "in order")
    return y + 2 * BOX_H + GAP_Y + 10


def figure(name, caption, report):
    svg = Svg()
    y = PAD
    many = len(report["regions"]) > 1
    for r, region in enumerate(report["regions"]):
        title = f"region {r}" if many else "region"
        if not region["changed"]:
            title += " (runs as written)"
        y = draw_region(svg, region, y, title, report["loops"]) + 16
    for loop in report["loops"]:
        if loop["changed"] and loop["prefetched"]:
            y = draw_loop(svg, loop, y) + 16
    aria = f"psync's dependence graph of {name}"
    return (f'<figure class="psync-figure">\n{svg.render(aria)}\n'
            f"<figcaption>{caption}</figcaption>\n</figure>\n")


def main():
    check = "--check" in sys.argv[1:]
    expand = expand_binary()
    stale = []
    for name, caption in FIGURES:
        path = OUT / f"graph-{name}.svg"
        text = figure(name, caption, report_of(expand, name))
        if check:
            if not path.exists() or path.read_text() != text:
                stale.append(path.relative_to(ROOT))
        else:
            path.write_text(text)
    if stale:
        print("figures differ from psync's report; run scripts/book-graphs.py:", file=sys.stderr)
        for p in stale:
            print(f"  {p}", file=sys.stderr)
        sys.exit(1)
    print(f"{len(FIGURES)} figures {'match' if check else 'written'}")


if __name__ == "__main__":
    main()
